//! Единый тип ошибки движка TuneX.
//!
//! Бизнес-логика не оперирует голыми строками: каждая ситуация выражена
//! отдельным вариантом, а наверх (в Tauri-команды) ошибка уходит только
//! в виде готового сообщения через `Display`/`Serialize`.

use serde::Serializer;
use thiserror::Error;

/// Ошибки движка TuneX.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Ошибки файловой системы, включая операции с реестром:
    /// публичный API winreg возвращает io::Result.
    #[error("ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),

    /// Ошибки сериализации/десериализации JSON (журнал, каталог).
    #[error("ошибка JSON: {0}")]
    Json(#[from] serde_json::Error),

    /// Ошибки вызовов Windows API через крейт `windows`.
    #[error("ошибка Windows API: {0}")]
    Api(#[from] windows::core::Error),

    /// Ошибка Windows API: код и системное сообщение.
    #[error("ошибка Windows {code}: {message}")]
    Win32 {
        /// Код ошибки Win32.
        code: u32,
        /// Человекочитаемое системное сообщение.
        message: String,
    },

    /// Служба с таким именем не установлена.
    #[error("служба «{0}» не найдена")]
    ServiceMissing(String),

    /// Служба не остановилась в течение отведённого времени.
    #[error("служба «{0}» не остановилась за отведённое время")]
    ServiceStopTimeout(String),

    /// Твик с таким идентификатором отсутствует в каталоге.
    #[error("твик «{0}» не найден в каталоге")]
    TweakNotFound(String),

    /// Каталог твиков не прошёл валидацию.
    #[error("каталог твиков повреждён: {0}")]
    Catalog(String),

    /// Файл backup.json повреждён и не может быть разобран.
    #[error("журнал резервных копий повреждён: {0}")]
    BackupCorrupted(String),

    /// Действие требует прав администратора.
    #[error("для этого действия нужны права администратора")]
    AdminRequired,
}

/// Tauri требует сериализуемую ошибку: наружу уходит только сообщение.
impl serde::Serialize for EngineError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
