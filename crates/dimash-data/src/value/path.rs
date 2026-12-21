//! Безопасный доступ к вложенным полям `DataValue` по пути `a.b.c`.
//!
//! Поддерживает навигацию по ключам `Record` и по неотрицательным индексам
//! `List`. Любой несовпадающий сегмент возвращает `None` без паник.

use super::DataValue;

/// Извлекает ссылку на вложенное значение по точечному пути `a.b.c`.
///
/// Пустой путь или путь с пустым сегментом возвращает `None`.
pub fn get_nested_path<'a>(root: &'a DataValue, path: &str) -> Option<&'a DataValue> {
    if path.is_empty() {
        return None;
    }
    let mut current = root;
    for segment in path.split('.') {
        if segment.is_empty() {
            return None;
        }
        current = step_segment(current, segment)?;
    }
    Some(current)
}

fn step_segment<'a>(value: &'a DataValue, segment: &str) -> Option<&'a DataValue> {
    match value {
        DataValue::Record(_) => value.record_get(segment),
        DataValue::List(items) => {
            let idx = segment.parse::<usize>().ok()?;
            items.get(idx)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_nested_record_and_list_paths() {
        let root = DataValue::Record(vec![(
            "user".into(),
            DataValue::Record(vec![(
                "tags".into(),
                DataValue::List(vec![
                    DataValue::String("admin".into()),
                    DataValue::String("dev".into()),
                ]),
            )]),
        )]);
        assert_eq!(
            get_nested_path(&root, "user.tags.1"),
            Some(&DataValue::String("dev".into()))
        );
        assert_eq!(get_nested_path(&root, "user.tags.99"), None);
        assert_eq!(get_nested_path(&root, "user.missing.key"), None);
        assert_eq!(get_nested_path(&root, ""), None);
        assert_eq!(get_nested_path(&root, "user..tags"), None);
    }
}
