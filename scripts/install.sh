#!/usr/bin/env bash
# Профессиональный установщик dimash (из GitHub Releases с SHA-256 или из исходников).
# Поддерживает Linux x86_64 / aarch64, идемпотентен, безопасно очищает временные файлы.
set -euo pipefail

DEFAULT_REPO="${DIMASH_REPO:-Utkautka1/DimaSh}"
REPO="${DEFAULT_REPO}"
VERSION="latest"
PREFIX=""
FROM_SOURCE=0
ADD_TO_SHELLS=0
SET_DEFAULT=0
UNINSTALL=0
DRY_RUN=0
TMP_DIR=""

usage() {
    cat <<'EOF'
dimash installer

Usage:
  scripts/install.sh [OPTIONS]

Options:
  --prefix <DIR>       Install prefix (default: ~/.local, or /usr/local for root)
  --version <TAG>      Release tag to install, e.g. v0.1.0 (default: latest)
  --repo <OWNER/REPO>  GitHub repository for release downloads (default: Utkautka1/DimaSh)
  --from-source        Build from the local repository with cargo --release
  --add-to-shells      Register installed binary in /etc/shells (requires root)
  --set-default        Register in /etc/shells (via sudo if needed) and run chsh
  --uninstall          Remove installed dimash binary (and /etc/shells entry if root)
  --dry-run            Print planned actions without modifying the system
  -h, --help           Show this help message
EOF
}

log_info() { printf '\033[1;34m[dimash]\033[0m %s\n' "$*"; }
log_ok()   { printf '\033[1;32m[ok]\033[0m     %s\n' "$*"; }
log_warn() { printf '\033[1;33m[warn]\033[0m   %s\n' "$*" >&2; }
log_err()  { printf '\033[1;31m[error]\033[0m  %s\n' "$*" >&2; }

cleanup() {
    if [[ -n "${TMP_DIR}" && -d "${TMP_DIR}" ]]; then
        rm -rf "${TMP_DIR}"
    fi
}
trap cleanup EXIT

run_cmd() {
    if [[ "${DRY_RUN}" -eq 1 ]]; then
        log_info "[dry-run] $*"
        return 0
    fi
    "$@"
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --prefix)
                [[ $# -ge 2 ]] || { log_err "--prefix требует аргумент"; exit 2; }
                PREFIX="$2"; shift 2 ;;
            --version)
                [[ $# -ge 2 ]] || { log_err "--version требует аргумент"; exit 2; }
                VERSION="$2"; shift 2 ;;
            --repo)
                [[ $# -ge 2 ]] || { log_err "--repo требует аргумент"; exit 2; }
                REPO="$2"; shift 2 ;;
            --from-source) FROM_SOURCE=1; shift ;;
            --add-to-shells) ADD_TO_SHELLS=1; shift ;;
            --set-default) ADD_TO_SHELLS=1; SET_DEFAULT=1; shift ;;
            --uninstall) UNINSTALL=1; shift ;;
            --dry-run) DRY_RUN=1; shift ;;
            -h|--help) usage; exit 0 ;;
            *) log_err "Неизвестный флаг: $1"; usage; exit 2 ;;
        esac
    done
    if [[ -z "${PREFIX}" ]]; then
        if [[ "$(id -u)" -eq 0 ]]; then
            PREFIX="/usr/local"
        else
            PREFIX="${HOME}/.local"
        fi
    fi
}

detect_target() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"
    if [[ "${os}" != "Linux" ]]; then
        log_err "Поддерживается только Linux (обнаружено: ${os})"
        exit 1
    fi
    case "${arch}" in
        x86_64|amd64) echo "x86_64-unknown-linux-gnu" ;;
        aarch64|arm64) echo "aarch64-unknown-linux-gnu" ;;
        *) log_err "Неподдерживаемая архитектура: ${arch}"; exit 1 ;;
    esac
}

ensure_dirs() {
    local bin_dir="${PREFIX}/bin"
    local cfg_dir="${XDG_CONFIG_HOME:-${HOME}/.config}/dimash"
    local data_dir="${XDG_DATA_HOME:-${HOME}/.local/share}/dimash"
    run_cmd mkdir -p "${bin_dir}"
    if [[ "$(id -u)" -ne 0 ]]; then
        run_cmd mkdir -m 0700 -p "${cfg_dir}" "${data_dir}"
    fi
}

install_from_source() {
    if ! command -v cargo >/dev/null 2>&1; then
        log_err "Не найден cargo. Установите Rust toolchain или запускайте без --from-source."
        exit 1
    fi
    local root
    root="$(cd "$(dirname "${BASH_SOURCE[0]:-.}")/.." && pwd)"
    if [[ ! -f "${root}/Cargo.toml" ]]; then
        log_err "Cargo.toml не найден в ${root}. Запустите скрипт из репозитория dimash."
        exit 1
    fi
    log_info "Сборка dimash (release) из ${root}..."
    run_cmd cargo build --release --locked -p dimash-cli --manifest-path "${root}/Cargo.toml"
    run_cmd install -m 0755 "${root}/target/release/dimash" "${PREFIX}/bin/dimash"
}

