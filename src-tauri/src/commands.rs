//! Командный слой между фронтендом и движком.
//!
//! Каждая команда тонкая: заблокировать журнал, вызвать функцию движка,
//! вернуть типизированный результат. Бизнес-логики здесь нет.

use tauri::State;

use crate::engine;
use crate::error::EngineError;
use crate::models::{AppliedState, BackupEntry, TweakRule};
use crate::state::AppState;

/// Полный каталог твиков с актуальным состоянием каждого пункта.
#[tauri::command]
pub fn get_tweaks(state: State<'_, AppState>) -> Result<Vec<TweakRule>, EngineError> {
    Ok(state.catalog().tweaks.clone())
}

/// Запущен ли процесс с правами администратора — для баннера режима
/// просмотра. Чистая проверка токена, системных изменений не выполняет.
#[tauri::command]
pub fn is_elevated() -> Result<bool, EngineError> {
    Ok(crate::platform::is_elevated())
}

/// Снимок телеметрии для виджета на главном экране. Сборка не может
/// упасть: сбойные показатели деградируют в нейтральные значения.
#[tauri::command]
pub fn get_system_stats() -> Result<crate::stats::SystemStats, EngineError> {
    Ok(crate::stats::collect())
}

/// Сводка: сколько твиков применено и в каком состоянии каждый.
#[tauri::command]
pub fn get_applied_state(state: State<'_, AppState>) -> Result<AppliedState, EngineError> {
    engine::read_applied_state(&state.catalog().tweaks)
}

/// Применяет твик по идентификатору. Предварительно делает резервную
/// копию затрагиваемых параметров; без записи в журнал правка не выполняется.
#[tauri::command]
pub fn apply_tweak(state: State<'_, AppState>, tweak_id: String) -> Result<(), EngineError> {
    let tweak = find_tweak(state.catalog(), &tweak_id)?;
    let mut store = state.lock_backup()?;
    engine::apply_tweak(&mut store, tweak, false)
}

/// Откатывает твик к последнему зафиксированному «до»-состоянию.
#[tauri::command]
pub fn revert_tweak(state: State<'_, AppState>, tweak_id: String) -> Result<(), EngineError> {
    let _ = find_tweak(state.catalog(), &tweak_id)?;
    let store = state.lock_backup()?;
    engine::revert_tweak(&store, &tweak_id, false)
}

/// Возвращает все затронутые TuneX параметры к исходному состоянию.
#[tauri::command]
pub fn revert_all(state: State<'_, AppState>) -> Result<usize, EngineError> {
    let store = state.lock_backup()?;
    engine::revert_all(&store, false)
}

/// Возвращает последние снимки твика из журнала — содержимое панели
/// «Показать ключ реестра» и подтверждение наличия бэкапа.
#[tauri::command]
pub fn get_tweak_backup(
    state: State<'_, AppState>,
    tweak_id: String,
) -> Result<Vec<BackupEntry>, EngineError> {
    let _ = find_tweak(state.catalog(), &tweak_id)?;
    let store = state.lock_backup()?;
    Ok(store.latest_batch_for(&tweak_id))
}

/// Путь к файлу журнала — для строки состояния интерфейса.
#[tauri::command]
pub fn get_backup_path(state: State<'_, AppState>) -> Result<String, EngineError> {
    let store = state.lock_backup()?;
    Ok(store.path().display().to_string())
}

/// Количество записей в журнале — для строки состояния интерфейса.
#[tauri::command]
pub fn get_backup_count(state: State<'_, AppState>) -> Result<usize, EngineError> {
    let store = state.lock_backup()?;
    Ok(engine::backup_count(&store))
}

/// Ищет твик в каталоге, переводя отсутствие в типовую ошибку.
fn find_tweak<'a>(
    catalog: &'a crate::models::TweakCatalog,
    tweak_id: &'a str,
) -> Result<&'a TweakRule, EngineError> {
    catalog
        .tweaks
        .iter()
        .find(|t| t.id == tweak_id)
        .ok_or_else(|| EngineError::TweakNotFound(tweak_id.to_string()))
}
