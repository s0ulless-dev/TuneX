//! Управление службами Windows через диспетчер служб (SCM).
//!
//! Крейт `windows` даёт прямой доступ к Win32 API: открытие диспетчера,
//! чтение конфигурации службы, изменение типа запуска и мягкая остановка.
//! Все дескрипторы обёрнуты в RAII-структуру, чтобы SCM не засорялся
//! при досрочном выходе по ошибке.
//!
//! Чтение состояния (read_current) открывает службу с правами только на
//! чтение и работает без прав администратора; повышенные права
//! запрашиваются только при применении и откате твика.

use std::mem::size_of;

use windows::core::{BOOL, PCWSTR};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    OpenSCManagerW, OpenServiceW, QueryServiceConfig2W, QueryServiceConfigW, QueryServiceStatus,
    StartServiceW, ENUM_SERVICE_TYPE, QUERY_SERVICE_CONFIGW, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR,
    SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START,
    SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
};

use crate::error::EngineError;
use crate::models::{ServiceAction, ServiceBackupEntry, ServiceStartKind};

/// Коды Win32, которые движок трактует осмысленно.
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_SERVICE_DOES_NOT_EXIST: u32 = 1060;
const ERROR_SERVICE_NOT_ACTIVE: u32 = 1062;

/// SERVICE_CONTROL_STOP — код команды мягкой остановки службы.
const SERVICE_CONTROL_STOP_CMD: u32 = 1;

/// Права только для чтения: конфигурация и статус службы. Их достаточно
/// для проверки состояния и снимка без прав администратора.
const SERVICE_READ_MASK: u32 = SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS;

/// Полные права на изменение: чтение + смена конфигурации, остановка и
/// запуск. Запрашиваются только при применении или откате твика.
const SERVICE_MODIFY_MASK: u32 =
    SERVICE_READ_MASK | SERVICE_CHANGE_CONFIG | SERVICE_STOP | SERVICE_START;

/// Сколько ждать остановки службы с шагом 100 мс (итого до 5 секунд).
const STOP_POLL_ATTEMPTS: usize = 50;

/// RAII-обёртка над SC_HANDLE: дескриптор закрывается при любом выходе.
struct OwnedServiceHandle(SC_HANDLE);

impl OwnedServiceHandle {
    fn get(&self) -> SC_HANDLE {
        self.0
    }
}

impl Drop for OwnedServiceHandle {
    fn drop(&mut self) {
        // Ошибка закрытия дескриптора не влияет на результат операции.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// Состояние службы, достаточное для снимка в журнал.
pub struct ServiceCurrentState {
    /// Короткое имя службы.
    pub service_name: String,
    /// Тип запуска с учётом отложенного автозапуска.
    pub start_kind: ServiceStartKind,
    /// «Неизвестно» допустимо: право чтения флага есть не у всех конфигураций.
    pub delayed: Option<bool>,
    /// Работала ли служба в момент снятия снимка.
    pub running: bool,
}

/// Кодирует строку в UTF-16 с завершающим нулём (требование широких строк Win32).
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Извлекает код Win32 из ошибки windows-core, если она возникла
/// в системном вызове.
fn win32_code(e: &windows::core::Error) -> Option<u32> {
    let raw = e.code().0 as u32;
    if raw & 0xFFFF_F000 == 0x8007_0000 {
        Some(raw & 0xFFFF)
    } else {
        None
    }
}

/// Открывает диспетчер служб локальной машины. Минимального права
/// SC_MANAGER_CONNECT достаточно и для чтения, и для открытия служб.
fn open_manager() -> Result<OwnedServiceHandle, EngineError> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .map(OwnedServiceHandle)
        .map_err(EngineError::from)
}

/// Открывает службу по короткому имени с указанным уровнем доступа.
fn open_service(
    manager: &OwnedServiceHandle,
    name: &str,
    access: u32,
) -> Result<OwnedServiceHandle, EngineError> {
    let wide_name = wide(name);
    match unsafe { OpenServiceW(manager.get(), PCWSTR(wide_name.as_ptr()), access) } {
        Ok(handle) => Ok(OwnedServiceHandle(handle)),
        Err(e) if win32_code(&e) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            Err(EngineError::ServiceMissing(name.to_string()))
        }
        Err(e) => Err(e.into()),
    }
}

