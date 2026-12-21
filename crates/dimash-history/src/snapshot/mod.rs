//! Снимки сбоев (`IncidentSnapshot`), их хранилище и ротация.
//!
//! Автоматически фиксируют контекст завершившихся с ошибкой команд (или
//! при ручном вызове `report`): аргументы, `cwd`, код возврата,
//! длительность, [`EnvDiff`] с маскированием секретов и хвосты
//! `stdout`/`stderr` из [`TailRingBuffer`]. Файлы хранятся с правами
//! `0600` на Unix и ротируются по числу снимков и суммарному размеру.

pub mod env_diff;
pub mod tail_buffer;

use std::fs;
use std::path::{Path, PathBuf};

use dimash_data::{DataValue, decode_json, encode_json_compact};

use crate::error::{HistoryError, HistoryResult};
use crate::hooks::SnapshotPolicy;
use crate::model::{req_i32, req_string, req_string_list, req_u64, u64_to_i64};
use crate::store::write_atomic_private;

pub use env_diff::{
    DEFAULT_SECRET_PATTERNS, EnvChange, EnvDiff, MASKED_VALUE, compute_env_diff, is_secret_key,
    mask_secret_value,
};
pub use tail_buffer::TailRingBuffer;

/// Максимальный размер одного хвоста `stdout`/`stderr` по умолчанию (16 КиБ).
pub const DEFAULT_MAX_TAIL_BYTES: usize = 16 * 1024;
/// Максимальное число хранимых снимков по умолчанию.
pub const DEFAULT_MAX_SNAPSHOT_COUNT: usize = 100;
/// Максимальный суммарный размер каталога снимков по умолчанию (10 МиБ).
pub const DEFAULT_MAX_SNAPSHOT_BYTES: u64 = 10 * 1024 * 1024;
// Максимальный допустимый размер одного файла снимка при чтении (10 МиБ).
const MAX_SNAPSHOT_FILE_BYTES: u64 = DEFAULT_MAX_SNAPSHOT_BYTES;

/// Снимок состояния оболочки в момент сбоя команды или ручного `report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncidentSnapshot {
    /// Идентификатор снимка.
    pub id: u64,
    /// Временная метка в секундах Unix epoch.
    pub ts: u64,
    /// Имя исполняемой команды.
    pub command: String,
    /// Аргументы команды.
    pub args: Vec<String>,
    /// Рабочий каталог на момент запуска.
    pub cwd: String,
    /// Код возврата процесса.
    pub exit_code: i32,
    /// Длительность выполнения в миллисекундах.
    pub duration_ms: u64,
    /// Активный контекст/профиль оболочки.
    pub context: String,
    /// Имя хоста.
    pub host: String,
    /// Разница окружения с уже замаскированными секретами.
    pub env_diff: EnvDiff,
    /// Хвост `stdout` (безопасный UTF-8).
    pub stdout_tail: String,
    /// Хвост `stderr` (безопасный UTF-8).
    pub stderr_tail: String,
}

impl IncidentSnapshot {
    /// Преобразует снимок в [`DataValue::Record`] с фиксированным порядком полей.
    pub fn to_data_value(&self) -> DataValue {
        DataValue::Record(vec![
            kv_int("id", i64::try_from(self.id).unwrap_or(i64::MAX)),
            kv_int("ts", i64::try_from(self.ts).unwrap_or(i64::MAX)),
            kv_str("command", &self.command),
            ("args".to_string(), strings_to_list(&self.args)),
            kv_str("cwd", &self.cwd),
            kv_int("exit_code", i64::from(self.exit_code)),
            kv_int(
                "duration_ms",
                i64::try_from(self.duration_ms).unwrap_or(i64::MAX),
            ),
            kv_str("context", &self.context),
            kv_str("host", &self.host),
            ("env_diff".to_string(), env_diff_to_value(&self.env_diff)),
            kv_str("stdout_tail", &self.stdout_tail),
            kv_str("stderr_tail", &self.stderr_tail),
        ])
    }

    /// Проверяемо преобразует снимок в [`DataValue::Record`], отклоняя
    /// переполнение `u64` -> `i64`.
    pub(crate) fn try_to_data_value(&self) -> HistoryResult<DataValue> {
        Ok(DataValue::Record(vec![
            kv_int("id", u64_to_i64(self.id, "id")?),
            kv_int("ts", u64_to_i64(self.ts, "ts")?),
            kv_str("command", &self.command),
            ("args".to_string(), strings_to_list(&self.args)),
            kv_str("cwd", &self.cwd),
            kv_int("exit_code", i64::from(self.exit_code)),
            kv_int("duration_ms", u64_to_i64(self.duration_ms, "duration_ms")?),
            kv_str("context", &self.context),
            kv_str("host", &self.host),
            ("env_diff".to_string(), env_diff_to_value(&self.env_diff)),
            kv_str("stdout_tail", &self.stdout_tail),
            kv_str("stderr_tail", &self.stderr_tail),
        ]))
    }

