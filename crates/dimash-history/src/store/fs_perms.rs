//! Утилиты безопасной работы с файлами хранилища: права `0600` и атомарная запись.
//!
//! На Unix-системах файлы истории и снимков сбоев содержат команды и окружение
//! пользователя, поэтому создаются и перезаписываются строго с режимом `0600`.
//! Атомарная перезапись через временный файл рядом с целевым исключает потерю
//! данных при аварийном завершении процесса во время ротации.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{HistoryError, HistoryResult};

// Монотонный счётчик в рамках процесса предотвращает коллизии имён временных
// файлов при параллельных вызовах в одну и ту же наносекунду.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

// Максимальное число попыток создания уникального временного файла при AlreadyExists.
const MAX_TEMP_ATTEMPTS: usize = 8;

/// RAII-страж удаления временного файла на любом пути выхода с ошибкой.
struct TempCleanupGuard {
    path: PathBuf,
    active: bool,
}

impl TempCleanupGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempCleanupGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Создаёт родительский каталог файла, если он ещё не существует.
pub(crate) fn ensure_parent_dir(path: &Path) -> HistoryResult<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    fs::create_dir_all(parent).map_err(|err| HistoryError::io("создание каталога", &err))
}

/// Открывает файл в режиме дозаписи и выставляет права `0600` на Unix.
pub(crate) fn open_append_private(path: &Path) -> HistoryResult<File> {
    ensure_parent_dir(path)?;
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    apply_open_mode(&mut opts);
    let file = opts
        .open(path)
        .map_err(|err| HistoryError::io("открытие файла дозаписи", &err))?;
    set_file_private_permissions(&file)?;
    Ok(file)
}

/// Атомарно перезаписывает файл содержимым `bytes`, сохраняя права `0600`.
pub(crate) fn write_atomic_private(path: &Path, bytes: &[u8]) -> HistoryResult<()> {
    ensure_parent_dir(path)?;
    let (mut file, tmp_path) = create_unique_temp_file(path)?;
    let mut guard = TempCleanupGuard::new(tmp_path.clone());
    write_and_sync_temp(&mut file, bytes)?;
    drop(file);
    fs::rename(&tmp_path, path)
        .map_err(|err| HistoryError::io("атомарное переименование временного файла", &err))?;
    guard.disarm();
    set_private_permissions(path)
}

fn create_unique_temp_file(path: &Path) -> HistoryResult<(File, PathBuf)> {
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let tmp_path = temp_sibling_path(path);
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        apply_open_mode(&mut opts);
        match opts.open(&tmp_path) {
            Ok(file) => return Ok((file, tmp_path)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(HistoryError::io("создание временного файла", &err)),
        }
    }
    Err(HistoryError::storage(
        "не удалось создать уникальный временный файл",
    ))
}

fn write_and_sync_temp(file: &mut File, bytes: &[u8]) -> HistoryResult<()> {
    file.write_all(bytes)
        .map_err(|err| HistoryError::io("запись временного файла", &err))?;
    set_file_private_permissions(file)?;
    file.sync_all()
        .map_err(|err| HistoryError::io("синхронизация временного файла", &err))
}

fn temp_sibling_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string());
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{pid}.{nanos}.{seq}.tmp"))
}

#[cfg(unix)]
fn apply_open_mode(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    opts.mode(0o600);
}

#[cfg(not(unix))]
fn apply_open_mode(_opts: &mut OpenOptions) {}

/// Выставляет права доступа `0600` (`rw-------`) на открытом дескрипторе файла.
#[cfg(unix)]
fn set_file_private_permissions(file: &File) -> HistoryResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(0o600);
    file.set_permissions(perms)
        .map_err(|err| HistoryError::io("установка прав 0600 на дескриптор", &err))
}

#[cfg(not(unix))]
fn set_file_private_permissions(_file: &File) -> HistoryResult<()> {
    Ok(())
}

/// Выставляет права доступа `0600` (`rw-------`) на Unix-системах.
#[cfg(unix)]
pub(crate) fn set_private_permissions(path: &Path) -> HistoryResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(path, perms).map_err(|err| HistoryError::io("установка прав 0600", &err))
}

/// На платформах без Unix-прав доступа возвращает успех без изменений.
#[cfg(not(unix))]
pub(crate) fn set_private_permissions(_path: &Path) -> HistoryResult<()> {
    Ok(())
}
