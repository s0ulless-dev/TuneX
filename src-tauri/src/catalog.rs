//! Загрузка и валидация каталога твиков.
//!
//! JSON-файлы встроены в бинарник на этапе компиляции: программа не
//! зависит от окружения, а каталог защищён от подмены на диске.

use crate::error::EngineError;
use crate::models::TweakCatalog;

/// Встроенные файлы каталога. Расширение ведётся через этот список.
pub const CATALOG_FILES: &[&str] = &[
    "tweaks/core_tweaks.json",
    "tweaks/privacy_tweaks.json",
    "tweaks/performance_tweaks.json",
];

/// Читает, объединяет и валидирует встроенный каталог твиков.
pub fn load_embedded() -> Result<TweakCatalog, EngineError> {
    let mut tweaks = Vec::new();
    for file in CATALOG_FILES {
        let raw = match *file {
            "tweaks/core_tweaks.json" => include_str!("../tweaks/core_tweaks.json"),
            "tweaks/privacy_tweaks.json" => include_str!("../tweaks/privacy_tweaks.json"),
            "tweaks/performance_tweaks.json" => include_str!("../tweaks/performance_tweaks.json"),
            _ => continue,
        };
        let parsed: TweakCatalog =
            serde_json::from_str(raw).map_err(|e| EngineError::Catalog(format!("{file}: {e}")))?;
        tweaks.extend(parsed.tweaks);
    }
    let catalog = TweakCatalog { tweaks };
    crate::engine::validate_catalog(&catalog.tweaks)?;
    Ok(catalog)
}
