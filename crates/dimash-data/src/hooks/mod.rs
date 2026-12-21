//! Точки расширения (trait-хуки) подсистемы `dimash-data` для Lua-кастомизации.
//!
//! Определяют контракты без зависимости от `dimash-lua`, чтобы сохранить
//! ациклический DAG крейтов. По умолчанию используется [`NoopDataHooks`] с
//! нулевыми накладными расходами.

use std::cmp::Ordering;

use crate::error::DataResult;
use crate::value::DataValue;

/// Формат прозрачного моста при передаче `DataValue` во внешнюю команду.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BridgeFormat {
    /// Построчный JSON (одна запись/элемент на строку).
    #[default]
    Jsonl,
    /// Человекочитаемая таблица с выравниванием колонок.
    Table,
}

/// Trait пользовательского оператора структурированного пайплайна.
///
/// Реализуется внешними расширениями (например, обёрткой над Lua-функцией),
/// подключаемыми через [`DataHooks::on_custom_operator`].
pub trait DataOperator {
    /// Имя оператора в конвейере (например, `"group-by"` или `"custom"`).
    fn name(&self) -> &str;

    /// Применяет оператор к входному значению с переданными аргументами.
    fn apply(&mut self, input: &DataValue, args: &[String]) -> DataResult<DataValue>;
}

/// Trait рендеринга таблиц (`to-table`) с возможностью переопределения темы из Lua.
pub trait TableFormatter {
    /// Форматирует [`DataValue`] (обычно `Table` или `List` записей) в текст.
    fn format_table(&self, value: &DataValue) -> DataResult<String>;
}

/// Набор хуков кастомизации `dimash-data` (операторы, компараторы, темы таблиц).
///
/// Позволяет подключать пользовательские Lua-обработчики без изменения
/// встроенного кода операторов и кодеков.
pub trait DataHooks {
    /// Пробует выполнить пользовательский оператор по имени.
    ///
    /// Возвращает `None`, если оператор с таким именем не зарегистрирован.
    fn on_custom_operator(
        &mut self,
        name: &str,
        input: &DataValue,
        args: &[String],
    ) -> Option<DataResult<DataValue>> {
        let _ = (name, input, args);
        None
    }

    /// Переопределяет сравнение значений при сортировке (`sort`).
    ///
    /// Возвращает `None` для fallback на встроенный [`crate::value::compare_values`].
    fn custom_comparator(&mut self, left: &DataValue, right: &DataValue) -> Option<Ordering> {
        let _ = (left, right);
        None
    }

    /// Возвращает пользовательский форматтер таблиц, если он переопределён.
    fn table_formatter(&self) -> Option<&dyn TableFormatter> {
        None
    }

    /// Возвращает формат по умолчанию для моста `Value -> Bytes`.
    fn default_bridge_format(&self) -> BridgeFormat {
        BridgeFormat::Jsonl
    }
}

/// Заглушка хуков по умолчанию для режимов без Lua-конфига.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopDataHooks;

impl DataHooks for NoopDataHooks {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_hooks_use_defaults() {
        let mut hooks = NoopDataHooks;
        let val = DataValue::Int(42);
        assert!(hooks.on_custom_operator("missing", &val, &[]).is_none());
        assert!(hooks.custom_comparator(&val, &val).is_none());
        assert!(hooks.table_formatter().is_none());
        assert_eq!(hooks.default_bridge_format(), BridgeFormat::Jsonl);
    }
}
