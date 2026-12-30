#!/usr/bin/env bash
# Build and install the Rust system.update helper used by Waybar's custom/updates module.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
crate_dir="${1:-${repo_root}/Source/system-update}"
bin_dir="${HOME}/.local/bin"
target_bin="${bin_dir}/hyde-system-update"

cleanup_legacy_entrypoints() {
	# Remove legacy Python entry points once the Rust shims have been deployed
	# so `hyde-shell system.update` resolves the extensionless entry point
	# instead of a stale `system.update.py` left behind by an older release.
	local hyde_lib="${HOME}/.local/lib/hyde"
	if [ -f "${hyde_lib}/system.update" ] || [ -f "${hyde_lib}/pm.sh" ]; then
		rm -f "${hyde_lib}/system.update.py" "${hyde_lib}/pm.py"
		rm -rf "${hyde_lib}/package_managers"
	fi
}

if [ "${1:-}" = "--cleanup" ]; then
	cleanup_legacy_entrypoints
	echo "Cleaned legacy system update entry points"
	exit 0
fi

if ! command -v cargo >/dev/null 2>&1; then
	echo "hyde-system-update: cargo not found; install Rust (e.g. pacman -S rust) and run:" >&2
	echo "  ${script_dir}/install_system_update.sh" >&2
	exit 1
fi

if [ ! -f "${crate_dir}/Cargo.toml" ]; then
	echo "hyde-system-update: Cargo.toml not found in ${crate_dir}" >&2
	exit 1
fi

target_dir="${CARGO_TARGET_DIR:-${crate_dir}/target}"
case "${target_dir}" in
/*) ;;
*) target_dir="${PWD}/${target_dir}" ;;
esac

cargo build --release --manifest-path "${crate_dir}/Cargo.toml" --target-dir "${target_dir}"
mkdir -p "${bin_dir}"
install -m 0755 "${target_dir}/release/hyde-system-update" "${target_bin}"

if [ "${HYDE_SYSTEM_UPDATE_DEFER_CLEANUP:-0}" != "1" ]; then
	cleanup_legacy_entrypoints
fi

echo "Installed ${target_bin}"
