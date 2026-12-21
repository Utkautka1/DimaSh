//! Карты клавиш редактора строки: полный `emacs`-режим и переключаемый `vi`.
//!
//! Любое событие [`KeyEvent`] сначала передаётся в [`KeymapHook`], что позволяет
//! Lua-скриптам переопределять или добавлять собственные биндинги без правки
//! ядра редактора.

use crate::hooks::KeymapHook;
use crate::terminal::key::{Key, KeyEvent};

/// Активный режим раскладки редактора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeymapMode {
    /// Классические комбинации Emacs (`Ctrl-A/E/W/U/K/L/C/D/R`, `Alt-B/F`).
    #[default]
    Emacs,
    /// Модальный режим Vi с переключением `Insert` ↔ `Normal`.
    Vi,
}

/// Подрежим в раскладке [`KeymapMode::Vi`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViMode {
    /// Режим ввода текста.
    #[default]
    Insert,
    /// Командный (навигационный) режим.
    Normal,
}

/// Семантическое действие редактора строки, возвращаемое раскладкой.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorAction {
    /// Вставить печатный символ.
    InsertChar(char),
    /// Вставить безопасный блок из bracketed paste (никогда не выполняет команду).
    InsertPaste(String),
    /// Удалить символ слева (`Backspace`).
    Backspace,
    /// Удалить символ справа (`Delete`).
    DeleteChar,
    /// Удалить слово слева (`Ctrl-W`).
    DeleteWordLeft,
    /// Удалить до начала строки (`Ctrl-U`).
    KillToStart,
    /// Удалить до конца строки (`Ctrl-K`).
    KillToEnd,
    /// Курсор влево.
    MoveLeft,
    /// Курсор вправо.
    MoveRight,
    /// Курсор на слово влево (`Alt-B` / `b`).
    MoveWordLeft,
    /// Курсор на слово вправо (`Alt-F` / `w`).
    MoveWordRight,
    /// В начало строки (`Ctrl-A` / `Home` / `0`).
    MoveHome,
    /// В конец строки (`Ctrl-E` / `End` / `$`).
    MoveEnd,
    /// Предыдущая запись истории / строка вверх.
    HistoryPrev,
    /// Следующая запись истории / строка вниз.
    HistoryNext,
    /// Запустить/обновить интерактивный поиск (`Ctrl-R`).
    SearchReverse,
    /// Запросить автодополнение (`Tab`).
    Complete,
    /// Очистить экран и перерисовать (`Ctrl-L`).
    ClearScreen,
    /// Подтвердить ввод или вставить перевод строки, если ввод неполный.
    Submit,
    /// Прервать редактирование текущей строки (`Ctrl-C`).
    Interrupt,
    /// Завершить ввод по EOF (`Ctrl-D` на пустой строке).
    Eof,
    /// Переключиться в `ViMode::Normal`.
    EnterViNormal,
    /// Переключиться в `ViMode::Insert`.
    EnterViInsert,
    /// Ничего не делать.
    Noop,
}

/// Состояние активной карты клавиш.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    mode: KeymapMode,
    vi_mode: ViMode,
}

impl Keymap {
    /// Создаёт карту клавиш с выбранным режимом.
    pub const fn new(mode: KeymapMode) -> Self {
        Self {
            mode,
            vi_mode: ViMode::Insert,
        }
    }

    /// Возвращает текущий режим (`Emacs` или `Vi`).
    pub const fn mode(&self) -> KeymapMode {
        self.mode
    }

    /// Переключает режим раскладки, сбрасывая `ViMode` в `Insert`.
    pub fn set_mode(&mut self, mode: KeymapMode) {
        self.mode = mode;
        self.vi_mode = ViMode::Insert;
    }

    /// Возвращает текущий подрежим Vi.
    pub const fn vi_mode(&self) -> ViMode {
        self.vi_mode
    }

    /// Преобразует событие клавиши в [`EditorAction`], сначала опрашивая `hook`.
    pub fn resolve(&mut self, event: &KeyEvent, hook: &dyn KeymapHook) -> EditorAction {
        if let Some(action) = hook.map_key(event, self.mode, self.vi_mode) {
            return action;
        }
        match self.mode {
            KeymapMode::Emacs => map_emacs(&event.key),
            KeymapMode::Vi => self.map_vi(&event.key),
        }
    }

