//! Append-only хранилище истории команд в формате JSONL.
//!
//! Гарантирует:
//! - права файла `0600` на Unix при создании, дозаписи и ротации;
//! - устойчивое восстановление при повреждённой JSONL-строке или невалидном
//!   UTF-8 на отдельной строке: проблемные строки пропускаются с записью в
//!   [`LoadReport::warnings`], остальная история сохраняется;
//! - атомарную ротацию при превышении [`StoreConfig::max_entries`] через
//!   временный файл и `rename`;
//! - проверку фильтрации [`HistoryFilter::should_record`] перед записью.

mod fs_perms;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{HistoryError, HistoryResult};
use crate::hooks::HistoryFilter;
use crate::model::HistoryEntry;

pub(crate) use fs_perms::write_atomic_private;

/// Лимит записей по умолчанию до запуска ротации файла истории.
pub const DEFAULT_MAX_ENTRIES: usize = 50_000;
/// Максимальный размер одной строки JSONL при потоковом чтении (1 МиБ).
pub const MAX_LINE_BYTES: usize = 1024 * 1024;
// Сентинел кэша: число записей на диске ещё не вычислено.
const UNKNOWN_COUNT: usize = usize::MAX;

/// Конфигурация хранилища истории [`HistoryStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreConfig {
    /// Путь к файлу журнала JSONL.
    pub path: PathBuf,
    /// Максимальное число хранимых записей после ротации (`0` — без лимита).
    pub max_entries: usize,
}

impl StoreConfig {
    /// Создаёт конфигурацию с указанным путём и лимитом записей по умолчанию.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            max_entries: DEFAULT_MAX_ENTRIES,
        }
    }

    /// Переопределяет максимальное число записей до ротации.
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries;
        self
    }
}

/// Результат загрузки журнала JSONL с диагностикой пропущенных строк.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// Успешно загруженные записи истории в порядке файла.
    pub entries: Vec<HistoryEntry>,
    /// Количество пропущенных повреждённых или не-UTF-8 строк.
    pub skipped_lines: usize,
    /// Человекочитаемые предупреждения по каждой пропущенной строке.
    pub warnings: Vec<String>,
}

/// Управляет append-only журналом команд [`HistoryEntry`] на диске.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    config: StoreConfig,
    // Кэшированное число записей на диске; UNKNOWN_COUNT требует пересчёта.
    cached_count: Arc<AtomicUsize>,
}

impl HistoryStore {
    /// Создаёт экземпляр хранилища с заданной конфигурацией.
    pub fn new(config: StoreConfig) -> Self {
        Self {
            config,
            cached_count: Arc::new(AtomicUsize::new(UNKNOWN_COUNT)),
        }
    }

    /// Возвращает путь к файлу журнала JSONL.
    pub fn path(&self) -> &Path {
        &self.config.path
    }

    /// Возвращает текущую конфигурацию хранилища.
    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    /// Дозаписывает одну запись, если её пропускает `filter`, и при
    /// необходимости выполняет атомарную ротацию.
    ///
    /// Возвращает `Ok(true)`, если запись была добавлена, и `Ok(false)`,
    /// если фильтр отклонил её.
    pub fn append<F: HistoryFilter + ?Sized>(
        &self,
        entry: &HistoryEntry,
        filter: &F,
    ) -> HistoryResult<bool> {
        if !filter.should_record(entry) {
            return Ok(false);
        }
        let line = entry.to_jsonl_line()?;
        self.append_raw_line(&line)?;
        self.maybe_rotate_after_append()?;
        Ok(true)
    }

    /// Потоково загружает корректные записи из файла с лимитом длины строки,
    /// безопасно пропуская битый UTF-8, повреждённый JSONL и слишком длинные
    /// строки с заполнением предупреждений в [`LoadReport`].
    pub fn load(&self) -> HistoryResult<LoadReport> {
        if !self.config.path.exists() {
            return Ok(LoadReport::default());
        }
        let file = File::open(&self.config.path)
            .map_err(|err| HistoryError::io("открытие файла истории", &err))?;
        let mut reader = BufReader::new(file);
        read_jsonl_report(&mut reader, MAX_LINE_BYTES)
    }

