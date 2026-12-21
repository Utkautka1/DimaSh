//! Атомарное хранение списка доверенных файлов на диске без внешних сериализаторов.
//!
//! Формат записи: `<64-hex-sha256> <byte_len>:<utf8_path>\n`. Префикс длины
//! гарантирует однозначный round-trip даже для путей с пробелами, табами и `\n`.
//! Запись выполняется через временный файл в той же директории, `chmod 0600`
//! (на Unix) и атомарный `rename`, чтобы при сбое не повредить allowlist.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{ContextError, ContextResult};
use crate::trust::sha256::is_valid_sha256_hex;

/// Максимальный допустимый размер файла списка доверенных конфигураций (16 МиБ).
const MAX_STORE_BYTES: u64 = 16 * 1024 * 1024;

/// Счётчик временных файлов в текущем процессе для защиты от коллизий имён.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Страж удаления временного файла при ошибке до успешного атомарного `rename`.
struct TempFileGuard {
    path: PathBuf,
    active: bool,
}

impl TempFileGuard {
    /// Создаёт страж для временного файла `path`.
    fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    /// Отключает удаление после успешного `rename`.
    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Загружает карту `canonical_path -> sha256_hex` из файла хранилища.
///
/// Если файл отсутствует, возвращает пустую карту (fail-safe: ничего не доверено).
pub(crate) fn load_entries(store_path: &Path) -> ContextResult<BTreeMap<PathBuf, String>> {
    let file = match File::open(store_path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(err) => return Err(ContextError::io(&err, Some(store_path.to_path_buf()))),
    };
    let content = read_bounded_store(file, store_path)?;
    parse_entries(&content)
}

/// Читает файл trust store с жёстким ограничением размера [`MAX_STORE_BYTES`].
fn read_bounded_store(file: File, store_path: &Path) -> ContextResult<String> {
    let meta = file
        .metadata()
        .map_err(|err| ContextError::io(&err, Some(store_path.to_path_buf())))?;
    if !meta.is_file() || meta.len() > MAX_STORE_BYTES {
        return Err(ContextError::invalid_trust_store(
            "trust store не является обычным файлом или превышает лимит размера",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_STORE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| ContextError::io(&err, Some(store_path.to_path_buf())))?;
    if bytes.len() as u64 > MAX_STORE_BYTES {
        return Err(ContextError::invalid_trust_store(
            "файл trust store превышает допустимый размер",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| ContextError::invalid_trust_store("trust store содержит некорректный UTF-8"))
}

/// Сериализует карту доверенных путей в текстовый формат с префиксом длины.
pub(crate) fn serialize_entries(entries: &BTreeMap<PathBuf, String>) -> ContextResult<String> {
    let mut out = String::new();
    for (path, hash) in entries {
        let path_str = path.to_str().ok_or_else(|| {
            ContextError::invalid_trust_store(format!(
                "путь содержит не-UTF-8 символы: {}",
                path.display()
            ))
        })?;
        out.push_str(hash);
        out.push(' ');
        out.push_str(&path_str.len().to_string());
        out.push(':');
        out.push_str(path_str);
        out.push('\n');
    }
    Ok(out)
}

/// Разбирает текстовое представление allowlist обратно в карту `path -> sha256`.
fn parse_entries(content: &str) -> ContextResult<BTreeMap<PathBuf, String>> {
    let mut map = BTreeMap::new();
    let mut rest = content;
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix('\n') {
            rest = stripped;
            continue;
        }
        let (path, hash, next) = parse_one_entry(rest)?;
        if map.insert(path, hash).is_some() {
            return Err(ContextError::invalid_trust_store(
                "дублирующийся путь в trust store",
            ));
        }
        rest = next;
    }
    Ok(map)
}

/// Разбирает одну запись формата `<64-hex> <byte_len>:<path>\n` и возвращает остаток.
fn parse_one_entry(input: &str) -> ContextResult<(PathBuf, String, &str)> {
    let (hash, after_hash) = input
        .split_once(' ')
        .ok_or_else(|| ContextError::invalid_trust_store("отсутствует разделитель хэша"))?;
    if !is_valid_sha256_hex(hash) {
        return Err(ContextError::invalid_trust_store(format!(
            "некорректный SHA-256 хэш в trust store: {hash}"
        )));
    }
    let (len_str, after_colon) = after_hash
        .split_once(':')
        .ok_or_else(|| ContextError::invalid_trust_store("отсутствует разделитель длины пути"))?;
    let path_len = parse_path_len(len_str)?;
    let (path, tail) = split_entry_path(after_colon, path_len)?;
    let next = strip_entry_newline(tail)?;
    Ok((path, hash.to_ascii_lowercase(), next))
}

/// Извлекает абсолютный путь длиной `path_len` байт и возвращает оставшийся хвост.
fn split_entry_path(after_colon: &str, path_len: usize) -> ContextResult<(PathBuf, &str)> {
    let path_slice = after_colon
        .get(..path_len)
        .ok_or_else(|| ContextError::invalid_trust_store("обрезанная запись пути в trust store"))?;
    let path = PathBuf::from(path_slice);
    if !path.is_absolute() {
        return Err(ContextError::invalid_trust_store(
            "путь в trust store должен быть абсолютным",
        ));
    }
    let tail = after_colon
        .get(path_len..)
        .ok_or_else(|| ContextError::invalid_trust_store("обрезанный хвост записи"))?;
    Ok((path, tail))
}

/// Строго разбирает десятичную длину пути (только ASCII-цифры, без `+`/`-`/пробелов).
fn parse_path_len(len_str: &str) -> ContextResult<usize> {
    if len_str.is_empty() || !len_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ContextError::invalid_trust_store(
            "некорректная длина пути в trust store",
        ));
    }
    len_str
        .parse()
        .map_err(|_| ContextError::invalid_trust_store("некорректная длина пути в trust store"))
}

/// Требует перевод строки после записи, если после неё остаются данные.
fn strip_entry_newline(tail: &str) -> ContextResult<&str> {
    if tail.is_empty() {
        return Ok("");
    }
    tail.strip_prefix('\n')
        .ok_or_else(|| ContextError::invalid_trust_store("отсутствует перевод строки после записи"))
}

/// Атомарно сохраняет `entries` на диск с правами `0600` на Unix.
pub(crate) fn save_entries_atomic(
    store_path: &Path,
    entries: &BTreeMap<PathBuf, String>,
) -> ContextResult<()> {
    let payload = serialize_entries(entries)?;
    ensure_parent_dir(store_path)?;
    let tmp_path = build_temp_path(store_path);
    let mut guard = TempFileGuard::new(tmp_path.clone());
    write_restricted_file(&tmp_path, payload.as_bytes())?;
    fs::rename(&tmp_path, store_path)
        .map_err(|err| ContextError::io(&err, Some(store_path.to_path_buf())))?;
    guard.disarm();
    Ok(())
}

/// Создаёт родительскую директорию хранилища, если она ещё не существует.
fn ensure_parent_dir(path: &Path) -> ContextResult<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|err| ContextError::io(&err, Some(parent.into())))?;
    }
    Ok(())
}

