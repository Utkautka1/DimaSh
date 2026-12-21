//! Форматирование табличных значений с учётом ширины Unicode и кириллицы.
//!
//! Реализует [`TableStyle`] и [`DefaultTableFormatter`] поверх контракта
//! [`TableFormatter`]. Для корректного выравнивания используется
//! [`display_width`], [`truncate_to_width`] и [`pad_to_width`].

use crate::codec::unicode_width::{display_width, pad_to_width, truncate_to_width};
use crate::error::DataResult;
use crate::hooks::TableFormatter;
use crate::value::{DataValue, TableData};

/// Параметры визуального оформления таблицы для [`DefaultTableFormatter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableStyle {
    /// Максимальная ширина одной колонки в колонках терминала.
    pub max_col_width: usize,
    /// Текст для отображения `null` и отсутствующих ячеек.
    pub null_text: String,
    /// Показывать ли строку заголовка и разделитель под ней.
    pub show_header: bool,
    /// Разделитель между соседними колонками.
    pub col_separator: String,
    /// Символ горизонтальной линии под заголовком.
    pub header_separator: char,
}

impl TableStyle {
    /// Задаёт максимальную ширину колонки.
    pub fn with_max_col_width(mut self, max_col_width: usize) -> Self {
        self.max_col_width = max_col_width;
        self
    }

    /// Задаёт строковое представление пустых/`null`-ячеек.
    pub fn with_null_text(mut self, null_text: impl Into<String>) -> Self {
        self.null_text = null_text.into();
        self
    }

    /// Включает или отключает вывод строки заголовков.
    pub fn with_show_header(mut self, show_header: bool) -> Self {
        self.show_header = show_header;
        self
    }

    /// Задаёт разделитель между колонками.
    pub fn with_col_separator(mut self, col_separator: impl Into<String>) -> Self {
        self.col_separator = col_separator.into();
        self
    }

    /// Задаёт символ разделителя под строкой заголовков.
    pub fn with_header_separator(mut self, header_separator: char) -> Self {
        self.header_separator = header_separator;
        self
    }
}

impl Default for TableStyle {
    fn default() -> Self {
        Self {
            max_col_width: 40,
            null_text: String::from("null"),
            show_header: true,
            col_separator: String::from(" | "),
            header_separator: '-',
        }
    }
}

/// Стандартный форматтер таблиц `dimash-data`.
#[derive(Debug, Clone, Default)]
pub struct DefaultTableFormatter {
    style: TableStyle,
}

impl DefaultTableFormatter {
    /// Создаёт форматтер с указанным стилем.
    pub fn new(style: TableStyle) -> Self {
        Self { style }
    }

    /// Возвращает текущий стиль форматирования.
    pub fn style(&self) -> &TableStyle {
        &self.style
    }

    fn format_table_data(&self, table: &TableData) -> String {
        if table.columns.is_empty() {
            return String::new();
        }
        let header = self.render_cells(&table.columns);
        let rows: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|row| self.render_row(row, table.columns.len()))
            .collect();
        let widths = compute_widths(&header, &rows, self.style.show_header);
        self.assemble_lines(&header, &rows, &widths)
    }

    fn render_row(&self, row: &[DataValue], col_count: usize) -> Vec<String> {
        (0..col_count)
            .map(|idx| match row.get(idx) {
                Some(val) if !val.is_null() => {
                    truncate_to_width(&val.display_scalar(), self.style.max_col_width)
                }
                _ => truncate_to_width(&self.style.null_text, self.style.max_col_width),
            })
            .collect()
    }

    fn render_cells(&self, cells: &[String]) -> Vec<String> {
        cells
            .iter()
            .map(|cell| truncate_to_width(cell, self.style.max_col_width))
            .collect()
    }

    fn assemble_lines(&self, header: &[String], rows: &[Vec<String>], widths: &[usize]) -> String {
        let mut lines = Vec::new();
        if self.style.show_header {
            lines.push(join_padded_row(header, widths, &self.style.col_separator));
            lines.push(build_separator_line(
                widths,
                self.style.header_separator,
                &self.style.col_separator,
            ));
        }
        for row in rows {
            lines.push(join_padded_row(row, widths, &self.style.col_separator));
        }
        lines.join("\n")
    }

    fn format_list(&self, items: &[DataValue]) -> String {
        if items.is_empty() {
            return String::new();
        }
        if items
            .iter()
            .all(|item| matches!(item, DataValue::Record(_)))
        {
            return self.format_table_data(&TableData::from_records(items));
        }
        let rows = items.iter().map(|item| vec![item.clone()]).collect();
        self.format_table_data(&TableData::new(vec![String::from("value")], rows))
    }
}

