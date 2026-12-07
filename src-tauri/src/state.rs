//! Состояние приложения: каталог твиков + журнал резервных копий.
//!
//! Управляется Tauri через `Mutex`, чтобы одновременные вызовы команд
//! не могли рассинхронизировать журнал.

use std::path::PathBuf;
use std::sync::Mutex;

use crate::engine::backup::BackupStore;
use crate::error::EngineError;
use crate::models::TweakCatalog;

/// Имя файла журнала резервных копий (рядом с исполняемым файлом).
pub const BACKUP_FILE_NAME: &str = "backup.json";

/// Общее состояние TuneX.
pub struct AppState {
    /// Каталог твиков, встроенный в бинарник.
    pub catalog: TweakCatalog,
    /// Синхронизированный доступ к журналу.
    backup: Mutex<BackupStore>,
}

impl AppState {
    /// Собирает состояние: каталог из бинарника, журнал из файла рядом
    /// с исполняемым файлом.
    pub fn new(exe_dir: &std::path::Path) -> Result<Self, EngineError> {
        let catalog = crate::catalog::load_embedded()?;
        let backup_path: PathBuf = exe_dir.join(BACKUP_FILE_NAME);
        let store = BackupStore::load_or_create(&backup_path)?;
        Ok(Self {
            catalog,
            backup: Mutex::new(store),
        })
    }

    /// Каталог твиков.
    pub fn catalog(&self) -> &TweakCatalog {
        &self.catalog
    }

    /// Краткосрочный монопольный доступ к журналу.
    pub fn lock_backup(&self) -> Result<std::sync::MutexGuard<'_, BackupStore>, EngineError> {
        self.backup.lock().map_err(|poisoned| {
            EngineError::BackupCorrupted(format!("журнал заблокирован упавшим потоком: {poisoned}"))
        })
    }
}