/// Формирует путь временного файла в той же директории для атомарного `rename`.
fn build_temp_path(target: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("trust");
    target.with_file_name(format!(".{name}.tmp.{pid}.{nanos}.{seq}"))
}

/// Создаёт файл с ограниченными правами `0600` (на Unix), пишет данные и вызывает `sync_all`.
fn write_restricted_file(path: &Path, bytes: &[u8]) -> ContextResult<()> {
    let mut file = create_restricted_handle(path)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|err| ContextError::io(&err, Some(path.to_path_buf())))?;
    apply_owner_only_mode(path)
}

/// Открывает новый файл на запись, сразу задавая mode `0600` на Unix.
#[cfg(unix)]
fn create_restricted_handle(path: &Path) -> ContextResult<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|err| ContextError::io(&err, Some(path.to_path_buf())))
}

/// Открывает новый файл на запись для не-Unix платформ.
#[cfg(not(unix))]
fn create_restricted_handle(path: &Path) -> ContextResult<File> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|err| ContextError::io(&err, Some(path.to_path_buf())))
}

/// Гарантирует права `0600` на Unix даже при нестандартной маске `umask`.
#[cfg(unix)]
fn apply_owner_only_mode(path: &Path) -> ContextResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(path, perms).map_err(|err| ContextError::io(&err, Some(path.to_path_buf())))
}

/// Заглушка выставления прав для не-Unix платформ.
#[cfg(not(unix))]
fn apply_owner_only_mode(_path: &Path) -> ContextResult<()> {
    Ok(())
}
