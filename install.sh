#!/usr/bin/env bash
set -euo pipefail

project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
user_home="${HOME:?HOME must be set}"
cargo_root="${CARGO_HOME:-$user_home/.cargo}"
install_mode="system"
if [[ "${1:-}" == "--user" ]]; then
  install_mode="user"
elif [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  echo "Usage: bash install.sh [--user]"
  echo "  (default)  Atomically install to /usr/local/bin/taskotto (symlink from ~/.cargo/bin)"
  echo "  --user     Install to \$HOME/.local/bin/taskotto without sudo"
  exit 0
fi

if [[ "$install_mode" == "user" ]]; then
  target_dir="$user_home/.local/bin"
else
  target_dir="/usr/local/bin"
fi
binary="$target_dir/taskotto"

if [[ -f "$project_dir/Cargo.toml" ]]; then
  if ! command -v cargo >/dev/null 2>&1; then
    echo 'Rust/Cargo is required to build from source: https://rustup.rs' >&2
    exit 1
  fi
  cargo build --manifest-path "$project_dir/Cargo.toml" --locked --release
  source_binary="$project_dir/target/release/taskotto"
else
  source_binary="$project_dir/taskotto"
fi

if [[ ! -f "$source_binary" || ! -x "$source_binary" ]]; then
  echo 'Taskotto binary is missing or not executable' >&2
  exit 1
fi

if [[ "$install_mode" == "user" || "${EUID:-$(id -u)}" -eq 0 ]]; then
  mkdir -p -- "$target_dir"
  install -m755 -- "$source_binary" "$binary"
else
  sudo install -m755 -- "$source_binary" "$binary"
fi

if [[ "$install_mode" == "system" && -d "$cargo_root/bin" ]]; then
  ln -sf -- "$binary" "$cargo_root/bin/taskotto"
fi

"$binary" --install-desktop
echo "Installed Taskotto to $binary and updated launcher and icon."
