//! Слой работы с реестром: чтение, применение и откат значений.
//!
//! Используется крейт `winreg` — тонкая безопасная обёртка над
//! AdvApi32. Тип параметра всегда задаётся явно, чтобы твик не менял
//! REG_DWORD на REG_SZ и наоборот.

use std::borrow::Cow;
use std::io;

use winreg::enums::{
    RegType, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_CREATE_SUB_KEY,
    KEY_READ, KEY_SET_VALUE,
};
use winreg::{RegKey, RegValue};

use crate::error::EngineError;
use crate::models::{
    RegistryAction, RegistryBackupEntry, RegistryHive, RegistryValue, RegistryValueKind,
};

/// Возвращает базовый ключ ветви как открытый `RegKey`.
fn predef(hive: RegistryHive) -> RegKey {
    match hive {
        RegistryHive::LocalMachine => RegKey::predef(HKEY_LOCAL_MACHINE),
        RegistryHive::CurrentUser => RegKey::predef(HKEY_CURRENT_USER),
        RegistryHive::ClassesRoot => RegKey::predef(HKEY_CLASSES_ROOT),
    }
}

/// Отсутствие ключа или значения — ожидаемая ситуация, а не сбой.
fn is_missing(e: &io::Error) -> bool {
    // 2 — ERROR_FILE_NOT_FOUND из Win32.
    e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(2)
}

fn open_key(hive: RegistryHive, key_path: &str, access: u32) -> io::Result<RegKey> {
    predef(hive).open_subkey_with_flags(key_path, access)
}

/// Читает текущее значение параметра в типе, заявленном твиком.
/// Возвращает `Ok(None)`, если ключа или параметра ещё нет.
pub fn read_value(action: &RegistryAction) -> Result<Option<RegistryValue>, EngineError> {
    let key = match open_key(action.hive, &action.key_path, KEY_READ) {
        Ok(k) => k,
        Err(e) if is_missing(&e) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let found = match action.kind {
        RegistryValueKind::Dword => key
            .get_value::<u32, _>(&action.value_name)
            .map(RegistryValue::U32),
        RegistryValueKind::Qword => key
            .get_value::<u64, _>(&action.value_name)
            .map(RegistryValue::U64),
        RegistryValueKind::String => key
            .get_value::<String, _>(&action.value_name)
            .map(RegistryValue::Text),
    };
    match found {
        Ok(v) => Ok(Some(v)),
        Err(e) if is_missing(&e) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Записывает значение строго заявленным типом (REG_DWORD / REG_QWORD / REG_SZ).
pub fn apply(action: &RegistryAction) -> Result<(), EngineError> {
    let key = open_key(
        action.hive,
        &action.key_path,
        KEY_SET_VALUE | KEY_CREATE_SUB_KEY,
    )?;
    write_typed(&key, &action.value_name, action.kind, &action.desired)
}

/// Возвращает параметр к состоянию из журнала: удаляет, если его не было,
/// или восстанавливает исходное значение исходным типом.
pub fn revert(entry: &RegistryBackupEntry) -> Result<(), EngineError> {
    let key = match open_key(entry.hive, &entry.key_path, KEY_SET_VALUE) {
        Ok(k) => k,
        // Ключ исчез после применения (например, его удалила система) —
        // откатывать нечего, это успешный исход.
        Err(e) if is_missing(&e) => return Ok(()),
        Err(e) => return Err(e.into()),
    };

    if !entry.existed_before {
        match key.delete_value(&entry.value_name) {
            Ok(()) => {}
            Err(e) if is_missing(&e) => {}
            Err(e) => return Err(e.into()),
        }
        return Ok(());
    }

    let value = entry.value.as_ref().ok_or_else(|| {
        EngineError::BackupCorrupted(format!(
            "в записи {} нет значения при existed_before = true",
            entry.backup_id
        ))
    })?;
    write_typed(&key, &entry.value_name, entry.kind, value)
}

/// Запись значения с контролем типа: расхождение заявленного и сохранённого
/// типа считается повреждением журнала, а не поводом «писать как получится».
fn write_typed(
    key: &RegKey,
    name: &str,
    kind: RegistryValueKind,
    value: &RegistryValue,
) -> Result<(), EngineError> {
    let raw = match (kind, value) {
        (RegistryValueKind::Dword, RegistryValue::U32(v)) => RegValue {
            bytes: Cow::Owned(v.to_le_bytes().to_vec()),
            vtype: RegType::REG_DWORD,
        },
        (RegistryValueKind::Qword, RegistryValue::U64(v)) => RegValue {
            bytes: Cow::Owned(v.to_le_bytes().to_vec()),
            vtype: RegType::REG_QWORD,
        },
        (RegistryValueKind::String, RegistryValue::Text(v)) => RegValue {
            // REG_SZ хранится как UTF-16LE с завершающим нулём.
            bytes: Cow::Owned(
                v.encode_utf16()
                    .chain(std::iter::once(0))
                    .flat_map(u16::to_le_bytes)
                    .collect(),
            ),
            vtype: RegType::REG_SZ,
        },
        _ => {
            return Err(EngineError::BackupCorrupted(
                "тип значения не совпадает с заявленным в твике".to_string(),
            ))
        }
    };
    key.set_raw_value(name, &raw)?;
    Ok(())
}