    /// Принудительно усекает журнал до последних `max_entries` записей,
    /// выполняя атомарную перезапись с сохранением прав `0600`.
    pub fn rotate_if_needed(&self) -> HistoryResult<usize> {
        let limit = self.config.max_entries;
        if limit == 0 {
            return Ok(0);
        }
        let report = self.load()?;
        if report.entries.len() <= limit {
            self.cached_count
                .store(report.entries.len(), Ordering::Relaxed);
            return Ok(0);
        }
        let drop_count = report.entries.len() - limit;
        let kept = &report.entries[drop_count..];
        let payload = encode_entries_jsonl(kept)?;
        write_atomic_private(&self.config.path, payload.as_bytes())?;
        self.cached_count.store(kept.len(), Ordering::Relaxed);
        Ok(drop_count)
    }

    fn maybe_rotate_after_append(&self) -> HistoryResult<()> {
        let limit = self.config.max_entries;
        if limit == 0 {
            return Ok(());
        }
        let current = self.cached_count.load(Ordering::Relaxed);
        if current != UNKNOWN_COUNT && current < limit {
            let next = current.saturating_add(1);
            self.cached_count.store(next, Ordering::Relaxed);
            if next <= limit {
                return Ok(());
            }
        }
        let _ = self.rotate_if_needed()?;
        Ok(())
    }

    fn append_raw_line(&self, line: &str) -> HistoryResult<()> {
        let mut file = fs_perms::open_append_private(&self.config.path)?;
        file.write_all(line.as_bytes())
            .map_err(|err| HistoryError::io("запись строки истории", &err))?;
        file.write_all(b"\n")
            .map_err(|err| HistoryError::io("запись перевода строки", &err))?;
        file.flush()
            .map_err(|err| HistoryError::io("сброс буфера истории", &err))
    }
}

enum BoundedLine {
    Eof,
    Line(Vec<u8>),
    TooLong,
}

fn read_jsonl_report<R: BufRead>(reader: &mut R, max_bytes: usize) -> HistoryResult<LoadReport> {
    let mut report = LoadReport::default();
    let mut line_no = 0usize;
    loop {
        line_no += 1;
        match read_bounded_line(reader, max_bytes)
            .map_err(|err| HistoryError::io("чтение строки истории", &err))?
        {
            BoundedLine::Eof => break,
            BoundedLine::TooLong => record_warning(
                &mut report,
                format!("строка {line_no}: превышен лимит размера ({max_bytes} байт)"),
            ),
            BoundedLine::Line(raw) => handle_loaded_line(&mut report, &raw, line_no),
        }
    }
    Ok(report)
}

fn handle_loaded_line(report: &mut LoadReport, raw: &[u8], line_no: usize) {
    let trimmed = trim_ascii_cr(raw);
    if is_blank_bytes(trimmed) {
        return;
    }
    match parse_single_line(trimmed, line_no) {
        Ok(entry) => report.entries.push(entry),
        Err(warning) => record_warning(report, warning),
    }
}

fn record_warning(report: &mut LoadReport, warning: String) {
    report.skipped_lines += 1;
    report.warnings.push(warning);
}

fn read_bounded_line<R: BufRead>(reader: &mut R, max_bytes: usize) -> std::io::Result<BoundedLine> {
    let mut out = Vec::new();
    let mut too_long = false;
    let mut saw_any = false;
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok(finish_bounded_line(out, too_long, saw_any));
        }
        saw_any = true;
        if let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            append_bounded(&mut out, &buf[..pos], max_bytes, &mut too_long);
            reader.consume(pos + 1);
            return Ok(finish_bounded_line(out, too_long, true));
        }
        append_bounded(&mut out, buf, max_bytes, &mut too_long);
        let consumed = buf.len();
        reader.consume(consumed);
    }
}

