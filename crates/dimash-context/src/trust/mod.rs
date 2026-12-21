//! Fail-safe хранилище доверенных локальных конфигураций (`TrustStore`).
//!
//! Любой проектный файл конфигурации (`.dimash.lua` и аналоги) по умолчанию
//! считается недоверенным. Чтобы разрешить его загрузку, пользователь должен
//! явно вызвать [`TrustStore::allow`], который сохраняет канонический путь
//! и нативный SHA-256 хэш содержимого (FIPS 180-4). Изменение даже одного
//! байта файла автоматически инвалидирует доверие до повторного подтверждения.

mod persist;
pub mod sha256;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::error::{ContextError, ContextResult};

pub use sha256::{SHA256_DIGEST_LEN, encode_hex, is_valid_sha256_hex, sha256_bytes, sha256_hex};

/// Максимальный допустимый размер локального файла конфигурации при хэшировании (16 МиБ).
const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;

/// Запись в списке доверенных конфигураций.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustEntry {
    /// Канонический путь к файлу конфигурации.
    pub path: PathBuf,
    /// SHA-256 хэш содержимого (64 hex-символа в нижнем регистре).
    pub sha256: String,
}

/// Результат проверки доверия для локального файла конфигурации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustDecision {
    /// Файл найден в allowlist и его текущий SHA-256 полностью совпадает.
    Trusted {
        /// Канонический путь к проверенному файлу.
        canonical_path: PathBuf,
        /// Подтверждённый SHA-256 хэш.
        sha256: String,
    },
    /// Файл отсутствует в списке доверенных.
    Untrusted {
        /// Канонический путь к файлу.
        canonical_path: PathBuf,
        /// Текущий SHA-256 хэш содержимого для показа пользователю.
        actual_sha256: String,
    },
    /// Файл был доверен ранее, но его содержимое изменилось (хэш не совпал).
    HashMismatch {
        /// Канонический путь к файлу.
        canonical_path: PathBuf,
        /// Сохранённый ранее SHA-256 хэш.
        expected_sha256: String,
        /// Фактический SHA-256 хэш текущего файла.
        actual_sha256: String,
    },
}

impl TrustDecision {
    /// Возвращает `true`, только если конфигурация полностью доверена.
    pub const fn is_trusted(&self) -> bool {
        matches!(self, Self::Trusted { .. })
    }
}

/// Хранилище доверенных локальных конфигураций с атомарной записью и проверкой SHA-256.
#[derive(Debug, Clone)]
pub struct TrustStore {
    store_path: PathBuf,
    entries: BTreeMap<PathBuf, String>,
}

impl TrustStore {
    /// Создаёт пустое хранилище, привязанное к файлу `store_path`, без чтения с диска.
    pub fn new(store_path: impl Into<PathBuf>) -> Self {
        Self {
            store_path: store_path.into(),
            entries: BTreeMap::new(),
        }
    }

    /// Загружает allowlist с диска; отсутствующий файл трактуется как пустой список.
    pub fn load(store_path: impl Into<PathBuf>) -> ContextResult<Self> {
        let path = store_path.into();
        let entries = persist::load_entries(&path)?;
        Ok(Self {
            store_path: path,
            entries,
        })
    }

    /// Возвращает путь к файлу allowlist на диске.
    pub fn store_path(&self) -> &Path {
        &self.store_path
    }

    /// Сохраняет текущее состояние allowlist атомарно с правами `0600` (на Unix).
    pub fn save(&self) -> ContextResult<()> {
        persist::save_entries_atomic(&self.store_path, &self.entries)
    }

    /// Добавляет (или обновляет) доверие к файлу по его каноническому пути и SHA-256.
    pub fn allow(&mut self, config_path: &Path) -> ContextResult<TrustEntry> {
        let (canonical, hash) = hash_config_file(config_path)?;
        self.entries.insert(canonical.clone(), hash.clone());
        Ok(TrustEntry {
            path: canonical,
            sha256: hash,
        })
    }

    /// Отзывает доверие для файла; возвращает `true`, если запись существовала.
    pub fn revoke(&mut self, config_path: &Path) -> bool {
        let key = fs::canonicalize(config_path).unwrap_or_else(|_| config_path.to_path_buf());
        self.entries.remove(&key).is_some()
    }

