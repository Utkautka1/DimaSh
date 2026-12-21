//! Чисто-растовый матчер и раскрыватель glob-шаблонов без внешних зависимостей.
//!
//! Вызывается только для явных некавыченных фрагментов [`dimash_syntax::WordPart::GlobPattern`],
//! чтобы текст в кавычках никогда неожиданно не превращался в список файлов.
//! Поддерживает шаблоны `*`, `?` и символьные классы `[...]`, включая диапазоны
//! (`a-z`) и отрицание (`!`/`^`). Скрытые файлы (начинающиеся с `.`) пропускаются,
//! если сам шаблон имени не начинается с `.`.

use std::fs;
use std::path::Path;

/// Проверяет соответствие строки `text` glob-шаблону `pattern`.
///
/// Реализован посимвольный матчер с откатом по последнему `*` (итеративно),
/// что исключает экспоненциальный backtracking и гарантирует отсутствие рекурсии.
pub fn matches_glob(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pat: Option<usize> = None;
    let mut star_txt: usize = 0;

    while ti < txt.len() {
        if let Some(next_pi) = match_single_token(&pat, pi, txt[ti]) {
            pi = next_pi;
            ti += 1;
        } else if pat.get(pi) == Some(&'*') {
            star_pat = Some(pi);
            star_txt = ti;
            pi += 1;
        } else if let Some(sp) = star_pat {
            star_txt += 1;
            ti = star_txt;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    consume_trailing_stars(&pat, pi) == pat.len()
}

/// Раскрывает glob-шаблон в отсортированный список совпадающих путей файловой системы.
///
/// Возвращает пустой вектор при отсутствии совпадений или ошибке чтения каталога;
/// подстановку исходного шаблона как литерала выполняет вызывающий код.
pub fn expand_glob(pattern: &str) -> Vec<String> {
    let (dir_prefix, file_pat) = split_glob_dir(pattern);
    let search_dir = if dir_prefix.is_empty() {
        "."
    } else {
        dir_prefix
    };
    let entries = match fs::read_dir(Path::new(search_dir)) {
        Ok(iter) => iter,
        Err(_) => return Vec::new(),
    };
    let allow_hidden = file_pat.starts_with('.');
    let mut matches = collect_matching_entries(entries, dir_prefix, file_pat, allow_hidden);
    matches.sort();
    matches
}

/// Пытается сопоставить один токен шаблона (`?`, `[...]` или литерал) с символом `ch`.
///
/// Возвращает новый индекс в `pat` при успехе или `None` при несовпадении.
fn match_single_token(pat: &[char], pi: usize, ch: char) -> Option<usize> {
    let token = *pat.get(pi)?;
    match token {
        '?' => Some(pi + 1),
        '[' => match_char_class(pat, pi, ch),
        '*' => None,
        lit if lit == ch => Some(pi + 1),
        _ => None,
    }
}

/// Разбирает символьный класс `[...]` с поддержкой отрицания и диапазонов.
///
/// Возвращает позицию сразу после закрывающей `]` при совпадении символа `ch`.
fn match_char_class(pat: &[char], start: usize, ch: char) -> Option<usize> {
    let mut idx = start + 1;
    let negated = matches!(pat.get(idx), Some('!' | '^'));
    if negated {
        idx += 1;
    }
    let (matched, end_idx) = scan_class_body(pat, idx, ch)?;
    if matched != negated {
        Some(end_idx)
    } else {
        None
    }
}

/// Сканирует тело символьного класса до закрывающей `]`.
///
/// Если закрывающая скобка не найдена, возвращает `None`, чтобы шаблон
/// не приводил к панике или некорректному сопоставлению.
fn scan_class_body(pat: &[char], mut idx: usize, ch: char) -> Option<(bool, usize)> {
    let mut matched = false;
    while idx < pat.len() {
        let first = pat[idx];
        if first == ']' {
            return Some((matched, idx + 1));
        }
        if pat.get(idx + 1) == Some(&'-') && pat.get(idx + 2).is_some_and(|&c| c != ']') {
            let last = pat[idx + 2];
            if first <= ch && ch <= last {
                matched = true;
            }
            idx += 3;
        } else {
            if first == ch {
                matched = true;
            }
            idx += 1;
        }
    }
    None
}

/// Пропускает подряд идущие символы `*` в конце шаблона.
fn consume_trailing_stars(pat: &[char], mut pi: usize) -> usize {
    while pat.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi
}

/// Разделяет шаблон на префикс каталога (с завершающим `/`) и шаблон имени файла.
fn split_glob_dir(pattern: &str) -> (&str, &str) {
    match pattern.rfind('/') {
        Some(pos) => (&pattern[..=pos], &pattern[pos + 1..]),
        None => ("", pattern),
    }
}

/// Собирает подходящие записи каталога с учётом правила скрытых файлов.
fn collect_matching_entries(
    entries: fs::ReadDir,
    dir_prefix: &str,
    file_pat: &str,
    allow_hidden: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !allow_hidden && name.starts_with('.') {
            continue;
        }
        if matches_glob(file_pat, &name) {
            out.push(format!("{dir_prefix}{name}"));
        }
    }
    out
}
