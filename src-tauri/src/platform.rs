//! Проверка окружения запуска TuneX.

use crate::error::EngineError;

/// Возвращает `true`, если процесс запущен с правами администратора
/// (токен повышен).
///
/// Безопасность: единственный `unsafe`-блок ограничен чтением токена
/// текущего процесса; дескриптор токена закрывается гарантированно.
pub fn is_elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    // В windows 0.62 OpenProcessToken размещён рядом с GetCurrentProcess.
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // GetCurrentProcess возвращает псевдодескриптор текущего процесса:
    // его не нужно и нельзя закрывать.
    let process: HANDLE = unsafe { GetCurrentProcess() };
    let mut token = HANDLE::default();

    // Запрашиваем дескриптор токена только на чтение.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let info = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    let elevated = info.is_ok() && elevation.TokenIsElevated != 0;

    // Дескриптор токена закрываем всегда, независимо от результата запроса.
    unsafe {
        let _ = CloseHandle(token);
    }
    elevated
}

/// Проверяет права администратора и возвращает ошибку, если их нет.
pub fn ensure_elevation() -> Result<(), EngineError> {
    if is_elevated() {
        Ok(())
    } else {
        Err(EngineError::AdminRequired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevation_check_does_not_panic() {
        // Сам факт вызова в тестовой среде уже проверяет корректность unsafe.
        let _ = is_elevated();
    }
}
