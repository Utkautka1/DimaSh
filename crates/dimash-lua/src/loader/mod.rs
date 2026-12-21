//! Поиск и безопасная загрузка пользовательских и проектных Lua-конфигов.
//!
//! Пользовательский init-файл считается принадлежащим владельцу shell; локальный
//! `.dimash.lua` исполняется только после совпадения пути и SHA-256 в TrustStore.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use dimash_context::trust::TrustStore;

use crate::api::HookRegistry;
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
    vm: OnceLock<Arc<Mutex<LuaVm>>>,
    hooks: OnceLock<HookRegistry>,
    init_path: PathBuf,
    init_loaded: bool,
}

impl LuaLoader {
    /// Создаёт незагруженный loader; создание VM откладывается до первого `load_init`.
    pub fn new(init_path: impl Into<PathBuf>) -> Self {
        Self {
            vm: OnceLock::new(),
            hooks: OnceLock::new(),
            init_path: init_path.into(),
            init_loaded: false,
        }
    }

    /// Находит стандартный `~/.config/dimash/init.lua`, если HOME определён.
    pub fn default_init_path() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|config| config.join("dimash/init.lua"))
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
        self.vm().set_require_trust(Some(trust.clone()));
        let result = self.eval_bytes(path, bytes).map(|_| ());
        self.vm().set_require_trust(None);
        result
    }

    /// Указывает, создана ли VM; неинициализированный loader сохраняет быстрый старт.
    pub fn is_initialized(&self) -> bool {
        self.vm.get().is_some()
    }

    /// Возвращает общую VM для вызова зарегистрированных Lua-хуков.
    pub fn vm(&self) -> MutexGuard<'_, LuaVm> {
        let vm = self.vm.get_or_init(|| Arc::new(Mutex::new(LuaVm::new())));
        lock_recover(vm)
    }

    /// Возвращает общие адаптеры callbacks, подключённые к той же VM.
    pub fn hooks(&self) -> &HookRegistry {
        self.hooks.get_or_init(|| {
            let vm = self.vm.get_or_init(|| Arc::new(Mutex::new(LuaVm::new())));
            let hooks = HookRegistry::new(Arc::clone(vm));
            hooks.install_api();
            hooks
        })
    }

    fn eval_file(&mut self, path: &Path) -> Result<(), LoadFailure> {
        let bytes = std::fs::read(path).map_err(|error| self.failure(path, error.to_string()))?;
        self.eval_bytes(path, bytes)
    }

    fn eval_bytes(&mut self, path: &Path, bytes: Vec<u8>) -> Result<(), LoadFailure> {
        let source =
            String::from_utf8(bytes).map_err(|error| self.failure(path, error.to_string()))?;
        let _ = self.hooks();
        let mut vm = self.vm();
        if let Some(parent) = path.parent() {
            vm.set_require_root(parent.to_path_buf());
        }
        vm.eval(&path.display().to_string(), &source)
            .map_err(|error| LoadFailure {
                path: path.to_path_buf(),
                error,
            })?;
        drop(vm);
        self.hooks().sync_config_timeout();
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

/// Recovers poisoned VM locks because callbacks return errors instead of panicking.
fn lock_recover(vm: &Arc<Mutex<LuaVm>>) -> MutexGuard<'_, LuaVm> {
    vm.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