    /// Возвращает отсортированный список всех доверенных записей.
    pub fn list(&self) -> Vec<TrustEntry> {
        self.entries
            .iter()
            .map(|(path, hash)| TrustEntry {
                path: path.clone(),
                sha256: hash.clone(),
            })
            .collect()
    }

    /// Проверяет файл конфигурации против allowlist (fail-safe).
    pub fn check(&self, config_path: &Path) -> ContextResult<TrustDecision> {
        let (canonical, actual) = hash_config_file(config_path)?;
        let Some(expected) = self.entries.get(&canonical) else {
            return Ok(TrustDecision::Untrusted {
                canonical_path: canonical,
                actual_sha256: actual,
            });
        };
        if expected == &actual {
            Ok(TrustDecision::Trusted {
                canonical_path: canonical,
                sha256: actual,
            })
        } else {
            Ok(TrustDecision::HashMismatch {
                canonical_path: canonical,
                expected_sha256: expected.clone(),
                actual_sha256: actual,
            })
        }
    }

    /// Проверяет файл и возвращает ошибку `E0503`, если он не доверен или изменён.
    pub fn require_trusted(&self, config_path: &Path) -> ContextResult<TrustEntry> {
        match self.check(config_path)? {
            TrustDecision::Trusted {
                canonical_path,
                sha256,
            } => Ok(TrustEntry {
                path: canonical_path,
                sha256,
            }),
            TrustDecision::Untrusted { canonical_path, .. } => Err(ContextError::untrusted_config(
                canonical_path,
                "конфигурация не входит в список доверенных (выполните allow)",
            )),
            TrustDecision::HashMismatch { canonical_path, .. } => {
                Err(ContextError::untrusted_config(
                    canonical_path,
                    "SHA-256 конфигурации изменился после подтверждения доверия",
                ))
            }
        }
    }
}

/// Канонизирует путь к файлу конфигурации и вычисляет его SHA-256 хэш.
fn hash_config_file(config_path: &Path) -> ContextResult<(PathBuf, String)> {
    let canonical = fs::canonicalize(config_path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ContextError::config_not_found(config_path)
        } else {
            ContextError::io(&err, Some(config_path.to_path_buf()))
        }
    })?;
    let bytes = read_bounded_config(&canonical)?;
    Ok((canonical, sha256_hex(&bytes)))
}

/// Открывает конфигурацию и читает её содержимое с проверкой типа и лимита [`MAX_CONFIG_BYTES`].
fn read_bounded_config(canonical: &Path) -> ContextResult<Vec<u8>> {
    let file = File::open(canonical).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ContextError::config_not_found(canonical)
        } else {
            ContextError::io(&err, Some(canonical.to_path_buf()))
        }
    })?;
    let meta = file
        .metadata()
        .map_err(|err| ContextError::io(&err, Some(canonical.to_path_buf())))?;
    ensure_regular_bounded_file(&meta, canonical)?;
    read_capped_bytes(file, canonical)
}

/// Проверяет, что метаданные описывают обычный файл не крупнее [`MAX_CONFIG_BYTES`].
fn ensure_regular_bounded_file(meta: &fs::Metadata, path: &Path) -> ContextResult<()> {
    if !meta.is_file() {
        let err = io::Error::new(
            io::ErrorKind::InvalidInput,
            "путь не является обычным файлом",
        );
        return Err(ContextError::io(&err, Some(path.to_path_buf())));
    }
    if meta.len() > MAX_CONFIG_BYTES {
        let err = io::Error::new(
            io::ErrorKind::InvalidData,
            "размер конфигурации превышает лимит 16 МиБ",
        );
        return Err(ContextError::io(&err, Some(path.to_path_buf())));
    }
    Ok(())
}

/// Читает не более [`MAX_CONFIG_BYTES`] байт из файла с защитой от роста файла между `metadata` и `read`.
fn read_capped_bytes(file: File, path: &Path) -> ContextResult<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| ContextError::io(&err, Some(path.to_path_buf())))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        let err = io::Error::new(
            io::ErrorKind::InvalidData,
            "размер конфигурации превышает лимит 16 МиБ",
        );
        return Err(ContextError::io(&err, Some(path.to_path_buf())));
    }
    Ok(bytes)
}
