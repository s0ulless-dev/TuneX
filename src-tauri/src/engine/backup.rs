//! Журнал резервных копий `backup.json`.
//!
//! Перед любым изменением движок снимает «снимок» текущего состояния
//! (значение реестра или конфигурацию службы) и только затем пишет
//! журнал и применяет изменение. Порядок «сначала журнал, потом правка»
//! гарантирует, что после сбоя в середине применения откат возможен.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::engine::{registry, services};
use crate::error::EngineError;
use crate::models::{
    BackupEntry, BackupLog, RegistryAction, RegistryBackupEntry, ServiceAction, ServiceBackupEntry,
};

/// Файл журнала рядом с исполняемым файлом программы.
pub struct BackupStore {
    path: PathBuf,
    log: BackupLog,
}

impl BackupStore {
    /// Загружает существующий журнал или создаёт пустой.
    pub fn load_or_create(path: &Path) -> Result<Self, EngineError> {
        let log = if path.exists() {
            let raw = fs::read_to_string(path)?;
            if raw.trim().is_empty() {
                BackupLog::default()
            } else {
                serde_json::from_str(&raw).map_err(|e| {
                    EngineError::BackupCorrupted(format!("{}: {}", path.display(), e))
                })?
            }
        } else {
            BackupLog::default()
        };
        Ok(Self {
            path: path.to_path_buf(),
            log,
        })
    }

    /// Путь к файлу журнала (для интерфейса).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Все записи журнала.
    pub fn entries(&self) -> &[BackupEntry] {
        &self.log.entries
    }

    /// Снимает состояние параметра реестра до применения твика.
    pub fn snapshot_registry(
        &mut self,
        tweak_id: &str,
        action: &RegistryAction,
    ) -> Result<BackupEntry, EngineError> {
        let current = registry::read_value(action)?;
        Ok(BackupEntry::Registry(RegistryBackupEntry {
            backup_id: self.next_backup_id(),
            tweak_id: tweak_id.to_string(),
            created_at_utc: timestamp_utc(),
            hive: action.hive,
            key_path: action.key_path.clone(),
            value_name: action.value_name.clone(),
            kind: action.kind,
            existed_before: current.is_some(),
            value: current,
        }))
    }

    /// Снимает состояние службы до применения твика.
    pub fn snapshot_service(
        &mut self,
        tweak_id: &str,
        action: &ServiceAction,
    ) -> Result<BackupEntry, EngineError> {
        let current = services::read_current(&action.service_name)?;
        Ok(BackupEntry::Service(ServiceBackupEntry {
            backup_id: self.next_backup_id(),
            tweak_id: tweak_id.to_string(),
            created_at_utc: timestamp_utc(),
            service_name: current.service_name,
            start_kind: current.start_kind,
            delayed_autostart: current.delayed,
            was_running: current.running,
        }))
    }

    /// Дописывает батч снимков в журнал и сохраняет файл на диск.
    pub fn append(&mut self, batch: Vec<BackupEntry>) -> Result<(), EngineError> {
        self.log.entries.extend(batch);
        self.persist()
    }

    /// Атомарная по возможности запись: сначала временный файл, затем rename.
    pub fn persist(&self) -> Result<(), EngineError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.log)?)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Идентификатор записи: журнал только дописывается, поэтому
    /// сквозная нумерация остаётся уникальной.
    fn next_backup_id(&self) -> String {
        format!("bk-{:06}", self.log.entries.len() + 1)
    }

    /// Последний непрерывный батч записей твика — состояние непосредственно
    /// перед последним применением. Именно его возвращает «откатить твик».
    pub fn latest_batch_for(&self, tweak_id: &str) -> Vec<BackupEntry> {
        let mut reversed = Vec::new();
        for entry in self.log.entries.iter().rev() {
            if entry.tweak_id() == tweak_id {
                reversed.push(entry.clone());
            } else if !reversed.is_empty() {
                break;
            }
        }
        reversed.reverse();
        reversed
    }

    /// Первый снимок каждого затронутого параметра за всю историю —
    /// то состояние, в котором система была до знакомства с TuneX.
    /// Используется командой «откатить всё».
    pub fn original_state_entries(&self) -> Vec<BackupEntry> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = Vec::new();
        for entry in &self.log.entries {
            let identity = match entry {
                BackupEntry::Registry(r) => {
                    format!("reg|{:?}|{}|{}", r.hive, r.key_path, r.value_name)
                }
                BackupEntry::Service(s) => format!("svc|{}", s.service_name),
            };
            if seen.insert(identity) {
                out.push(entry.clone());
            }
        }
        out
    }
}

/// Текущее время в формате RFC 3339 (UTC) без внешних зависимостей.
fn timestamp_utc() -> String {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = since_epoch.as_secs();
    let millis = since_epoch.subsec_millis();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let tod = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        tod / 3_600,
        (tod % 3_600) / 60,
        tod % 60
    )
}

/// Преобразует число дней от эпохи Unix в дату по григорианскому календарю
/// (классический алгоритм гражданских дней из общедоступной публикации).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_shift = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_shift + 2) / 5 + 1) as u32;
    let month = if month_shift < 10 {
        month_shift + 3
    } else {
        month_shift - 9
    } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Структура-плейсхолдер для сериализации пустого журнала в тестах.
#[cfg(test)]
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct EmptyLog {
    #[serde(default)]
    entries: Vec<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{RegistryHive, RegistryValueKind};

    #[test]
    fn civil_from_days_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2021-01-01 и 2024-01-01 — проверка високосных лет.
        assert_eq!(civil_from_days(18_628), (2021, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }

    #[test]
    fn journal_roundtrip_preserves_entries() {
        let dir = std::env::temp_dir().join(format!("tunex-journal-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("временный каталог должен создаваться");
        let path = dir.join("backup.json");

        let mut store = BackupStore::load_or_create(&path).expect("журнал должен открываться");
        store
            .append(vec![BackupEntry::Registry(RegistryBackupEntry {
                backup_id: "bk-000001".to_string(),
                tweak_id: "demo-tweak".to_string(),
                created_at_utc: timestamp_utc(),
                hive: RegistryHive::CurrentUser,
                key_path: "SOFTWARE\\TuneX\\SelfTest".to_string(),
                value_name: "Demo".to_string(),
                kind: RegistryValueKind::Dword,
                existed_before: false,
                value: None,
            })])
            .expect("журнал должен сохраняться");

        let reloaded = BackupStore::load_or_create(&path).expect("журнал должен читаться");
        assert_eq!(reloaded.entries().len(), 1);
        assert_eq!(reloaded.latest_batch_for("demo-tweak").len(), 1);
        assert_eq!(reloaded.latest_batch_for("other-tweak").len(), 0);
        assert_eq!(reloaded.original_state_entries().len(), 1);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_log_serializes_without_entries_field() {
        let log = BackupLog::default();
        let json = serde_json::to_string(&log).expect("пустой журнал сериализуется");
        assert_eq!(json, "{}");
        let _: EmptyLog = serde_json::from_str(&json).expect("пустой журнал читается");
    }
}
