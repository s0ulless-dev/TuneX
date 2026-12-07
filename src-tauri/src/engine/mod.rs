//! Ядро TuneX: применение и откат декларативных твиков.
//!
//! Порядок операций строго фиксирован:
//! 1. права администратора проверяются до любых изменений;
//! 2. для каждого действия снимается «до»-состояние в журнал;
//! 3. журнал сохраняется на диск;
//! 4. только затем применяются изменения.
//! Нарушение порядка = отказ в применении (правило №3 из AGENTS.md).

use self::backup::BackupStore;
use crate::error::EngineError;

/// Журнал резервных копий backup.json.
pub mod backup;
/// Операции с реестром через winreg.
pub mod registry;
/// Операции со службами через SCM.
pub mod services;
use crate::models::{
    AppliedState, BackupEntry, TweakAction, TweakRule, TweakState, TweakStateReport,
};
use crate::platform;

/// Флаг уникальности пары ветвь+ключ+параметр при валидации каталога.
fn registry_identity(
    hive: crate::models::RegistryHive,
    key_path: &str,
    value_name: &str,
) -> String {
    format!("{hive:?}|{key_path}|{value_name}")
}

/// Валидирует каталог: уникальные идентификаторы, непустые описания,
/// отсутствие коллизий параметров реестра между твиками.
pub fn validate_catalog(tweaks: &[TweakRule]) -> Result<(), EngineError> {
    let mut ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut registry_slots: std::collections::HashSet<String> = std::collections::HashSet::new();

    for tweak in tweaks {
        if tweak.id.is_empty()
            || !tweak
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(EngineError::Catalog(format!(
                "некорректный идентификатор твика: «{}» (ожидается kebab-case)",
                tweak.id
            )));
        }
        if !ids.insert(&tweak.id) {
            return Err(EngineError::Catalog(format!(
                "дублирующийся идентификатор твика: «{}»",
                tweak.id
            )));
        }
        if tweak.title.trim().is_empty() || tweak.description.trim().is_empty() {
            return Err(EngineError::Catalog(format!(
                "твик «{}» должен иметь название и описание",
                tweak.id
            )));
        }
        if tweak.references.is_empty() {
            return Err(EngineError::Catalog(format!(
                "твик «{}» обязан ссылаться на документацию Microsoft",
                tweak.id
            )));
        }
        if tweak.actions.is_empty() {
            return Err(EngineError::Catalog(format!(
                "твик «{}» не содержит ни одного действия",
                tweak.id
            )));
        }
        for action in &tweak.actions {
            if let TweakAction::Registry(reg) = action {
                if !registry_slots.insert(registry_identity(
                    reg.hive,
                    &reg.key_path,
                    &reg.value_name,
                )) {
                    return Err(EngineError::Catalog(format!(
                        "параметр {}\\{}\\{} объявлен в нескольких твиках",
                        reg.hive.short_name(),
                        reg.key_path,
                        reg.value_name
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Снимает «до»-состояния всех действий твика (реестр и службы).
fn collect_snapshots(
    store: &mut BackupStore,
    tweak: &TweakRule,
) -> Result<Vec<BackupEntry>, EngineError> {
    let mut batch = Vec::with_capacity(tweak.actions.len());
    for action in &tweak.actions {
        match action {
            TweakAction::Registry(reg) => {
                batch.push(store.snapshot_registry(&tweak.id, reg)?);
            }
            TweakAction::Service(svc) => {
                batch.push(store.snapshot_service(&tweak.id, svc)?);
            }
        }
    }
    Ok(batch)
}

/// Полный цикл применения твика: бэкап → сохранение журнала → правка.
pub fn apply_tweak(
    store: &mut BackupStore,
    tweak: &TweakRule,
    dry_run: bool,
) -> Result<(), EngineError> {
    platform::ensure_elevation()?;
    let batch = collect_snapshots(store, tweak)?;
    store.append(batch)?; // журнал на диске до первой правки системы

    if dry_run {
        return Ok(());
    }
    for action in &tweak.actions {
        match action {
            TweakAction::Registry(reg) => registry::apply(reg)?,
            TweakAction::Service(svc) => {
                // Отсутствующей службе нечего менять: цель «не запускается»
                // уже достигнута самой системой.
                if let Err(EngineError::ServiceMissing(_)) = services::apply(svc, false) {
                    continue;
                }
            }
        }
    }
    Ok(())
}

/// Откатывает твик по последнему непрерывному батчу журнала.
pub fn revert_tweak(store: &BackupStore, tweak_id: &str, dry_run: bool) -> Result<(), EngineError> {
    platform::ensure_elevation()?;
    let batch = store.latest_batch_for(tweak_id);
    if batch.is_empty() {
        return Err(EngineError::TweakNotFound(tweak_id.to_string()));
    }
    if dry_run {
        return Ok(());
    }
    for entry in &batch {
        match entry {
            BackupEntry::Registry(reg) => registry::revert(reg)?,
            BackupEntry::Service(svc) => {
                // Служба могла быть удалена после применения — откатывать
                // нечего, это успешный исход.
                if let Err(EngineError::ServiceMissing(_)) = services::revert(svc, false) {
                    continue;
                }
            }
        }
    }
    Ok(())
}

/// Откатывает все затронутые TuneX параметры к первому зафиксированному
/// состоянию («как было до знакомства с программой»).
pub fn revert_all(store: &BackupStore, dry_run: bool) -> Result<usize, EngineError> {
    platform::ensure_elevation()?;
    let originals = store.original_state_entries();
    if originals.is_empty() {
        return Ok(0);
    }
    if dry_run {
        return Ok(originals.len());
    }
    for entry in &originals {
        match entry {
            BackupEntry::Registry(reg) => registry::revert(reg)?,
            BackupEntry::Service(svc) => {
                // Служба могла быть удалена после применения — пропускаем.
                if let Err(EngineError::ServiceMissing(_)) = services::revert(svc, false) {
                    continue;
                }
            }
        }
    }
    Ok(originals.len())
}

/// Проверяет фактическое состояние одного действия на машине.
fn action_matches(action: &TweakAction) -> Result<bool, EngineError> {
    match action {
        TweakAction::Registry(reg) => Ok(registry::read_value(reg)?.as_ref() == Some(&reg.desired)),
        TweakAction::Service(svc) => {
            // Отсутствующая в системе служба (например, Fax на домашнем ПК)
            // приравнивается к уже «не запускается»: твик считается
            // применённым, а не ошибкой на весь каталог.
            match services::read_current(&svc.service_name) {
                Ok(current) => Ok(current.start_kind == svc.desired_start),
                Err(EngineError::ServiceMissing(_)) => Ok(true),
                Err(e) => Err(e),
            }
        }
    }
}

/// Считывает сводку состояний по всему каталогу для интерфейса.
pub fn read_applied_state(tweaks: &[TweakRule]) -> Result<AppliedState, EngineError> {
    let mut items = Vec::with_capacity(tweaks.len());
    let mut applied_count = 0u32;

    for tweak in tweaks {
        let mut any_checked = false;
        let mut any_applied = false;
        let mut all_applied = true;

        for action in &tweak.actions {
            any_checked = true;
            if action_matches(action)? {
                any_applied = true;
            } else {
                all_applied = false;
            }
        }

        let state = match (any_checked, all_applied) {
            // Действий нет — состояние не определить, считаем «по умолчанию».
            (false, _) => TweakState::Default,
            (true, true) => TweakState::Applied,
            (true, false) if any_applied => TweakState::RevertPending,
            (true, false) => TweakState::Default,
        };
        if state == TweakState::Applied {
            applied_count += 1;
        }
        items.push(TweakStateReport {
            tweak_id: tweak.id.clone(),
            state,
        });
    }

    Ok(AppliedState {
        total: tweaks.len() as u32,
        applied: applied_count,
        items,
    })
}

/// Счётчик записей журнала — для строки состояния интерфейса.
pub fn backup_count(store: &BackupStore) -> usize {
    store.entries().len()
}