fn append_bounded(out: &mut Vec<u8>, chunk: &[u8], max_bytes: usize, too_long: &mut bool) {
    if *too_long {
        return;
    }
    if out.len().saturating_add(chunk.len()) <= max_bytes {
        out.extend_from_slice(chunk);
    } else {
        *too_long = true;
        out.clear();
    }
}

fn finish_bounded_line(out: Vec<u8>, too_long: bool, saw_any: bool) -> BoundedLine {
    if !saw_any {
        BoundedLine::Eof
    } else if too_long {
        BoundedLine::TooLong
    } else {
        BoundedLine::Line(out)
    }
}

fn parse_single_line(line_bytes: &[u8], line_no: usize) -> Result<HistoryEntry, String> {
    let text = std::str::from_utf8(line_bytes)
        .map_err(|err| format!("строка {line_no}: невалидный UTF-8 ({err})"))?;
    HistoryEntry::from_jsonl_line(text)
        .map_err(|err| format!("строка {line_no}: повреждённый JSONL ({err})"))
}

fn encode_entries_jsonl(entries: &[HistoryEntry]) -> HistoryResult<String> {
    let mut out = String::new();
    for entry in entries {
        out.push_str(&entry.to_jsonl_line()?);
        out.push('\n');
    }
    Ok(out)
}

fn trim_ascii_cr(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\r").unwrap_or(bytes)
}

fn is_blank_bytes(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::NoopHistoryHooks;
    use std::fs;

    fn temp_path(label: &str) -> PathBuf {
        let pid = std::process::id();
        std::env::temp_dir().join(format!("dimash_history_store_{pid}_{label}.jsonl"))
    }

    fn make_entry(id: u64, cmd: &str) -> HistoryEntry {
        HistoryEntry {
            id,
            ts: 1000 + id,
            cmd: cmd.to_string(),
            cwd: "/tmp".to_string(),
            exit_code: 0,
            duration_ms: 10,
            context: "default".to_string(),
            host: "host".to_string(),
        }
    }

    #[test]
    fn appends_reloads_and_rotates_with_cleanup() {
        let path = temp_path("rotate");
        let _ = fs::remove_file(&path);
        let store = HistoryStore::new(StoreConfig::new(&path).with_max_entries(2));
        let hooks = NoopHistoryHooks;

        assert!(store.append(&make_entry(1, "echo один"), &hooks).unwrap());
        assert!(!store.append(&make_entry(2, " secret"), &hooks).unwrap());
        assert!(store.append(&make_entry(3, "echo два"), &hooks).unwrap());
        assert!(store.append(&make_entry(4, "echo три"), &hooks).unwrap());

        let report = store.load().unwrap();
        assert_eq!(report.skipped_lines, 0);
        assert_eq!(report.entries.len(), 2);
        assert_eq!(report.entries[0].id, 3);
        assert_eq!(report.entries[1].id, 4);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn recovers_from_corrupt_jsonl_and_invalid_utf8_lines() {
        let path = temp_path("recover");
        let _ = fs::remove_file(&path);
        let good = make_entry(1, "ls").to_jsonl_line().unwrap();
        let mut raw = Vec::new();
        raw.extend_from_slice(good.as_bytes());
        raw.extend_from_slice(b"\n{broken json\n");
        raw.extend_from_slice(&[0xff, 0xfe, b'\n']);
        raw.extend_from_slice(make_entry(2, "pwd").to_jsonl_line().unwrap().as_bytes());
        raw.push(b'\n');
        fs::write(&path, raw).unwrap();

        let store = HistoryStore::new(StoreConfig::new(&path));
        let report = store.load().unwrap();
        assert_eq!(report.entries.len(), 2);
        assert_eq!(report.skipped_lines, 2);
        assert_eq!(report.warnings.len(), 2);
        let _ = fs::remove_file(&path);
    }
}