    /// Восстанавливает снимок из [`DataValue::Record`].
    pub fn from_data_value(value: &DataValue) -> HistoryResult<Self> {
        if !matches!(value, DataValue::Record(_)) {
            return Err(HistoryError::invalid_entry(
                "ожидался JSON-объект для снимка сбоя",
            ));
        }
        let env_val = value
            .record_get("env_diff")
            .ok_or_else(|| HistoryError::invalid_entry("отсутствует поле env_diff"))?;
        Ok(Self {
            id: req_u64(value, "id")?,
            ts: req_u64(value, "ts")?,
            command: req_string(value, "command")?,
            args: req_string_list(value, "args")?,
            cwd: req_string(value, "cwd")?,
            exit_code: req_i32(value, "exit_code")?,
            duration_ms: req_u64(value, "duration_ms")?,
            context: req_string(value, "context")?,
            host: req_string(value, "host")?,
            env_diff: env_diff_from_value(env_val)?,
            stdout_tail: req_string(value, "stdout_tail")?,
            stderr_tail: req_string(value, "stderr_tail")?,
        })
    }

    /// Кодирует снимок в компактный JSON через `dimash-data`.
    pub fn to_json_compact(&self) -> HistoryResult<String> {
        encode_json_compact(&self.try_to_data_value()?).map_err(|err| HistoryError::codec(&err))
    }

    /// Разбирает снимок из строки JSON.
    pub fn from_json(text: &str) -> HistoryResult<Self> {
        let val = decode_json(text).map_err(|err| HistoryError::codec(&err))?;
        Self::from_data_value(&val)
    }
}

/// Конфигурация каталога снимков [`SnapshotStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotConfig {
    /// Каталог хранения файлов снимков (`incident_<id>.json`).
    pub dir: PathBuf,
    /// Максимальное число хранимых файлов снимков (`0` — без лимита).
    pub max_count: usize,
    /// Максимальный суммарный размер файлов снимков в байтах (`0` — без лимита).
    pub max_total_bytes: u64,
}

impl SnapshotConfig {
    /// Создаёт конфигурацию каталога снимков с лимитами по умолчанию.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            max_count: DEFAULT_MAX_SNAPSHOT_COUNT,
            max_total_bytes: DEFAULT_MAX_SNAPSHOT_BYTES,
        }
    }

    /// Задаёт лимит по количеству снимков.
    pub fn with_max_count(mut self, max_count: usize) -> Self {
        self.max_count = max_count;
        self
    }

    /// Задаёт лимит по суммарному размеру каталога снимков в байтах.
    pub fn with_max_total_bytes(mut self, max_total_bytes: u64) -> Self {
        self.max_total_bytes = max_total_bytes;
        self
    }
}

/// Результат чтения всех снимков из каталога с диагностикой ошибок.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotLoadReport {
    /// Успешно прочитанные снимки, отсортированные по возрастанию `id`.
    pub snapshots: Vec<IncidentSnapshot>,
    /// Предупреждения по повреждённым или нечитаемым файлам.
    pub warnings: Vec<String>,
}

/// Хранилище снимков сбоев на диске с авто-политикой и ротацией.
#[derive(Debug, Clone)]
pub struct SnapshotStore {
    config: SnapshotConfig,
}

impl SnapshotStore {
    /// Создаёт хранилище снимков для указанной конфигурации.
    pub fn new(config: SnapshotConfig) -> Self {
        Self { config }
    }

    /// Возвращает путь к каталогу снимков.
    pub fn dir(&self) -> &Path {
        &self.config.dir
    }

    /// Сохраняет снимок с проверкой политики `policy` и последующей ротацией.
    ///
    /// Возвращает `Ok(Some(path))`, если снимок записан, или `Ok(None)`,
    /// если политика отклонила сохранение.
    pub fn save_if_allowed<P: SnapshotPolicy + ?Sized>(
        &self,
        snapshot: IncidentSnapshot,
        manual_report: bool,
        policy: &P,
    ) -> HistoryResult<Option<PathBuf>> {
        if !policy.should_snapshot(snapshot.exit_code, &snapshot.command, manual_report) {
            return Ok(None);
        }
        let transformed = policy.transform_snapshot(snapshot);
        let path = self.snapshot_path(transformed.id);
        let json = transformed.to_json_compact()?;
        write_atomic_private(&path, json.as_bytes())?;
        self.rotate()?;
        Ok(Some(path))
    }

    /// Загружает все корректные снимки из каталога в порядке возрастания `id`.
    pub fn load_all(&self) -> HistoryResult<SnapshotLoadReport> {
        let mut report = SnapshotLoadReport::default();
        if !self.config.dir.exists() {
            return Ok(report);
        }
        for path in list_snapshot_files(&self.config.dir)? {
            match load_snapshot_file(&path) {
                Ok(snap) => report.snapshots.push(snap),
                Err(err) => report.warnings.push(format!("{}: {err}", path.display())),
            }
        }
        report.snapshots.sort_by_key(|s| s.id);
        Ok(report)
    }

