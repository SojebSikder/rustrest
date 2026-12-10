#!/usr/bin/env bash
#
# Uninstaller for Rustrest (https://github.com/SojebSikder/rustrest)
#
# Removes the `rustrest` binary and the desktop shortcut/icon created by
# install.sh. User data (workspaces, sessions, plugins, cloud settings) is kept
# unless PURGE=1 is set or --purge is passed.
#
# Usage:
#   curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/SojebSikder/rustrest/main/uninstall.sh | sh
#
#   # also delete all user data:
#   curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/SojebSikder/rustrest/main/uninstall.sh | PURGE=1 sh
#
# Environment variables:
#   INSTALL_DIR  Directory the binary was installed into (default: "$HOME/.local/bin")
#   PURGE        Set to 1 to also remove user data (default: 0)

set -eu

BINARY_NAME="rustrest"
APP_NAME="Rustrest"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
PURGE="${PURGE:-0}"

info() { printf '\033[1;34m==>\033[0m %s\n' "$1"; }
warn() { printf '\033[1;33mwarning:\033[0m %s\n' "$1" >&2; }
error() { printf '\033[1;31merror:\033[0m %s\n' "$1" >&2; exit 1; }

remove_file() {
  if [ -e "$1" ] || [ -L "$1" ]; then
    rm -f "$1"
    info "Removed $1"
  fi
}

# Mirrors `dirs::data_dir()` used by the app.
data_dir() {
  case "$(uname -s)" in
    Linux) printf '%s/%s' "${XDG_DATA_HOME:-$HOME/.local/share}" "$APP_NAME" ;;
    Darwin) printf '%s/Library/Application Support/%s' "$HOME" "$APP_NAME" ;;
    *) error "unsupported OS: $(uname -s) (on Windows, delete the extracted folder and %APPDATA%\\${APP_NAME} manually)" ;;
  esac
}

remove_desktop_integration() {
  [ "$(uname -s)" = "Linux" ] || return 0

  local icon_root="$HOME/.local/share/icons/hicolor"
  remove_file "$HOME/.local/share/applications/rustrest.desktop"
  remove_file "${icon_root}/256x256/apps/rustrest.png"

  if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$icon_root" ]; then
    gtk-update-icon-cache -f -t "$icon_root" >/dev/null 2>&1 || true
  fi
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
  fi
}

main() {
  for arg in "$@"; do
    case "$arg" in
      --purge) PURGE=1 ;;
      -h|--help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
      *) error "unknown argument: $arg" ;;
    esac
  done

  local bin_path="${INSTALL_DIR}/${BINARY_NAME}" data
  data="$(data_dir)"

  if [ -e "$bin_path" ]; then
    remove_file "$bin_path"
  else
    warn "${bin_path} not found (set INSTALL_DIR if you installed elsewhere)"
    local other
    other="$(command -v "$BINARY_NAME" 2>/dev/null || true)"
    if [ -n "$other" ]; then
      warn "another ${BINARY_NAME} was found at ${other}; it was left untouched"
    fi
  fi

  remove_desktop_integration

  if [ "$PURGE" = "1" ]; then
    if [ -d "$data" ]; then
      rm -rf "$data"
      info "Removed user data at ${data}"
    fi
  elif [ -d "$data" ]; then
    info "User data kept at ${data} (re-run with PURGE=1 to delete it)"
  fi

  info "${APP_NAME} has been uninstalled."
}

main "$@"