    fn map_vi(&mut self, key: &Key) -> EditorAction {
        match self.vi_mode {
            ViMode::Insert => self.map_vi_insert(key),
            ViMode::Normal => self.map_vi_normal(key),
        }
    }

    fn map_vi_insert(&mut self, key: &Key) -> EditorAction {
        if *key == Key::Esc {
            self.vi_mode = ViMode::Normal;
            return EditorAction::EnterViNormal;
        }
        map_emacs(key)
    }

    fn map_vi_normal(&mut self, key: &Key) -> EditorAction {
        match key {
            Key::Char('h') | Key::Left => EditorAction::MoveLeft,
            Key::Char('l') | Key::Right => EditorAction::MoveRight,
            Key::Char('k') | Key::Up => EditorAction::HistoryPrev,
            Key::Char('j') | Key::Down => EditorAction::HistoryNext,
            Key::Char('0') | Key::Home => EditorAction::MoveHome,
            Key::Char('$') | Key::End => EditorAction::MoveEnd,
            Key::Char('x') | Key::Delete => EditorAction::DeleteChar,
            Key::Char('w') => EditorAction::MoveWordRight,
            Key::Char('b') => EditorAction::MoveWordLeft,
            Key::Char('i') => self.enter_insert(false, false),
            Key::Char('a') => self.enter_insert(true, false),
            Key::Char('A') => self.enter_insert(false, true),
            Key::Char('I') => {
                self.vi_mode = ViMode::Insert;
                EditorAction::MoveHome
            }
            Key::Enter => EditorAction::Submit,
            _ => map_ctrl_common(key),
        }
    }

    fn enter_insert(&mut self, move_right: bool, move_end: bool) -> EditorAction {
        self.vi_mode = ViMode::Insert;
        if move_end {
            EditorAction::MoveEnd
        } else if move_right {
            EditorAction::MoveRight
        } else {
            EditorAction::EnterViInsert
        }
    }
}

fn map_emacs(key: &Key) -> EditorAction {
    match key {
        Key::Char(ch) => EditorAction::InsertChar(*ch),
        Key::Paste(text) => EditorAction::InsertPaste(text.clone()),
        Key::Enter => EditorAction::Submit,
        Key::Tab => EditorAction::Complete,
        Key::Backspace => EditorAction::Backspace,
        Key::Delete => EditorAction::DeleteChar,
        Key::Left => EditorAction::MoveLeft,
        Key::Right => EditorAction::MoveRight,
        Key::Up => EditorAction::HistoryPrev,
        Key::Down => EditorAction::HistoryNext,
        Key::Home => EditorAction::MoveHome,
        Key::End => EditorAction::MoveEnd,
        Key::Alt('b') => EditorAction::MoveWordLeft,
        Key::Alt('f') => EditorAction::MoveWordRight,
        _ => map_ctrl_common(key),
    }
}

fn map_ctrl_common(key: &Key) -> EditorAction {
    match key {
        Key::Ctrl('a') => EditorAction::MoveHome,
        Key::Ctrl('e') => EditorAction::MoveEnd,
        Key::Ctrl('w') => EditorAction::DeleteWordLeft,
        Key::Ctrl('u') => EditorAction::KillToStart,
        Key::Ctrl('k') => EditorAction::KillToEnd,
        Key::Ctrl('l') => EditorAction::ClearScreen,
        Key::Ctrl('c') => EditorAction::Interrupt,
        Key::Ctrl('d') => EditorAction::Eof,
        Key::Ctrl('r') => EditorAction::SearchReverse,
        _ => EditorAction::Noop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::NoopLineHooks;

    #[test]
    fn maps_emacs_bindings_and_switches_vi_modes() {
        let hook = NoopLineHooks;
        let mut km = Keymap::new(KeymapMode::Emacs);
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Ctrl('a')), &hook),
            EditorAction::MoveHome
        );
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Ctrl('r')), &hook),
            EditorAction::SearchReverse
        );
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Alt('b')), &hook),
            EditorAction::MoveWordLeft
        );

        km.set_mode(KeymapMode::Vi);
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Esc), &hook),
            EditorAction::EnterViNormal
        );
        assert_eq!(km.vi_mode(), ViMode::Normal);
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Char('w')), &hook),
            EditorAction::MoveWordRight
        );
        assert_eq!(
            km.resolve(&KeyEvent::new(Key::Char('i')), &hook),
            EditorAction::EnterViInsert
        );
        assert_eq!(km.vi_mode(), ViMode::Insert);
    }
}
