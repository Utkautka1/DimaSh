//! Поиск и безопасная загрузка пользовательских и проектных Lua-конфигов.
//!
//! Пользовательский init-файл считается принадлежащим владельцу shell; локальный
//! `.dimash.lua` исполняется только после совпадения пути и SHA-256 в TrustStore.

use std::path::{Path, PathBuf};

use dimash_context::trust::TrustStore;

use crate::engine::vm::LuaVm;
use crate::error::{LuaError, LuaErrorCode};
use dimash_context::trust::sha256_hex;

/// Ошибки загрузки конфига вместе с исходным путём для понятной диагностики.
#[derive(Debug)]
pub struct LoadFailure {
    /// Путь конфига, который не удалось загрузить.
    pub path: PathBuf,
    /// Ошибка парсинга, исполнения или проверки доверия.
    pub error: LuaError,
}

/// Загружает init-файл владельца только при первом запросе конфигурации.
pub struct LuaLoader {
    vm: Option<LuaVm>,
    init_path: PathBuf,
    init_loaded: bool,
}

impl LuaLoader {
    /// Создаёт незагруженный loader; создание VM откладывается до первого `load_init`.
    pub fn new(init_path: impl Into<PathBuf>) -> Self {
        Self {
            vm: None,
            init_path: init_path.into(),
            init_loaded: false,
        }
    }

    /// Находит стандартный `~/.config/dimash/init.lua`, если HOME определён.
    pub fn default_init_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/dimash/init.lua"))
    }

    /// Загружает init.lua один раз; отсутствующий файл — штатное состояние.
    pub fn load_init(&mut self) -> Result<(), LoadFailure> {
        if self.init_loaded {
            return Ok(());
        }
        let path = self.init_path.clone();
        if !path.exists() {
            self.init_loaded = true;
            return Ok(());
        }
        match self.eval_file(&path) {
            Ok(()) => {
                self.init_loaded = true;
                Ok(())
            }
            Err(failure) => Err(failure),
        }
    }

    /// Исполняет проектный конфиг только после проверки его пути и SHA-256.
    pub fn load_project(&mut self, path: &Path, trust: &TrustStore) -> Result<(), LoadFailure> {
        let bytes = std::fs::read(path).map_err(|error| self.failure(path, error.to_string()))?;
        let decision = trust
            .check(path)
            .map_err(|error| self.failure(path, error.to_string()))?;
        let trusted_hash = match decision {
            dimash_context::trust::TrustDecision::Trusted { sha256, .. } => sha256,
            _ => return Err(self.failure(path, "проектный конфиг не доверен или изменён".into())),
        };
        if sha256_hex(&bytes) != trusted_hash {
            return Err(self.failure(
                path,
                "SHA-256 прочитанных байтов не совпадает с доверием".into(),
            ));
        }
        self.eval_bytes(path, bytes).map(|_| ())
    }

    /// Возвращает общую VM для вызова зарегистрированных Lua-хуков.
    pub fn vm(&mut self) -> &mut LuaVm {
        self.vm.get_or_insert_with(LuaVm::new)
    }

    fn eval_file(&mut self, path: &Path) -> Result<(), LoadFailure> {
        let bytes = std::fs::read(path).map_err(|error| self.failure(path, error.to_string()))?;
        self.eval_bytes(path, bytes)
    }

    fn eval_bytes(&mut self, path: &Path, bytes: Vec<u8>) -> Result<(), LoadFailure> {
        let source =
            String::from_utf8(bytes).map_err(|error| self.failure(path, error.to_string()))?;
        self.vm()
            .eval(&path.display().to_string(), &source)
            .map_err(|error| LoadFailure {
                path: path.to_path_buf(),
                error,
            })?;
        Ok(())
    }

    fn failure(&self, path: &Path, message: String) -> LoadFailure {
        LoadFailure {
            path: path.to_path_buf(),
            error: LuaError::new(
                if message.contains("довер") || message.contains("SHA-256") {
                    LuaErrorCode::TrustError
                } else {
                    LuaErrorCode::RuntimeError
                },
                message,
            ),
        }
    }
}
