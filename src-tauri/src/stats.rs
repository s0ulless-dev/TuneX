//! Лёгкая телеметрия системы для главного экрана.
//!
//! Только документированные Win32-вызовы: `GetSystemTimes` (загрузка CPU),
//! `GlobalMemoryStatusEx` (память), `EnumProcesses` (число процессов);
//! имена CPU/GPU/ОС читаются из реестра крейтом `winreg`.
//! Никаких тяжёлых зависимостей и фоновых потоков: загрузка CPU считается
//! как разница между двумя вызовами (первый возвращает 0 %). Все показатели
//! деградируют независимо: сбой одного не роняет команду целиком.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

/// Снимок показателей для виджета телеметрии.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SystemStats {
    /// Модель процессора.
    pub cpu_name: String,
    /// Суммарная загрузка процессора, 0–100 %. При первом вызове 0.
    pub cpu_load_percent: u32,
    /// Всего физической памяти, ГБ.
    pub ram_total_gb: f64,
    /// Занято физической памяти, ГБ.
    pub ram_used_gb: f64,
    /// Занято физической памяти, 0–100 %.
    pub ram_load_percent: u32,
    /// Название видеокарты.
    pub gpu_name: String,
    /// Название выпуска Windows.
    pub os_name: String,
    /// Номер сборки Windows.
    pub os_build: String,
    /// Число запущенных процессов.
    pub process_count: u32,
}

/// Предыдущие счётчики времени CPU для вычисления дельты.
#[derive(Default)]
pub struct StatsState {
    prev_idle: u64,
    prev_kernel: u64,
    /// Есть ли корректный предыдущий замер.
    primed: bool,
}

impl StatsState {
    pub const fn new() -> Self {
        Self {
            prev_idle: 0,
            prev_kernel: 0,
            primed: false,
        }
    }
}

/// Общее состояние замеров: телеметрию может запрашивать любое число
/// параллельных вызовов, дельта обязана оставаться консистентной.
fn stats_cell() -> &'static Mutex<StatsState> {
    static CELL: OnceLock<Mutex<StatsState>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(StatsState::new()))
}

/// Складывает FILETIME в 64-битное число 100-наносекундных интервалов.
fn filetime_to_u64(ft: &FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

/// Загрузка CPU как доля «не простоя» от общего времени ядра+пользователя
/// между двумя замерами. Первый замер даёт 0 (нет базовой линии).
fn cpu_load_percent(state: &mut StatsState, idle: u64, kernel: u64) -> u32 {
    if !state.primed {
        state.prev_idle = idle;
        state.prev_kernel = kernel;
        state.primed = true;
        return 0;
    }
    let d_kernel = kernel.saturating_sub(state.prev_kernel);
    let d_idle = idle.saturating_sub(state.prev_idle);
    state.prev_idle = idle;
    state.prev_kernel = kernel;
    if d_kernel == 0 {
        return 0;
    }
    let busy = d_kernel.saturating_sub(d_idle);
    ((busy * 100 / d_kernel).clamp(0, 100)) as u32
}

/// Читает строковый параметр реестра; любая ошибка — `None`.
fn reg_read_string(subkey: &str, value_name: &str) -> Option<String> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(subkey, KEY_READ)
        .ok()?;
    key.get_value::<String, _>(value_name).ok()
}

/// Модель процессора из HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0.
fn read_cpu_name() -> Option<String> {
    let raw = reg_read_string(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )?;
    let cleaned = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Название видеокарты из класса адаптеров дисплея (первый экземпляр).
fn read_gpu_name() -> Option<String> {
    let key_path =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000";
    let raw = reg_read_string(key_path, "DriverDesc")?;
    let cleaned = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Название выпуска и номер сборки Windows.
fn read_os_info() -> (String, String) {
    let current_version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let product = reg_read_string(current_version, "ProductName");
    let display = reg_read_string(current_version, "DisplayVersion");
    let build = reg_read_string(current_version, "CurrentBuildNumber");

    let mut name = product.unwrap_or_else(|| "Windows".to_string());
    if let Some(dv) = display {
        let dv = dv.trim().to_string();
        if !dv.is_empty() {
            name.push(' ');
            name.push_str(&dv);
        }
    }
    let build = build
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "0".to_string());
    (name, build)
}

/// Число запущенных процессов через EnumProcesses.
fn process_count() -> u32 {
    // 2048 процессов — разумный потолок для одной выборки.
    const MAX_PROCESSES: usize = 2048;
    let mut buffer = [0u32; MAX_PROCESSES];
    let mut needed: u32 = 0;
    let ok = unsafe {
        EnumProcesses(
            buffer.as_mut_ptr(),
            (buffer.len() * std::mem::size_of::<u32>()) as u32,
            &mut needed,
        )
    };
    if ok.is_err() {
        return 0;
    }
    (needed as usize / std::mem::size_of::<u32>()) as u32
}

/// Собирает полный снимок телеметрии. Ошибки отдельных показателей
/// заменяются нейтральными значениями, команда не падает.
pub fn collect() -> SystemStats {
    let mut state = stats_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let cpu_name = read_cpu_name().unwrap_or_else(|| "Процессор".to_string());

    // GetSystemTimes: простой/ядро/пользователь с момента загрузки.
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let cpu_load = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .map(|_| cpu_load_percent(&mut state, filetime_to_u64(&idle), filetime_to_u64(&kernel)))
        .unwrap_or(0);
    drop(state);

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let (ram_total_gb, ram_used_gb, ram_load) = unsafe { GlobalMemoryStatusEx(&mut mem) }
        .map(|_| {
            const GB: f64 = 1024.0 * 1024.0 * 1024.0;
            let total = mem.ullTotalPhys as f64 / GB;
            let used = total - mem.ullAvailPhys as f64 / GB;
            let load = mem.dwMemoryLoad.clamp(0, 100);
            (total, used, load)
        })
        .unwrap_or((0.0, 0.0, 0));
    let round1 = |v: f64| (v * 10.0).round() / 10.0;

    let gpu_name = read_gpu_name().unwrap_or_else(|| "Видеокарта не определена".to_string());
    let (os_name, os_build) = read_os_info();

    SystemStats {
        cpu_name,
        cpu_load_percent: cpu_load,
        ram_total_gb: round1(ram_total_gb),
        ram_used_gb: round1(ram_used_gb),
        ram_load_percent: ram_load,
        gpu_name,
        os_name,
        os_build,
        process_count: process_count(),
    }
}
