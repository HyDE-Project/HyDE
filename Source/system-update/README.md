# hyde-system-update

Read-only Rust implementation of the update-checking path previously implemented
by `Configs/.local/lib/hyde/system.update.py`, `pm.py`, and
`Configs/.local/lib/hyde/package_managers/`.

## Compatibility spec

### CLI

- `hyde-shell system.update` / `hyde-system-update [status]`
  - Collects pending update counts, writes the runtime cache
    (`$XDG_RUNTIME_DIR/hyde/update_info.json`, falling back to `/tmp`), prints one
    JSON object to stdout, and exits `0`.
  - Also accepts the descriptive `every <interval>` form as a no-op status alias.
- `hyde-system-update up`
  - Reads the cached records (or collects them if missing), stores them, and opens
    `xdg-terminal-exec --title=systemupdate -- <self> interactive`.
  - Falls back to the current TTY when no launcher exists; otherwise prints
    `system_update: xdg-terminal-exec is not available` to stderr and exits `1`.
- `hyde-system-update interactive`
  - Shows the summary/previews and waits for Enter. It is intentionally read-only.
- `hyde-shell system.update refresh-waybar`
  - Sends `RTMIN+20` to Waybar via `pkill` and exits `0`.
- `pm` compatibility mode (`hyde-shell pm.py ...`)
  - Supports `--available`, `--pm NAME`, `--no-confirm` (ignored),
    `which`/`w`, `count-updates`/`cu`, and `list-updates`/`lu`.
  - Mutating actions are rejected with exit `2`; this helper never installs,
    syncs, or upgrades packages and never requires root.

Invalid system.update arguments print an error to stderr and exit `2`.

### Waybar JSON contract

Stdout is exactly one JSON object with the same key order and spacing as the
Python implementation:

- No managers:
  `{"text": "", "tooltip": "No supported package managers found", "class": "up-to-date"}`
- Up to date:
  `{"text": "", "tooltip": "\uf058 Packages are up to date", "class": "up-to-date"}`
- Updates (`N` total):
  `{"text": "\uf0baf N", "tooltip": "Updates N\n<manager>: <count>\n...", "class": "updates"}`

The cache format is preserved:
`{"managers": [{"name": "...", "count": N}, ...]}`.

### Manager detection and order

Managers are selected from the commands available in `PATH` and sorted by
`(priority, name)`, with the same priority-group conflict handling as `pm.py`:

- priority 10: `apt`, `dnf`, `pacman`, `zypper`
- priority 20: `paru`, `yay` (conflict within the group)
- priority 30: `flatpak`

### Counting commands

| Manager | Command | Parsing |
|---|---|---|
| pacman | `pacman -Qu` | non-empty lines |
| yay | `yay -Qua` | non-empty lines |
| paru | `paru -Qua` | non-empty lines |
| flatpak | `flatpak remote-ls --updates --cached --columns=application` | non-empty lines not starting with `Application` |
| apt | `apt list --upgradeable` | non-empty lines not starting with `Listing` |
| dnf | `dnf check-update -q` | non-empty/non-header lines with at least 3 fields and a `.` in the package field |
| zypper | `zypper list-updates` | same header filtering as the Python backend |

Optimizations over the Python implementation:

- All available managers are checked in parallel; output order still matches
  manager priority/name order.
- Per-manager timeout defaults to 3 s (`HYDE_UPDATE_MANAGER_TIMEOUT_MS`), and the
  total collection deadline defaults to 5 s (`HYDE_UPDATE_TOTAL_TIMEOUT_MS`).
  Hung children are killed and reported as `0` updates with diagnostics on stderr.
- pacman reads the local sync DB with `pacman -Qu` instead of running
  `checkupdates`, which creates a temporary DB and performs a network sync.
- flatpak uses `--cached` to avoid blocking on remote metadata refreshes.
- Missing commands, spawn errors, non-zero exits, malformed/empty output, and
  timeouts are handled without crashing; stdout stays clean JSON.

## Build, test, and install

```sh
cd Source/system-update
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# from the repository root
cd ../..
./Scripts/install_system_update.sh
```

The install script installs `hyde-system-update` into `~/.local/bin` (pass a
crate path as its first argument to install from elsewhere).

`Scripts/install.sh` and `Scripts/restore_cfg.sh` invoke
`Scripts/install_system_update.sh` after deploying configs. `rust` is listed in
`Scripts/pkg_extra.lst` so fresh installs have `cargo` available.

The Python files in `Configs/.local/lib/hyde/` are thin shims that `exec` the
Rust binary; they are kept only so existing `hyde-shell system.update` /
`hyde-shell pm.py` entry points continue to resolve through `hyde-shell`.

## Benchmark on this machine (2026-12-30)

Waybar entry point: `hyde-shell system.update` (the module runs it with a
86400-second interval).

| Measurement | Python before | Rust after |
|---|---:|---:|
| Full status run | 13.159 s | 3.044–3.103 s |
| pacman count | 8.115 s | 0.206 s |
| yay count | 0.775 s | 3.010 s (bounded timeout when AUR/network stalls) |
| flatpak count | 2.016 s | 0.192 s |

The original implementation has no timeouts: in a later run where the network
stalled, the Python full path exceeded the 60 s benchmark timeout while the Rust
path still completed in ~3.0 s and returned the same JSON.

Verified on this machine:
- old and new `hyde-shell system.update` stdout were byte-identical
  (`text: "󰮯 43"`, `pacman: 43`, `yay: 0`, `flatpak: 0`);
- `python3 -m json.tool` accepts the output;
- `hyde-shell system.update every 86400s` also returns the same JSON with exit 0.