/// Читает конфигурацию службы: тип запуска и флаг отложенного автозапуска.
fn query_start_config(
    handle: SC_HANDLE,
) -> Result<(SERVICE_START_TYPE, Option<bool>), EngineError> {
    // Первый вызов узнаёт требуемый размер буфера.
    let mut needed: u32 = 0;
    match unsafe { QueryServiceConfigW(handle, None, 0, &mut needed) } {
        Err(e) if win32_code(&e) == Some(ERROR_INSUFFICIENT_BUFFER) => {}
        Err(e) => return Err(e.into()),
        // С нулевым буфером успех невозможен, но обрабатываем корректно.
        Ok(()) => {}
    }
    if needed == 0 {
        return Err(EngineError::Win32 {
            code: ERROR_INSUFFICIENT_BUFFER,
            message: "не удалось определить размер конфигурации службы".to_string(),
        });
    }

    // Буфер выравнивания 8 байт: QUERY_SERVICE_CONFIGW содержит указатели.
    let units = (needed as usize + size_of::<u64>() - 1) / size_of::<u64>();
    let mut buffer: Vec<u64> = vec![0; units];
    let config_ptr = buffer.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
    unsafe {
        QueryServiceConfigW(
            handle,
            Some(config_ptr),
            (buffer.len() * size_of::<u64>()) as u32,
            &mut needed,
        )?;
    }
    // Безопасность: SCM заполнил буфер валидной QUERY_SERVICE_CONFIGW,
    // время жизни буфера переживает использование ссылки ниже.
    let config = unsafe { &*config_ptr };
    let start_type = config.dwStartType;

    // Флаг отложенного автозапуска — необязательная структура: если её
    // не удалось прочитать, фиксируем «неизвестно», а не роняем операцию.
    let mut delayed_info = SERVICE_DELAYED_AUTO_START_INFO::default();
    let mut returned: u32 = 0;
    let delayed = unsafe {
        QueryServiceConfig2W(
            handle,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            Some(std::slice::from_raw_parts_mut(
                &mut delayed_info as *mut _ as *mut u8,
                size_of::<SERVICE_DELAYED_AUTO_START_INFO>(),
            )),
            &mut returned,
        )
        .ok()
        .map(|_| delayed_info.fDelayedAutostart.as_bool())
    };

    Ok((start_type, delayed))
}

/// Отображает сырое значение dwStartType в тип модели.
fn start_kind_from_raw(raw: SERVICE_START_TYPE, delayed: Option<bool>) -> ServiceStartKind {
    const SERVICE_AUTO_START_RAW: u32 = 2;
    const SERVICE_DEMAND_START_RAW: u32 = 3;
    const SERVICE_DISABLED_RAW: u32 = 4;
    match raw.0 {
        SERVICE_AUTO_START_RAW if delayed == Some(true) => ServiceStartKind::AutomaticDelayed,
        SERVICE_AUTO_START_RAW => ServiceStartKind::Automatic,
        SERVICE_DEMAND_START_RAW => ServiceStartKind::Manual,
        SERVICE_DISABLED_RAW => ServiceStartKind::Disabled,
        // Загрузочные типы (0 и 1) встречаются только у драйверов;
        // для служб трактуем их как обычный автозапуск.
        _ => ServiceStartKind::Automatic,
    }
}

/// Считывает текущее состояние службы для журнала резервных копий.
/// Работает без прав администратора: открываются только права на чтение.
pub fn read_current(service_name: &str) -> Result<ServiceCurrentState, EngineError> {
    let manager = open_manager()?;
    let service = open_service(&manager, service_name, SERVICE_READ_MASK)?;

    let mut status = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(service.get(), &mut status)? };
    let running = status.dwCurrentState.0 == SERVICE_RUNNING.0;

    let (start_raw, delayed) = query_start_config(service.get())?;
    Ok(ServiceCurrentState {
        service_name: service_name.to_string(),
        start_kind: start_kind_from_raw(start_raw, delayed),
        delayed,
        running,
    })
}

