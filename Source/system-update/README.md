# hyde-system-update

Rust implementation of the Waybar update-checking path and the `pm` package
manager wrapper previously implemented by Python `system.update.py`, `pm.py`,
`package_managers/*.py`, and shell `pm.sh`.

## Compatibility spec

### system.update CLI

- `hyde-shell system.update` / `hyde-system-update [status]`
  - Stale-while-revalidate: with a runtime cache present
    (`$XDG_RUNTIME_DIR/hyde/update_info.json`, falling back to `/tmp`) it prints
    the cached counts immediately and, when the cache is older than
    `HYDE_UPDATE_REFRESH_STALE_SECS` (default 3600), spawns a detached
    background refresh that revalidates with real syncs (see below), rewrites
    the cache, and signals Waybar (`RTMIN+20`) to redraw. Expiry is only
    checked when `status` is invoked, so how old the printed value can get
    also depends on the caller's interval (the shipped Waybar module calls
    it every 86400 s; the refresh's signal redraws it sooner once fresh
    counts land). It never waits on the network. Local-only writes (the
    interactive view, copying cached records) never renew the cache's
    freshness stamp; only a fresh collection does. Without a cache it collects once, fresh, under the
    fresh timeout caps, writes the cache, and prints one JSON object.
  - Also accepts the descriptive `every <interval>` form as a no-op status alias.
- `hyde-system-update up`
  - Reads cached records (or collects them if missing), stores them, and opens
    `xdg-terminal-exec --title=systemupdate -- <self> interactive`.
  - Falls back to the current TTY when no launcher exists; otherwise prints
    `system_update: xdg-terminal-exec is not available` to stderr and exits `1`.
- `hyde-system-update interactive`
  - Shows the summary and pending-update previews, asks `Apply updates now
    [Y/n]`, runs the pending manager upgrades, waits for Enter, then refreshes
    the cached counts and signals Waybar.
  - Mutating actions inherit the terminal, so `sudo`, `yay`, and `paru` prompt
    for the user's password directly. No password is stored.
- `hyde-shell system.update refresh-waybar`
  - Sends `RTMIN+20` to Waybar via `pkill` and exits `0`.
- Invalid system.update arguments print an error to stderr and exit `2`.

### pm CLI (`hyde-shell pm`, `hyde-shell pm.sh`, `hyde-system-update pm`)

Supported commands and aliases:

- `install` / `i [pkg...]`
- `remove` / `r [pkg...]`
- `upgrade` / `u`
- `fetch` / `f` / `sync` (sync package databases)
- `info` / `n <pkg>`
- `list` / `l <all|installed>`
- `list-installed` / `li`, `list-all` / `la`
- `search` / `s <all|installed>`, `search-installed` / `si`, `search-all` / `sa`
- `which` / `w`
- `query` / `pq <pkg>`
- `file-query` / `fq <path>`
- `count-updates` / `cu`
- `list-updates` / `lu`

Global flags: `--pm NAME`, `--no-confirm`, `--available`, `-h`/`--help` / `h` / `help`.

- `pm` manager detection follows the old `pm.sh` order:
  `paru`, `yay`, `pacman`, `apt`, `dnf`, `zypper`, `apk`, `brew`, `scoop`,
  `flatpak` (unless forced by `--pm` or a valid `PM` environment variable).
- `upgrade` runs `fetch` first and then the manager upgrade, matching `pm.sh`.
  The `interactive` update view upgrades each pending manager directly, matching
  the old Waybar flow.
- `query` prints `Installed` / `Not installed` and exits `1` when not installed,
  matching `pm.sh` (`globalcontrol.sh` relies on this).
- Interactive commands keep the user's locale; only captured/parsed commands use
  `LANG=C` / `LC_ALL=C` (preserving HyDE #2219).
- `--no-confirm` (or `PACKAGE_MANAGER_NO_CONFIRM`) appends the manager's
  no-confirm flag for non-interactive use.

Mutating actions map to the existing manager commands:

| Manager | install | remove | upgrade | fetch |
|---|---|---|---|---|
| pacman | `sudo pacman -S --needed [--noconfirm] pkgs` | `sudo pacman -Rsc [--noconfirm] pkgs` | `sudo pacman -Syu [--noconfirm]` | `sudo pacman -Sy [--noconfirm]` |
| yay | `yay -S --needed [--noconfirm] pkgs` | `yay -Rsc [--noconfirm] pkgs` | `yay -Su [--noconfirm]` | `yay -Sy [--noconfirm]` |
| paru | `paru -S --needed [--noconfirm] pkgs` | `paru -Rsc [--noconfirm] pkgs` | `paru -Su [--noconfirm]` | `paru -Sy [--noconfirm]` |
| flatpak | `flatpak install [-y] pkgs` | `flatpak uninstall [-y] pkgs` | `flatpak update [-y]` | `flatpak update --appstream` |
| apt | `sudo apt install [-y] pkgs` | `sudo apt remove [-y] pkgs` | `sudo apt upgrade [-y]` | `sudo apt update` |
| dnf | `sudo dnf install [-y] pkgs` | `sudo dnf remove [-y] pkgs` | `sudo dnf upgrade [-y]` | `sudo dnf check-update` |
| zypper | `sudo zypper install [-y] pkgs` | `sudo zypper remove [-y] pkgs` | `sudo zypper update [-y]` | `sudo zypper refresh [-y]` |
| apk | `sudo apk add [--no-confirm] pkgs` | `sudo apk del [--no-confirm] pkgs` | `sudo apk upgrade [--no-confirm]` | `sudo apk update` |
| brew | `brew install pkgs` | `brew uninstall pkgs` | `brew upgrade` | `brew update` |
| scoop | `scoop install pkgs` | `scoop uninstall pkgs` | `scoop update` | writes cached `scoop search` list |

- System package managers use `sudo` with inherited stdio, so the terminal
  prompts for the user's password (and `yay`/`paru` prompt through their own
  sudo calls when needed). No password is stored.