download_file() {
    local url="$1" dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 --connect-timeout 10 -o "${dest}" "${url}"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "${dest}" "${url}"
    else
        log_err "Нужен curl или wget для скачивания релиза."
        exit 1
    fi
}

verify_sha256() {
    local archive="$1" checksum_file="$2"
    if ! command -v sha256sum >/dev/null 2>&1; then
        log_err "Не найден sha256sum для проверки целостности архива."
        exit 1
    fi
    (cd "$(dirname "${archive}")" && sha256sum -c "$(basename "${checksum_file}")")
}

install_from_release() {
    local target asset base_url archive sum_file
    target="$(detect_target)"
    asset="dimash-${target}.tar.gz"
    if [[ "${VERSION}" == "latest" ]]; then
        base_url="https://github.com/${REPO}/releases/latest/download"
    else
        base_url="https://github.com/${REPO}/releases/download/${VERSION}"
    fi
    TMP_DIR="$(mktemp -d)"
    archive="${TMP_DIR}/${asset}"
    sum_file="${TMP_DIR}/${asset}.sha256"

    log_info "Загрузка ${base_url}/${asset}..."
    if [[ "${DRY_RUN}" -eq 1 ]]; then
        log_info "[dry-run] download ${asset} + ${asset}.sha256 -> verify -> install ${PREFIX}/bin/dimash"
        return 0
    fi
    download_file "${base_url}/${asset}" "${archive}"
    download_file "${base_url}/${asset}.sha256" "${sum_file}"
    log_info "Проверка SHA-256..."
    verify_sha256 "${archive}" "${sum_file}"
    tar -xzf "${archive}" -C "${TMP_DIR}"
    install -m 0755 "${TMP_DIR}/dimash" "${PREFIX}/bin/dimash"
}

register_shell() {
    local bin_path="${PREFIX}/bin/dimash"
    if [[ "${ADD_TO_SHELLS}" -ne 1 ]]; then
        return 0
    fi
    if ! grep -Fxq "${bin_path}" /etc/shells 2>/dev/null; then
        if [[ "${DRY_RUN}" -eq 1 ]]; then
            log_info "[dry-run] append ${bin_path} >> /etc/shells"
        elif [[ "$(id -u)" -eq 0 ]]; then
            printf '%s\n' "${bin_path}" >> /etc/shells
            log_ok "Добавлено в /etc/shells: ${bin_path}"
        elif command -v sudo >/dev/null 2>&1; then
            printf '%s\n' "${bin_path}" | sudo tee -a /etc/shells >/dev/null
            log_ok "Добавлено в /etc/shells: ${bin_path}"
        else
            log_warn "Для записи в /etc/shells нужны права root или sudo — пропускаем."
            return 0
        fi
    else
        log_ok "${bin_path} уже зарегистрирован в /etc/shells"
    fi
    if [[ "${SET_DEFAULT}" -eq 1 ]]; then
        if [[ "${DRY_RUN}" -eq 1 ]]; then
            log_info "[dry-run] chsh -s ${bin_path}"
        elif command -v chsh >/dev/null 2>&1; then
            chsh -s "${bin_path}"
            log_ok "Shell по умолчанию изменён на ${bin_path} (перезайдите в сессию)"
        else
            log_warn "Команда chsh не найдена — задайте ${bin_path} вручную."
        fi
    fi
}

uninstall_dimash() {
    local bin_path="${PREFIX}/bin/dimash"
    if [[ -f "${bin_path}" ]]; then
        run_cmd rm -f "${bin_path}"
        log_ok "Удалён бинарник: ${bin_path}"
    else
        log_info "Бинарник не найден: ${bin_path}"
    fi
    if [[ "$(id -u)" -eq 0 && -f /etc/shells ]] && grep -Fxq "${bin_path}" /etc/shells; then
        if [[ "${DRY_RUN}" -eq 1 ]]; then
            log_info "[dry-run] remove ${bin_path} from /etc/shells"
        else
            grep -Fxv "${bin_path}" /etc/shells > /etc/shells.dimash.tmp && mv /etc/shells.dimash.tmp /etc/shells
            log_ok "Удалена запись из /etc/shells: ${bin_path}"
        fi
    fi
}

verify_and_hint() {
    local bin_dir="${PREFIX}/bin"
    local bin_path="${bin_dir}/dimash"
    if [[ "${DRY_RUN}" -eq 1 ]]; then
        return 0
    fi
    log_ok "Установлен: $("${bin_path}" --version) -> ${bin_path}"
    case ":${PATH}:" in
        *":${bin_dir}:"*) ;;
        *)
            log_warn "${bin_dir} отсутствует в PATH."
            printf '  Добавьте в профиль: export PATH="%s:$PATH"\n' "${bin_dir}" >&2
            ;;
    esac
    log_info "Конфиг Lua (опционально): ${XDG_CONFIG_HOME:-${HOME}/.config}/dimash/init.lua"
}

main() {
    parse_args "$@"
    if [[ "${UNINSTALL}" -eq 1 ]]; then
        uninstall_dimash
        exit 0
    fi
    ensure_dirs
    if [[ "${FROM_SOURCE}" -eq 1 ]]; then
        install_from_source
    else
        install_from_release
    fi
    register_shell
    verify_and_hint
}

main "$@"