/// Текущий статус службы: остановлена или нет.
fn is_stopped(handle: SC_HANDLE) -> Result<bool, EngineError> {
    let mut status = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(handle, &mut status)? };
    Ok(status.dwCurrentState.0 == SERVICE_STOPPED.0)
}

/// Мягко останавливает службу и дожидается перехода в SERVICE_STOPPED.
fn stop_running(handle: SC_HANDLE, name: &str) -> Result<(), EngineError> {
    let mut status = SERVICE_STATUS::default();
    match unsafe { ControlService(handle, SERVICE_CONTROL_STOP_CMD, &mut status) } {
        Ok(()) => {}
        Err(e) if win32_code(&e) == Some(ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    for _ in 0..STOP_POLL_ATTEMPTS {
        if is_stopped(handle)? {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(EngineError::ServiceStopTimeout(name.to_string()))
}

/// Меняет тип запуска службы (и флаг отложенного автозапуска для AUTO).
fn set_start_config(
    handle: SC_HANDLE,
    start_type: SERVICE_START_TYPE,
    delayed: Option<bool>,
) -> Result<(), EngineError> {
    unsafe {
        ChangeServiceConfigW(
            handle,
            // SERVICE_NO_CHANGE (0xFFFFFFFF) во всех «не трогаем» полях.
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            start_type,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )?;
    }
    if let Some(flag) = delayed {
        let info = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: BOOL::from(flag),
        };
        unsafe {
            ChangeServiceConfig2W(
                handle,
                SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                Some(&info as *const _ as *const core::ffi::c_void),
            )?;
        }
    }
    Ok(())
}

/// Применяет целевой тип запуска службы.
pub fn apply(action: &ServiceAction, dry_run: bool) -> Result<(), EngineError> {
    if dry_run {
        // Проверка существования службы — достаточно прав на чтение.
        let manager = open_manager()?;
        let _service = open_service(&manager, &action.service_name, SERVICE_READ_MASK)?;
        return Ok(());
    }
    let manager = open_manager()?;
    // Реальное изменение требует повышенных прав.
    let service = open_service(&manager, &action.service_name, SERVICE_MODIFY_MASK)?;

    if action.stop_before_change && !is_stopped(service.get())? {
        stop_running(service.get(), &action.service_name)?;
    }

    let (start_type, delayed) = match action.desired_start {
        ServiceStartKind::Automatic => (SERVICE_AUTO_START, Some(false)),
        ServiceStartKind::AutomaticDelayed => (SERVICE_AUTO_START, Some(true)),
        ServiceStartKind::Manual => (SERVICE_DEMAND_START, None),
        ServiceStartKind::Disabled => (SERVICE_DISABLED, None),
    };
    set_start_config(service.get(), start_type, delayed)
}

/// Возвращает службу к состоянию из журнала: тип запуска, флаг
/// отложенного автозапуска и, если служба работала до вмешательства,
/// повторный запуск. Неудача запуска не считается ошибкой отката:
/// конфигурация уже восстановлена, а старт может блокировать политика.
pub fn revert(entry: &ServiceBackupEntry, dry_run: bool) -> Result<(), EngineError> {
    if dry_run {
        // Проверка существования службы — достаточно прав на чтение.
        let manager = open_manager()?;
        let _service = open_service(&manager, &entry.service_name, SERVICE_READ_MASK)?;
        return Ok(());
    }
    let manager = open_manager()?;
    // Восстановление конфигурации требует повышенных прав.
    let service = open_service(&manager, &entry.service_name, SERVICE_MODIFY_MASK)?;

    let start_type = match entry.start_kind {
        ServiceStartKind::Automatic | ServiceStartKind::AutomaticDelayed => SERVICE_AUTO_START,
        ServiceStartKind::Manual => SERVICE_DEMAND_START,
        ServiceStartKind::Disabled => SERVICE_DISABLED,
    };
    set_start_config(service.get(), start_type, entry.delayed_autostart)?;

    if entry.was_running && is_stopped(service.get())? {
        // Служба работала до вмешательства — возвращаем её в рабочее
        // состояние. Неудача запуска не ломает откат: конфигурация уже
        // восстановлена, а старт может блокировать политика.
        let _ = unsafe { StartServiceW(service.get(), None) };
    }
    Ok(())
}
