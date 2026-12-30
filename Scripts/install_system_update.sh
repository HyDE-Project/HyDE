#!/usr/bin/env bash
# Build and install the Rust system.update helper used by Waybar's custom/updates module.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
crate_dir="${1:-${repo_root}/Source/system-update}"
bin_dir="${HOME}/.local/bin"
target_bin="${bin_dir}/hyde-system-update"

if ! command -v cargo >/dev/null 2>&1; then
	echo "hyde-system-update: cargo not found; install Rust (e.g. pacman -S rust) and run:" >&2
	echo "  ${script_dir}/install_system_update.sh" >&2
	exit 1
fi

if [ ! -f "${crate_dir}/Cargo.toml" ]; then
	echo "hyde-system-update: Cargo.toml not found in ${crate_dir}" >&2
	exit 1
fi

cargo build --release --manifest-path "${crate_dir}/Cargo.toml"
mkdir -p "${bin_dir}"
install -m 0755 "${crate_dir}/target/release/hyde-system-update" "${target_bin}"
echo "Installed ${target_bin}"
