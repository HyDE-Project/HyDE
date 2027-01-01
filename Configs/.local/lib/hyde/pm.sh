#!/usr/bin/env bash
# Compatibility entry point for hyde-shell pm / pm.sh -> Rust implementation.
bin="${HYDE_SYSTEM_UPDATE_BIN:-}"
if [ -z "${bin}" ] || [ ! -x "${bin}" ]; then
	bin="$(command -v hyde-system-update 2>/dev/null || true)"
fi
if [ -z "${bin}" ] || [ ! -x "${bin}" ]; then
	bin="${HOME}/.local/bin/hyde-system-update"
fi
if [ ! -x "${bin}" ]; then
	echo "pm: hyde-system-update not found; build it with Scripts/install_system_update.sh" >&2
	exit 127
fi
exec "${bin}" pm "$@"
