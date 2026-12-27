//! Чтение текущей git-ветки напрямую из `.git/HEAD` без запуска процесса `git`.

use std::path::Path;

/// Ищет `.git/HEAD`, поднимаясь вверх от `start`, и возвращает ветку или короткий хэш.
pub(super) fn read_git_branch(start: &Path) -> Option<String> {
    let mut dir = start;
    loop {
        let head_path = dir.join(".git/HEAD");
        if let Ok(content) = std::fs::read_to_string(&head_path) {
            return parse_git_head(content.trim());
        }
        dir = dir.parent()?;
    }
}

/// Разбирает содержимое `.git/HEAD` в имя ветки или 7-символьный commit SHA.
pub(super) fn parse_git_head(head: &str) -> Option<String> {
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    if head.len() >= 7 && head.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Some(head[..7].to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_head_branch_and_detached_commit() {
        assert_eq!(
            parse_git_head("ref: refs/heads/main"),
            Some("main".to_owned())
        );
        assert_eq!(
            parse_git_head("8b26823abcdef0123456789"),
            Some("8b26823".to_owned())
        );
        assert_eq!(parse_git_head("invalid"), None);
    }
}