    /// Удаляет старейшие снимки, пока не будут соблюдены лимиты по количеству
    /// и суммарному размеру.
    pub fn rotate(&self) -> HistoryResult<usize> {
        if !self.config.dir.exists() {
            return Ok(0);
        }
        let mut files = collect_sized_files(&self.config.dir)?;
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut total: u64 = files.iter().map(|(_, size)| *size).sum();
        let mut drop_from = 0usize;
        while drop_from < files.len()
            && needs_rotation(files.len() - drop_from, total, &self.config)
        {
            let (path, size) = &files[drop_from];
            let _ = fs::remove_file(path);
            total = total.saturating_sub(*size);
            drop_from += 1;
        }
        Ok(drop_from)
    }

    fn snapshot_path(&self, id: u64) -> PathBuf {
        self.config.dir.join(format!("incident_{id:020}.json"))
    }
}

fn needs_rotation(count: usize, total_bytes: u64, cfg: &SnapshotConfig) -> bool {
    let over_count = cfg.max_count > 0 && count > cfg.max_count;
    let over_bytes = cfg.max_total_bytes > 0 && total_bytes > cfg.max_total_bytes;
    over_count || over_bytes
}

fn list_snapshot_files(dir: &Path) -> HistoryResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    let entries =
        fs::read_dir(dir).map_err(|err| HistoryError::io("чтение каталога снимков", &err))?;
    for entry in entries {
        let entry = entry.map_err(|err| HistoryError::io("обход каталога снимков", &err))?;
        let path = entry.path();
        if is_snapshot_json(&path) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn collect_sized_files(dir: &Path) -> HistoryResult<Vec<(PathBuf, u64)>> {
    let mut sized = Vec::new();
    for path in list_snapshot_files(dir)? {
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        sized.push((path, size));
    }
    Ok(sized)
}

fn is_snapshot_json(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.starts_with("incident_") && name.ends_with(".json")
}

fn load_snapshot_file(path: &Path) -> HistoryResult<IncidentSnapshot> {
    let meta = fs::metadata(path).map_err(|err| HistoryError::io("метаданные снимка", &err))?;
    if meta.len() > MAX_SNAPSHOT_FILE_BYTES {
        return Err(HistoryError::invalid_entry(format!(
            "файл снимка превышает лимит {MAX_SNAPSHOT_FILE_BYTES} байт"
        )));
    }
    let text =
        fs::read_to_string(path).map_err(|err| HistoryError::io("чтение файла снимка", &err))?;
    IncidentSnapshot::from_json(&text)
}

fn kv_str(key: &str, value: &str) -> (String, DataValue) {
    (key.to_string(), DataValue::String(value.to_string()))
}

fn kv_int(key: &str, value: i64) -> (String, DataValue) {
    (key.to_string(), DataValue::Int(value))
}

fn strings_to_list(items: &[String]) -> DataValue {
    DataValue::List(items.iter().cloned().map(DataValue::String).collect())
}

fn env_diff_to_value(diff: &EnvDiff) -> DataValue {
    let added = pairs_to_list(&diff.added);
    let removed = pairs_to_list(&diff.removed);
    let changed = DataValue::List(
        diff.changed
            .iter()
            .map(|c| {
                DataValue::Record(vec![
                    ("name".to_string(), DataValue::String(c.name.clone())),
                    ("before".to_string(), DataValue::String(c.before.clone())),
                    ("after".to_string(), DataValue::String(c.after.clone())),
                ])
            })
            .collect(),
    );
    DataValue::Record(vec![
        ("added".to_string(), added),
        ("changed".to_string(), changed),
        ("removed".to_string(), removed),
    ])
}

fn pairs_to_list(pairs: &[(String, String)]) -> DataValue {
    DataValue::List(
        pairs
            .iter()
            .map(|(k, v)| {
                DataValue::Record(vec![
                    ("name".to_string(), DataValue::String(k.clone())),
                    ("value".to_string(), DataValue::String(v.clone())),
                ])
            })
            .collect(),
    )
}

fn env_diff_from_value(value: &DataValue) -> HistoryResult<EnvDiff> {
    Ok(EnvDiff {
        added: pairs_from_field(value, "added")?,
        changed: changes_from_field(value, "changed")?,
        removed: pairs_from_field(value, "removed")?,
    })
}

fn pairs_from_field(value: &DataValue, key: &str) -> HistoryResult<Vec<(String, String)>> {
    let Some(DataValue::List(items)) = value.record_get(key) else {
        return Err(HistoryError::invalid_entry(format!(
            "ожидался массив {key} в env_diff"
        )));
    };
    items
        .iter()
        .map(|item| Ok((req_string(item, "name")?, req_string(item, "value")?)))
        .collect()
}

fn changes_from_field(value: &DataValue, key: &str) -> HistoryResult<Vec<EnvChange>> {
    let Some(DataValue::List(items)) = value.record_get(key) else {
        return Err(HistoryError::invalid_entry(format!(
            "ожидался массив {key} в env_diff"
        )));
    };
    items
        .iter()
        .map(|item| {
            Ok(EnvChange {
                name: req_string(item, "name")?,
                before: req_string(item, "before")?,
                after: req_string(item, "after")?,
            })
        })
        .collect()
}