- Pacman AUR helper packages (`paru`, `paru-bin`, `yay`, `yay-bin`) use the
  previous git-clone + `makepkg -si` flow.
- Interactive `install`/`remove`/`search` use `fzf` with the same preview command
  shape as `pm.sh`/`pm.py`.

### Waybar JSON contract

Stdout is exactly one JSON object with the same key order and spacing as the
Python implementation:

- No managers:
  `{"text": "", "tooltip": "No supported package managers found", "class": "up-to-date"}`
- Up to date:
  `{"text": "", "tooltip": "\uf058 Packages are up to date", "class": "up-to-date"}`
- Updates (`N` total):
  `{"text": "\uf0baf N", "tooltip": "Updates N\n<manager>: <count>\n...", "class": "updates"}`

The cache format keeps the original shape and adds a write timestamp:
`{"managers": [{"name": "...", "count": N}, ...], "updated_at": <unix secs>}`.
Caches without `updated_at` are read as stale and revalidated once.

### Manager detection and order

For `system.update` status collection, managers are selected from the commands
available in `PATH` and sorted by `(priority, name)`, with the same
priority-group conflict handling as `pm.py`:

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

Optimizations:

- All available managers are checked in parallel; results remain in manager
  priority/name order.
- Per-manager timeout defaults to 3 s (`HYDE_UPDATE_MANAGER_TIMEOUT_MS`), and the
  total collection deadline defaults to 5 s (`HYDE_UPDATE_TOTAL_TIMEOUT_MS`).
  Each manager runs in its own process group; a timeout kills the whole group,
  bounds stdout/stderr draining even if a descendant escapes the group, and
  reports `0` updates with diagnostics on stderr.
- Counting queries validate exit status per manager: `pacman`/`yay`/`paru`
  exit `1` when there are no updates, `dnf` exits `100` when updates are
  available, and failures such as APT exit `100` are reported as query errors
  (Waybar still treats the manager as `0`; `pm count-updates` fails).
- The fast local path reads already-synced databases (`pacman -Qu`,
  `flatpak remote-ls --updates --cached`), so it can miss updates published
  since the last sync. The background refresh restores the original freshness
  semantics: `checkupdates` (temporary DB + network sync; from
  `pacman-contrib`, already a HyDE dependency) for pacman when available, and
  `flatpak remote-ls --updates` without `--cached` for Flatpak. `yay -Qua` /
  `paru -Qua` already query the AUR live on both paths.
- Refresh is single-flight via `$XDG_RUNTIME_DIR/hyde/update_refresh.lock`
  (reclaimed after 600 s if abandoned), runs each manager in parallel with
  fresh timeouts (20 s per manager / 45 s total by default,
  `HYDE_UPDATE_FRESH_MANAGER_TIMEOUT_MS` / `HYDE_UPDATE_FRESH_TOTAL_TIMEOUT_MS`;
  the generic timeout variables are fallbacks that apply only when the
  corresponding fresh-specific value is absent or invalid, and a valid
  fresh-specific value wins even when larger), and signals Waybar
  `RTMIN+20` after writing the cache.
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

The install script builds release with an explicit `--target-dir` (honoring
`CARGO_TARGET_DIR`), copies from that same directory into `~/.local/bin` (pass
a crate path as its first argument to install from elsewhere).
`Scripts/install.sh` and `Scripts/restore_cfg.sh` invoke it after deploying
configs, skipping the build during dry runs. `rust` is declared in
`Scripts/dots/deps.toml` (and listed in `Scripts/pkg_extra.lst`) so fresh
installs have `cargo` available.

`Configs/.local/lib/hyde/system.update` and `pm.sh` are tiny shell entry points
that exec the Rust binary; the old Python implementation files were removed.
On upgrades, `Scripts/install_system_update.sh` also deletes stale
`system.update.py`, `pm.py`, and `package_managers/` copies from
`~/.local/lib/hyde` once the new entry points are deployed, so an old
`system.update.py` cannot shadow the extensionless entry point.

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
