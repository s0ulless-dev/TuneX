//! Декларативная модель TuneX.
//!
//! Все структуры совпадают с JSON-схемой каталога твиков
//! (`src-tauri/tweaks/*.json`) и журнала резервных копий (`backup.json`).
//! Движок принимает и возвращает только типизированные данные — без
//! динамических `Value`-структур.

use serde::{Deserialize, Serialize};

/// Ветвь реестра, поддерживаемая движком.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegistryHive {
    /// HKEY_LOCAL_MACHINE — параметры, общие для всех пользователей.
    #[serde(rename = "HKLM")]
    LocalMachine,
    /// HKEY_CURRENT_USER — параметры текущего пользователя.
    #[serde(rename = "HKCU")]
    CurrentUser,
    /// HKEY_CLASSES_ROOT — регистрация классов и расширений.
    #[serde(rename = "HKCR")]
    ClassesRoot,
}

impl RegistryHive {
    /// Короткое имя ветви, как оно принято в документации Microsoft.
    pub fn short_name(self) -> &'static str {
        match self {
            RegistryHive::LocalMachine => "HKLM",
            RegistryHive::CurrentUser => "HKCU",
            RegistryHive::ClassesRoot => "HKCR",
        }
    }
}

/// Тип значения реестра, заявленный в твике.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryValueKind {
    /// REG_DWORD — 32-битное беззнаковое число.
    Dword,
    /// REG_QWORD — 64-битное беззнаковое число.
    Qword,
    /// REG_SZ — строка Unicode.
    String,
}

/// Значение параметра реестра в каталоге, бэкапе или результате чтения.
/// `untagged` позволяет писать в JSON компактно: `1`, `"CoD.exe"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RegistryValue {
    U32(u32),
    U64(u64),
    Text(String),
}

/// Действие над одним параметром реестра.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryAction {
    /// Ветвь реестра.
    pub hive: RegistryHive,
    /// Путь ключа без ветви, например `SOFTWARE\Policies\Microsoft\Windows\DataCollection`.
    pub key_path: String,
    /// Имя параметра; пустая строка означает параметр по умолчанию.
    pub value_name: String,
    /// Заявленный тип параметра.
    pub kind: RegistryValueKind,
    /// Целевое значение после применения твика.
    pub desired: RegistryValue,
}

/// Тип запуска службы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStartKind {
    /// Автоматически.
    Automatic,
    /// Автоматически (отложенный запуск).
    AutomaticDelayed,
    /// Вручную.
    Manual,
    /// Отключена.
    Disabled,
}

/// Действие над службой Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceAction {
    /// Короткое имя службы — то, что передаётся диспетчеру служб (SCM).
    pub service_name: String,
    /// Целевой тип запуска.
    pub desired_start: ServiceStartKind,
    /// Останавливать ли службу, если она работает в момент применения.
    pub stop_before_change: bool,
}

/// Конкретное действие движка. Тег `type` различает варианты в JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TweakAction {
    /// Изменение параметра реестра.
    Registry(RegistryAction),
    /// Изменение типа запуска службы.
    Service(ServiceAction),
}

/// Категория настроек для навигации интерфейса.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TweakCategory {
    /// Система.
    System,
    /// Службы.
    Services,
    /// Игры и отклик.
    Responsiveness,
    /// Сеть.
    Network,
    /// Приватность.
    Privacy,
}

/// Уровень риска твика. Показывается пользователю обязательным бейджем.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    /// Безопасно: влияет на один аспект, мгновенно откатывается.
    Safe,
    /// Осмотрительно: меняет поведение служб и системных подсистем.
    Cautious,
    /// Для продвинутых: заметно меняет режим работы ОС.
    Advanced,
}

/// Декларативное правило: одна настройка Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TweakRule {
    /// Уникальный идентификатор, kebab-case, английский, смысловой.
    pub id: String,
    /// Короткое название для карточки.
    pub title: String,
    /// Понятное описание: что делает твик и что изменится после применения.
    pub description: String,
    /// Категория для бокового меню.
    pub category: TweakCategory,
    /// Уровень риска.
    pub risk: RiskLevel,
    /// Ссылки на официальную документацию Microsoft Learn.
    pub references: Vec<String>,
    /// Упорядоченный список действий движка.
    pub actions: Vec<TweakAction>,
}

/// Корневой объект файла каталога твиков.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TweakCatalog {
    /// Список правил.
    pub tweaks: Vec<TweakRule>,
}

/// Запись журнала: состояние одного параметра реестра до применения твика.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryBackupEntry {
    /// Уникальный идентификатор записи.
    pub backup_id: String,
    /// Идентификатор твика, к которому относится запись.
    pub tweak_id: String,
    /// Момент создания записи, RFC 3339, UTC.
    pub created_at_utc: String,
    /// Ветвь реестра.
    pub hive: RegistryHive,
    /// Путь ключа без ветви.
    pub key_path: String,
    /// Имя параметра (пустая строка — параметр по умолчанию).
    pub value_name: String,
    /// Заявленный тип параметра — восстанавливается при откате без изменений.
    pub kind: RegistryValueKind,
    /// Существовал ли параметр до применения. Если false — при откате удаляется.
    pub existed_before: bool,
    /// Значение до применения; None допустимо только при existed_before = false.
    pub value: Option<RegistryValue>,
}

/// Запись журнала: состояние службы до применения твика.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceBackupEntry {
    /// Уникальный идентификатор записи.
    pub backup_id: String,
    /// Идентификатор твика, к которому относится запись.
    pub tweak_id: String,
    /// Момент создания записи, RFC 3339, UTC.
    pub created_at_utc: String,
    /// Короткое имя службы.
    pub service_name: String,
    /// Тип запуска до применения.
    pub start_kind: ServiceStartKind,
    /// Отложенный автозапуск до применения, если флаг удалось прочитать.
    pub delayed_autostart: Option<bool>,
    /// Работала ли служба в момент применения твика.
    pub was_running: bool,
}

/// Одна запись журнала резервных копий. Тег `type` различает варианты.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackupEntry {
    /// Состояние параметра реестра до применения.
    Registry(RegistryBackupEntry),
    /// Состояние службы до применения.
    Service(ServiceBackupEntry),
}

impl BackupEntry {
    /// Идентификатор твика, к которому относится запись.
    pub fn tweak_id(&self) -> &str {
        match self {
            BackupEntry::Registry(e) => &e.tweak_id,
            BackupEntry::Service(e) => &e.tweak_id,
        }
    }
}

/// Содержимое файла `backup.json` рядом с программой.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupLog {
    /// Записи в хронологическом порядке.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<BackupEntry>,
}

/// Фактическое состояние твика на машине пользователя.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TweakState {
    /// Настройка не применялась или уже возвращена к исходному виду.
    Default,
    /// Все действия твика сейчас дают целевые значения.
    Applied,
    /// Применялся ранее, но текущее состояние системы от него отличается
    /// (например, значение изменила другая программа).
    RevertPending,
}

/// Сводка состояний по всему каталогу для интерфейса.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppliedState {
    /// Всего твиков в каталоге.
    pub total: u32,
    /// Сколько твиков сейчас применено.
    pub applied: u32,
    /// Состояние каждого твика.
    pub items: Vec<TweakStateReport>,
}

/// Отчёт о состоянии одного твика.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TweakStateReport {
    /// Идентификатор твика.
    pub tweak_id: String,
    /// Состояние на текущей машине.
    pub state: TweakState,
}