impl TableFormatter for DefaultTableFormatter {
    fn format_table(&self, value: &DataValue) -> DataResult<String> {
        let rendered = match value {
            DataValue::Table(table) => self.format_table_data(table),
            DataValue::List(items) => self.format_list(items),
            DataValue::Record(_) => {
                self.format_table_data(&TableData::from_records(std::slice::from_ref(value)))
            }
            DataValue::Null => self.style.null_text.clone(),
            other => other.display_scalar(),
        };
        Ok(rendered)
    }
}

fn compute_widths(header: &[String], rows: &[Vec<String>], include_header: bool) -> Vec<usize> {
    let mut widths: Vec<usize> = header
        .iter()
        .map(|cell| {
            if include_header {
                display_width(cell)
            } else {
                0
            }
        })
        .collect();
    for row in rows {
        for (idx, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(idx) {
                *w = (*w).max(display_width(cell));
            }
        }
    }
    widths
}

fn join_padded_row(cells: &[String], widths: &[usize], sep: &str) -> String {
    cells
        .iter()
        .zip(widths.iter())
        .map(|(cell, width)| pad_to_width(cell, *width))
        .collect::<Vec<_>>()
        .join(sep)
}

fn build_separator_line(widths: &[usize], fill: char, sep: &str) -> String {
    widths
        .iter()
        .map(|w| std::iter::repeat_n(fill, *w).collect::<String>())
        .collect::<Vec<_>>()
        .join(sep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_empty_table_and_missing_cells() {
        let fmt = DefaultTableFormatter::default();
        let empty = DataValue::Table(TableData::empty(vec![]));
        assert_eq!(fmt.format_table(&empty).unwrap(), "");

        let sparse = DataValue::Table(TableData::new(
            vec!["a".into(), "b".into()],
            vec![vec![DataValue::Int(1)]],
        ));
        let out = fmt.format_table(&sparse).unwrap();
        assert_eq!(out, "a | b   \n- | ----\n1 | null");
    }

    #[test]
    fn aligns_cyrillic_and_truncates_long_cells() {
        let style = TableStyle::default()
            .with_max_col_width(5)
            .with_null_text("-");
        let fmt = DefaultTableFormatter::new(style);
        let list = DataValue::List(vec![
            DataValue::Record(vec![
                ("имя".into(), DataValue::String("Анна".into())),
                (
                    "описание".into(),
                    DataValue::String("оченьдлинныйтекст".into()),
                ),
            ]),
            DataValue::Record(vec![("имя".into(), DataValue::String("Ян".into()))]),
        ]);
        let lines: Vec<String> = fmt
            .format_table(&list)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(display_width(&lines[0]), display_width(&lines[2]));
        assert!(lines[2].contains("очен…"));
        assert!(lines[3].contains('-'));
    }

    #[test]
    fn falls_back_for_scalars_and_respects_no_header() {
        let fmt = DefaultTableFormatter::new(TableStyle::default().with_show_header(false));
        assert_eq!(fmt.format_table(&DataValue::Int(42)).unwrap(), "42");
        let list = DataValue::List(vec![DataValue::Int(1), DataValue::Int(2)]);
        assert_eq!(fmt.format_table(&list).unwrap(), "1\n2");
    }
}
