//! Единый слой слабосвязанной интеграции `dimash` и `dimaster`.
//!
//! Обнаруживает установленный бинарник `dimaster` и его возможности ровно один
//! раз за интерактивную сессию, не замедляя холодный старт (`-c`, скрипты и
//! `--no-config`). Все вызовы автоматически откатываются на встроенные
//! реализации `dimash` или системные утилиты при отсутствии `dimaster`.

mod caps;
mod jump;
mod theme;
mod trash;
mod view;
mod wrappers;

pub use caps::{
    DIMASTER_CAPS_ENV, DIMASTER_SHELL_ENV, DIMASTER_SHELL_VALUE, EcosystemCaps, EcosystemConfig,
    EcosystemModule, TrashPolicy,
};
pub use jump::resolve_z_with_ecosystem;
pub use theme::{EcosystemTheme, ThemeCache, load_theme_file, parse_theme_json, theme_json_path};
pub use trash::{is_dangerous_rm, trash_hint_for_command};
pub use view::maybe_view_data;
pub use wrappers::resolve_ecosystem_command;
