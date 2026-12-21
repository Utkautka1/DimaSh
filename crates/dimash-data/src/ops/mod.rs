//! Встроенные операторы преобразования структурированных потоков данных.
//!
//! Объединяет фильтрацию ([`op_where`]), проекцию колонок ([`op_select`]),
//! детерминированную сортировку ([`op_sort`]) и ограничение длины ([`op_take`])
//! с сохранением схемы `Table` и порядка полей `Record`.

pub mod filter;
pub mod select;
pub mod sort;
pub mod take;

pub use filter::op_where;
pub use select::op_select;
pub use sort::op_sort;
pub use take::op_take;
