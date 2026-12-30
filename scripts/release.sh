#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-}"
if [[ -z "$VERSION" ]]; then
  echo "Использование: ./scripts/release.sh <version> (например: 0.6.1)" >&2
  exit 1
fi
VERSION="${VERSION#v}"
TAG="v${VERSION}"

echo "=== 1. Проверка чистого git ==="
if [[ -n "$(git status --porcelain)" ]]; then
  echo "Ошибка: рабочее дерево не чистое (есть незакоммиченные изменения)." >&2
  exit 1
fi

echo "=== 2. Проверка CHANGELOG.md ==="
if ! grep -qE "^## \[?${VERSION}\]?( |$)" CHANGELOG.md; then
  echo "Ошибка: в CHANGELOG.md нет секции для версии ${VERSION}." >&2
  exit 1
fi

echo "=== 3. Проверка Cargo.lock (--locked) ==="
cargo check --workspace --locked

echo "=== 4. fmt, clippy, test ==="
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

echo "=== 5. Создание аннотированного тега ${TAG} ==="
git tag -a "$TAG" -m "Release ${TAG}"
echo "Готово! Тег ${TAG} создан. Для публикации выполните:"
echo "  git push origin main ${TAG} && git push tea main ${TAG}"
