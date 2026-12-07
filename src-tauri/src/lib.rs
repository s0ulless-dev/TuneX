//! Сборка Tauri-приложения TuneX.
//!
//! Библиотечный крейт отделён от `main.rs`, чтобы движок можно было
//! тестировать без окна приложения.

mod catalog;
mod commands;
mod engine;
mod error;
mod models;
mod platform;
mod state;
mod stats;

use state::AppState;

/// Регистрирует команды и состояние, собирает приложение.
pub fn run() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let app_state = match AppState::new(&exe_dir) {
        Ok(state) => state,
        // Каталог встроен в бинарник и валидируется в тестах; дойти сюда
        // сбой может только при ошибке диска под журналом. Показываем
        // сообщение и закрываемся — работать без журнала запрещено.
        Err(e) => {
            eprintln!("TuneX: не удалось инициализировать состояние: {e}");
            std::process::exit(1);
        }
    };

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_tweaks,
            commands::is_elevated,
            commands::get_system_stats,
            commands::get_applied_state,
            commands::apply_tweak,
            commands::revert_tweak,
            commands::revert_all,
            commands::get_tweak_backup,
            commands::get_backup_path,
            commands::get_backup_count,
        ])
        .run(tauri::generate_context!())
        .expect("ошибка запуска приложения TuneX");
}

/// Тесты уровня библиотеки: валидность встроенного каталога.
#[cfg(test)]
mod tests {
    #[test]
    fn embedded_catalog_is_valid() {
        let catalog = crate::catalog::load_embedded().expect("каталог должен загружаться");
        assert!(!catalog.tweaks.is_empty(), "каталог не может быть пустым");
        crate::engine::validate_catalog(&catalog.tweaks)
            .expect("встроенный каталог обязан проходить валидацию");
    }
}
