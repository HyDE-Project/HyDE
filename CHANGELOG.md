# Changelog

<!--
All notable changes to 'HyDE' will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to _Modified_ [CalVer](https://calver.org/). See [Versioning](https://github.com/HyDE-Project/HyDE/blob/master/RELEASE_POLICY.md#versioning-yymq) For more info
 -->

## Unreleased

### Added

- Rofi: each rofi menu can open centered on screen instead of at the cursor, set with `follow_cursor` in `~/.config/hyde/config.toml`. `[rofi] follow_cursor` applies to all menus, and `follow_cursor` under a menu's own section overrides it for that menu: `[rofi.cliphist]`, `[rofi.emoji]`, `[rofi.glyph]`, `[rofi.hyprlock]`, `[rofi.animation]`, and the new `[rofi.quickapps]`, `[rofi.waybar]`, `[rofi.layout]`, `[rofi.workflow]`, `[rofi.shader]` and `[rofi.blur]` sections. Both default to `true`, so menus still open at the cursor unless one is set to `false`

### Fixed

- Cursor theme: a restore now repairs `index.theme`, `cursor.theme` and `manifest.hl` in `/usr/local/share/icons/Bibata-Modern-Ice` when an older `deez-dots` installed them as directories (#2254). Programs that read `index.theme`, such as `hyprland-share-picker`, crashed on it
- Wallbash: Spotify now follows the wallpaper colours when spicetify was installed with its official install script (#1700). That script puts the program in `~/.spicetify`, which is not in the `PATH` of the desktop session, so every colour change failed with `spicetify: command not found`. If spicetify is not installed at all, the Spotify script now says so and stops, instead of first asking for the password to change Spotify's permissions
- Shell: `hyde-shell version` works again when the last commit message contains an apostrophe (#2255). `Scripts/version.sh --cache` put the message between single quotes in `~/.local/state/hyde/version` without escaping it, so the first apostrophe ended the quotes: the version came out empty or outdated, and the following lines of the message ran as commands. An apostrophe in the clone path, branch or remote had the same effect. A file that is already broken is repaired by the next restore
- Lock screen: the default layout uses far less CPU while the screen is locked (6-10% of a core instead of 31-35% on a 12th-gen Intel laptop) and no longer adds a line to the journal every second. The song title and the media buttons now refresh every 2 seconds, also in "Arfan on Clouds". With several media players open, the buttons control the one whose title is shown
- GPU detection: AMD integrated GPUs that report as a PCI "Display controller" (e.g. Radeon 840M/860M on AMD + NVIDIA laptops in hybrid mode) are now detected. Before, the uwsm GPU env script treated these laptops as NVIDIA-only and forced `__GLX_VENDOR_LIBRARY_NAME=nvidia` and `LIBVA_DRIVER_NAME=nvidia` for the whole session, and the Waybar GPU info module could not show the AMD GPU

## v26.11.12

### Added

- Hyprland: Added blur variant profile selector. Add your own in ~/.config/hypr/blurs/
- Waybar: "Show Cover" in the right-click menu of the media player (`custom/mediaplayer`, `group/mediaplayer`) and Spotify (`custom/spotify`) modules opens the current track's album art (#2153). Waybar tooltips are Pango text and cannot show images, so `mediacover.py` opens a small layer-shell popup next to the bar (top or bottom, following `WAYBAR_POSITION`) instead: a 300 px cover with title, artist and album as an overlay, in the active wallbash colours. It follows track changes while open and is non-modal, so it can stay up while you keep working; a click on it, Esc, choosing "Show Cover" again or the player closing dismisses it. `file://` art is shown in place, `http(s)` art is downloaded into `$XDG_RUNTIME_DIR/hyde/mediacover/` (tmpfs), which only ever holds the cover on screen: the previous one is deleted on every track change, the rest when the popup closes, and leftovers of a killed popup on the next start. A track without art shows a music-note placeholder. Uses GTK 3 and gtk-layer-shell, both already required by Waybar
- Settings: add a searchable system and HyDE tool hub with live Waybar colours and a copyable system overview. Optional: offered with the other extra dots during `install.sh` and launched from the app launcher (`hyde-settings.desktop`). Pulled from its own [settings-gtk](https://github.com/HyDE-Project/settings-gtk) repo; see its manual there.
- Docs: link to Lua migration guide in `README.md` and `MIGRATION-LUA.md`
- Waybar: add VSCodium and Chromium icon rules to window module
- Theme import: the "More Themes" fzf picker (`hydectl theme import`) marks themes already present in `~/.config/hyde/themes` with a "✓ installed" suffix, so browsing the gallery no longer requires cross-checking what's already on disk
- Notifications: popup position can be set with `position` under `[notification]` in `~/.config/hyde/config.toml`, for both dunst and swaync. Accepts `top-left`, `top-center`, `top-right`, `center-left`, `center`, `center-right`, `bottom-left`, `bottom-center` and `bottom-right`. For swaync it also moves the control center. Leaving it unset keeps the position from `dunst.conf` / swaync's `config.json` (top right by default)

### Changed

- Scripts: refactor hyde-shell open to use config.toml , mime . --fallback resolution handling.
- Weather: the Waybar tooltip is now a table with aligned columns. Current conditions line up their values; each day has a bold title and a summary line with high, low, sunrise and sunset in bold, then one row per 3-hour slot with hour, icon, temperature, sky, cloud / rain / sun / wind / fog / frost / snow chances and, only when above 0, thunder. All days share one set of column widths, numbers are right-aligned under their heading, and the hour is shown without a leading zero. Commas are gone. Temperatures are limited to -99..99 °C (-99..199 °F) and percentages to 0..100, and a missing or non-numeric value shows as `–` instead of breaking the tooltip (a missing field used to raise `KeyError`, so the bar showed nothing). Text from wttr.in is escaped before it goes into the markup, and wind now reads `11 km/h` instead of `11Km/h`. The column headings use `WEATHER_CHANCE_LABEL_OVERCAST`, `_RAIN`, `_SUNSHINE`, `_WIND`, `_FOG`, `_FROST` and `_SNOW`; their defaults changed from `Overcast` / `Sunshine` to `Clouds` / `Sun` so the heading does not read like a sky description. Fog, Frost and Snow were originally rare events without a heading of their own, appended to the row like Thunder still is — a slot with more than one at once (e.g. frost *and* snow together, common near freezing) made that trailing text long enough to cross the GTK tooltip's wrap width, so the overflow dropped onto its own line and broke the table mid-row; they now get fixed-width columns like the other chances instead. A chance column that is 0% for every row of every requested day is left out of the table entirely, so a region without fog, frost or snow doesn't permanently pay tooltip width for a column it never uses. Needs a monospace tooltip font, which the shipped Waybar style sets


### Fixed
- Notifications: an app launch error such as "Executable not found" (for example after a typo in the rofi app launcher) now disappears after 10 seconds instead of staying on screen until logout (#2246). app2unit sends these errors as critical notifications, and HyDE's dunst configuration never expires critical ones; a dunst rule now gives critical notifications from app2unit a timeout, while all other critical notifications stay on screen as before. Applies after the next `hyde-shell wallbash dunst` or theme change. swaync has no per-app timeout, so its shipped `config.json` gets a `notification-visibility` rule that downgrades critical app2unit notifications to normal; they then use the normal `timeout` (10 s) and the normal style
- Install: a dry run (`./install.sh -r -t`) no longer runs the migrations. `run_pending_migrations()` ignored `flg_DryRun`, so the call at the end of the restore executed every pending migration in `Scripts/migrations/`, which then deleted deez-dots records and cached bundles or moved Waybar modules, and recorded each one in `~/.local/state/hyde/migration/applied`. The next real restore then skipped them as already done, so a migration that needs the files the real deploy puts in place ran too early, during the dry run, and never again. In a dry run the migrations are now only listed (`Would run <file>`), and the state file and its directory are left untouched
- Shell: the install/restore script's chsh call no longer fails with `"<path>" is not listed in /etc/shells` for a shell it just confirmed is installed and listed (#2221). `restore_shl.sh` resolved the shell with `command -v`, which, run as root (its PATH puts `/usr/sbin` ahead of `/usr/bin`) on a usrmerge system, can return `/usr/sbin/fish` — the same binary as the `/usr/bin/fish` entry in `/etc/shells`, but not that literal string. `shell_listed()` already matched the two by resolved path, but `chsh` checks `/etc/shells` by exact string and rejected it anyway. `shell_listed()` now also returns the literal `/etc/shells` entry it matched (`shell_listed_match`), and that is what gets passed to `chsh -s`.
- Hyprland: Update deez manifest.****
- Waybar: custom modules keep their spacing on current `waybar-git`. Since Waybar's [#5340](https://github.com/Alexays/Waybar/pull/5340), which is not in any release yet, a custom module puts the `.module` class on a box around its label instead of on the label, so `defaults.css`'s `label.module` padding and margin no longer applied: custom modules sat flush against each other and wide Nerd Font glyphs were clipped at the edge. The rule now also matches `label.text-button`, a class Waybar sets only on a custom module's label. Waybar 0.15.0 and older are unaffected; there that label has both classes, so the rule applies to it once, as before
- Package manager: interactive `pm` commands (`upgrade`, `install`, `remove`, `fetch`, `info`, `file-query`, `list-updates`), including the upgrade run from the Waybar update module, keep the user's locale (#2219). `ManagerContext.run()` in `pm.py` set `LANG=C` and `LC_ALL=C` for every command, so flatpak printed `?` in place of every multibyte character of its progress bar and pacman's bar no longer rendered the way it does in the user's locale. The C locale is now set only for the commands whose output `pm.py` captures and parses, such as `count-updates` and the package lists
- Waybar: on-click commands (`custom/wallchange`, `custom/theme`, ...) no longer get killed mid-run on non-systemd setups when the click itself triggers a Waybar reload (#2217, the non-systemd counterpart to #2216/#2193). Without systemd, `restart_waybar()` still hot-reloads Waybar with SIGUSR2, and Waybar's module teardown kills the process group of any on-click command it started, the same mechanism #2141 worked around for Caffeine. `hyde-shell app`'s non-systemd fallback now runs the command through `setsid -f -w`, taking it out of that process group before Waybar can reach it while still waiting for it and relaying its exit status, matching the systemd path's `-S both`; without `-w`, synchronous callers like hyprlock.sh's `--test` path raced the detached command and could delete its temp config before it was read.
- Hyprland: Dolphin's dialogs (Properties, Copying, File Already Exists, ...) float again (#2211). `window_rules.lua` put `org.kde.dolphin` (and `org.kde.ark`) in the floating class list, then undid it with a `float = false` on the trailing `filemanagers-fullscreen` rule; being the last match, that rule also overrode the title rules for the dialogs and every other file-manager dialog, so they tiled. Both classes left the floating list and the rule only keeps `opaque = true`, so file-manager main windows (and Ark) still tile by default. That rule also matched `.*ark.*` / `.*dolphin.*` / `.*nemo.*` anywhere in a class, which made darktable, dolphin-emu and other unrelated apps opaque; it now matches the file managers' own app ids only
- Wallpaper: `.webp` wallpapers now show up in the rofi wallpaper selector and can be set. `get_hashmap()` in `globalcontrol.sh` only searched for gif, jpg, jpeg and png, so `.webp` files were never hashed, thumbnailed or listed, even though `magick` and the wallpaper backends handle them. webp is now on that default list, on the matching lists used when importing a theme (`theme.patch.sh`, `theme.import.py`) and in the Dolphin "Set As Wallpaper..." menu (`wallpaper.kon.sh`).
- Waybar: icon-only Nerd Font glyphs in the Caffeine module, the eyecare drawer's backlight button and the media player drawer's previous/play-pause/next buttons no longer visually overlap the module next to them (#2206). Measuring their Pango ink vs. logical extents at the bar's 10px font size shows each glyph renders about 3px wider than the advance width GTK allocates it, more than the existing ~1px button margin absorbs; `custom/hyprsunset`'s `format` already ends in a space for the same kind of overflow, next to modules that didn't. Rather than adding that same trailing space to the other modules' `format` strings — which would skew `custom/caffeine`'s `"justify": "center"` off-center once the label gets more width than its content needs, e.g. from a themed min-width (noted in PR review) — `#custom-caffeine`, `#backlight.eyecare` and the three `#custom-mediaplayer-*` buttons get `padding-right: 0.3em` in `defaults.css` instead, which stays outside the centered text
- Waybar: the bar starts again after installing HyDE on top of Hyprdots (#1992). Hyprdots kept its modules in `~/.config/waybar/modules/` as bare fragments (`"cpu": { ... },`) for its config generator to paste together; HyDE includes each file there as a document of its own and never touches that directory, so Waybar read a fragment as the string `"cpu"` and aborted with `Json::Value::resolveReference(key, end): requires objectValue`. The v26.10.1 migration moves every module there that Waybar cannot load (a fragment, a file with unquoted `${...}` placeholders, an empty or comment-only file) to `~/.local/state/hyde/migration/v26.10.1/waybar/modules/`, and HyDE's own modules take their place. Modules that load are left alone
- Install: the installer no longer freezes after printing the theme status (#2156). It runs `theme.switch.sh -q`, which captured `wallpaper.sh`'s output with `$(...)`, and a command substitution only returns once every process holding its pipe has exited. On a fresh install no wallpaper daemon is running yet, so the backend started `awww-daemon` in the background; the daemon inherited that pipe and never exits, so the install hung with no output. It hit installs run from a graphical session such as KDE, where the daemon can start. `awww-daemon`, `swww-daemon`, the `waydeeper` daemon and the `hyprpaper` fallback now start with their output on `/dev/null`, and the quiet theme switch captures through a temp file, so a process left running by a backend can no longer block it
- State: values in `~/.local/state/hyde/staterc` are escaped, so sourcing it no longer runs commands or breaks on a quote (#2197). `staterc.sh` (used by `set_conf()` and the Lua selectors) wrote values between double quotes without escaping them, and `waybar.py` wrote them with no quotes at all, but scripts read staterc with `source`. A theme whose directory name contains `$(...)` or a backtick, saved as `HYDE_THEME` by `theme.switch.sh`, ran that command the next time a script loaded staterc; a single `"` in a value left the quote open, so sourcing failed and no value was set; and a Waybar layout path with a space made bash run its second word. Every writer now uses one format, `KEY="value"` with `\`, `"`, `$` and the backtick escaped by a backslash, which is what bash undoes inside double quotes, and refuses a value with a newline. The Lua and Python readers undo the same escapes and read lines written by older versions the way `source` does. Values with none of those characters are written exactly as before, so `hydebar` and `hyde-button` read them as they did; only the `WAYBAR_*` lines gain quotes
- Theming: the qt6ct colour scheme wallbash generates (`~/.config/qt6ct/colors/wallbash.conf`) no longer collides text and background colours. Of the 21 `QPalette` roles in `qtct.dcol`'s `active_colors`/`disabled_colors`/`inactive_colors`, all but three were hardcoded to `<wallbash_txt1>` (the text colour), including `Base`, `Window` and `AlternateBase` (the background roles plain `QWidget`/`QtQuick Controls` views and list/table rows paint text on). Any Qt6 app using those roles directly, instead of a Kirigami-style theme, rendered text the same colour as its own background — e.g. the Firewall KCM's rule table looked empty because its row text was invisible, which was first misdiagnosed as a `QQuickTableView` KDE bug ([upstream #28](https://invent.kde.org/plasma/plasma-firewall/-/issues/28)). Those three roles now use `<wallbash_pry1>`, matching the primary/text colour split `color.set.sh`'s `load_dconf_kdeglobals()` already uses for kdeglobals' own `Colors:View`
- State: `~/.local/state/hyde/staterc` no longer loses entries when two HyDE commands write it at once (#2194). `waybar.py`, `set_conf()` and the Lua selectors (workflows, animations, layouts, shaders) each read staterc and rewrote it in place, without a lock. A writer that read it during another one's rewrite saw an empty file and wrote back only its own key, so two overlapping `hyde-shell waybar --set` calls could wipe it down to one line and reset the workflow, animation, theme and shader. All three now take an `flock` on `staterc.lock` and replace staterc through a temp file and a rename, so it is never seen half written. Bash and Lua share the new `staterc.sh`, which also stores values literally: `set_conf()` used `sed`'s `c` command, which ate backslashes, and appended a third copy of a key that was already there twice
- Keybinds: `SUPER + T/E/B/C` (terminal, file manager, browser, editor) now launch the app configured in `config.toml` instead of always falling back to the `variables.lua` default (#2087). `key_binds.lua` loads before `dynamic.lua` merges the user's `~/.config/hyde/config.toml`, so binding `hl.dsp.exec_cmd(hyde.config.app.terminal)` read and froze the pre-merge default at bind time. The four binds now use `hyde.config.exec("app.terminal")` (and the matching paths for the others), which resolves the config value at keypress time instead.
- Waybar: the sensors module recovers from an empty or invalid saved page instead of crashing on every refresh.
- Theming: GTK 4 apps no longer hang in an endless reload loop after something writes `~/.config/gtk-4.0/settings.ini` (#2200). `theme.switch.sh` replaced `~/.config/gtk-4.0` with a symlink to the whole theme directory, so a tool that writes the user's GTK 4 settings there — nwg-look, kde-gtk-config, and others — wrote into the theme's own copy instead; GTK 4 then read that back as the theme's `settings.ini`, and a `gtk-application-prefer-dark-theme` key there drove some GTK 4 apps (reported for Ghostty) into reading the theme over and over instead of ever opening a window, which a previous `rm` of that file on every theme switch only delayed until the next write ([upstream GNOME/gtk#8478](https://gitlab.gnome.org/GNOME/gtk/-/work_items/8478)). `~/.config/gtk-4.0` is now a real directory; only the theme's own files (`gtk.css`, `gtk-dark.css`, `assets`, ...) are symlinked into it, a real `settings.ini` found in the old symlink target is migrated in rather than discarded, and `settings.ini` itself — whether the user's or a stray one shipped by a theme — is never linked or deleted
- Fish: defer Alt+number history lookups until the key is pressed, avoiding repeated history scans during startup and allowing shortcuts to use entries added later
- Waybar: the bar's systemd unit now survives a prior crash loop (#2160). `run_waybar()` and `--watch` launch it via `systemd-run --unit=hyde-<session>-bar.service`, but without `--collect` a unit that lands in `failed` (e.g. `start-limit-hit`) keeps that name until it is manually `reset-failed` or garbage-collected later. The next `systemd-run` with the same name was then rejected ("Unit already exists"), so `hyde-shell reload` and `waybar --update` redeployed the CSS but the bar stayed down. `--collect` makes systemd free the name as soon as the unit fails, so the next launch recreates it cleanly
- Waybar: changing the layout, theme or wallpaper no longer crashes, freezes or hides the bar (#2184). `restart_waybar()` hot-reloaded Waybar with `systemctl --user kill -s SIGUSR2`, which signals every process in the bar's unit, not only Waybar, so module children (image loaders, scripts, even an AUR helper started from the updates module) were killed. Waybar's own reload also crashed now and then and leaked memory on every reload, and a bar started a moment earlier by an overlapping switch was killed by the signal (`status=12/USR2`). One or two fast layout switches were enough to trigger it, and a few crashes in a row hit systemd's start limit, leaving no bar. With systemd the unit is now restarted (after `reset-failed`, so fast switching can't hit the start limit), falling back to a fresh launch if the unit is gone. Without systemd the SIGUSR2 reload is unchanged. `--set`, `--next`, `--prev`, `--select-layout` and a theme's layout preset also refreshed and reloaded the bar twice per switch: the second round of file writes landed while Waybar was still reading the first, so it read an empty `config.jsonc`/`includes.json` (`Error parsing JSON: Line 1, Column 1`) and exited. They now refresh and restart it once. Waybar's `config.jsonc`, `style.css`, `includes.json` and generated CSS files are now written to a temp file and renamed into place, so Waybar never reads a half-written file
- Submodules: `.gitmodules` tracked `language-packs` on a `master` branch that `HyDE-Project/language-packs` does not have (its only branch is `main`), so `git submodule update --remote language-packs` found nothing to follow. It now tracks `main`
- SDDM: the bundled Candy and Corners greeter themes show date and time in the system locale. Both hardcoded an English 12h format in `theme.conf` (`hh:mm A`), so a 24h locale still read `05:05 PM` on the login screen. The formats are blank now (fixed in HyDE-Project/sddm-themes#4, the archives in `Source/arcs/` are refreshed to match), and Corners' `DateTimePanel.qml` falls back to Qt's locale-aware short time and long date, since Qt renders a blank format as an empty string. `install_pst.sh` extracts the selected theme when SDDM is installed and `/etc/sddm.conf.d/backup_the_hyde_project.conf` does not exist yet, or when `HYDE_INSTALL_SDDM=true` is set; an already configured system keeps its old theme config until then
- Notifications: swaync loads `~/.config/swaync/user-style.css` again. The `@import` for it in the shipped `style.css` was missing its closing `;`, so GTK dropped the rule as an unterminated block and custom swaync styles were silently ignored
- Notifications: with wallbash off (theme mode), the swaync popup and control center border now use the theme's own window border colour. No theme ships a swaync theme file, so the border was always taken from the wallpaper's colours, which clashes with the theme where the two differ (Gruvbox Retro showed a rust orange border next to its teal windows)
- Keybinds: accepting a keybind hint now replays that binding's original action for `__lua`, `HL.Dispatcher(...)` and Lua-function labels. Application Finder and window/workspace actions work on Hyprland 0.57, launch rules are preserved, and bindings sharing a combination across press/release or submaps stay distinct. Stale or removed bindings cannot replay another action. Mouse drag/resize bindings still require a drag and are not replayed from the menu.
- Theme: `theme.switch.sh` no longer `eval`s hyq's `--export env` output when it reads a theme's `hypr.theme` and the state `hyprland.conf`. That output does not escape `$(...)`, backticks or quotes, so a downloaded theme could run commands whenever it was applied (same class as the `color/hypr.sh` fix in #2147). The values are read one by one and assigned as data. Side effects: the cursor and font sizes of a theme are now actually read (the `[int]` query failed on `$VAR = 24` variables, leaving them empty), and `FONT_STYLE` is no longer set to `_STYLE` by a prefix match on `$FONT`. Size values that are not plain integers are ignored, since they are spliced into `sed` commands and config files
- Theme: a `[hyprland] gtk_theme` (or icon, cursor, font, ...) override in `config.toml` now reaches gsettings too (#2132). `color/hypr.sh` read only the theme's own `hypr.theme` for the Lua ui state that `color/dconf.lua` writes into gsettings on every wallbash run, so the override changed the GTK4 symlink but GTK3 apps that follow gsettings (Firefox, blueman) stayed on the theme's GTK theme. It now applies the state `hyprland.conf` on top of the theme, like `theme.switch.sh`. It also no longer `eval`s hyq's `--export env` output, which does not escape `$(...)`, backticks or quotes: a downloaded theme's `hypr.theme` (or a `config.toml` value) could run commands whenever the wallbash colors were applied; the values are now read one by one and assigned as data, sizes included (an `[int]` query failed on `$VAR = 24` variables). Sizes must be plain integers: they are written unquoted into the Lua ui state, and a theme value like `1, os.execute(...)` would have ended up there as code (also via the older raw-text fallback)
- Scripts: the scripts that source `hyde-shell` locate it with `command -v` instead of `which` (review on #2120). `which` isn't POSIX and isn't installed everywhere; without it caffeine, hyprlock, hyprsunset, mpvpaper and the wallbash cava/code/dunst scripts failed with "hyde-shell not found" although hyde-shell was there
- Docs: the Waybar includes README no longer says JSONC files in `waybar/includes/` are added to `includes.json` (#2138). Only the modules directories are; the README now points custom modules to `waybar/modules/` and custom CSS to `user-style.css`
- Waybar: Caffeine mode no longer turns itself off when switching Waybar layouts or themes (follow-up to #2117). A reload sends SIGUSR2 to every process in Waybar's cgroup (`systemctl --user kill` on its unit), and the `systemd-inhibit` process started by `caffeine.sh` was still in that cgroup. It now runs in its own transient scope when the systemd user manager is reachable, so neither a reload nor stopping or restarting the Waybar unit kills it; it also gets its own session, out of the on-click's process group
- Docs: the config schema quoted commands that didn't do what they said. `'hyde-shell hyprlock select'` locked the screen, since hyprlock.sh ignores the positional `select`; it is now `'hyde-shell hyprlock --select'`. `'animation.sh select'` and `'cava.sh …'` named scripts that no longer exist and now read `'hyde-shell animations --select'` and `'hyde-shell cava …'`
- Gestures: the shipped `libinput-gestures.conf` works again. Every gesture was broken: HyDE scripts were called by filename (`volumecontrol.sh`, `cliphist.sh`, ...) although they are no longer in `PATH`, `hyprctl dispatch exec ...` is rejected by Hyprland's Lua config, and libinput-gestures runs commands without a shell, so `pkill rofi || ...` and trailing `# comments` were passed as arguments. The clipboard gesture also passed `c` instead of `-c`, which would have opened the main clipboard menu instead of the history
- Keybinds: the previous-wallpaper keybind (`SUPER+ALT+Left`) passes `--previous` to `wallpaper.sh` instead of `--prev`. `--prev` only worked because getopt accepts an unambiguous prefix of a long option, and would have broken as soon as another option starting with "prev" was added
- Waybar: several right-click menu entries did nothing because the menu item id and its `menu-actions` key didn't match, which Waybar ignores silently: HyDE menu "Previous Layout" (`waybar-layout-prev` vs `waybar-layout-previous`), dunst "Close" (`close` vs `close-all`) and the `custom/clipboard` "Delete" entry (`delete-history` vs `delete`). The macOS preset's HyDE menu was also missing the actions for Layouts, Lockscreen and all Hyprsunset entries
- Waybar: fixed module click actions that silently did the wrong thing or nothing. `custom/wallchange` changed the wallpaper without `--global`, so it skipped the theme cache and wallbash colours that the keybinds and the HyDE menu apply; it now runs `wallpaper.sh --global` through `hyde-shell app -t scope --` like the HyDE menu, since the colour reload signals Waybar's whole cgroup (#2024). `custom/cliphist` "Manage Favorites" opened the main clipboard menu instead. `custom/cava`'s on-click had an unclosed quote and failed. `custom/swaync`'s running check (`1>2 /dev/null`) always passed and wrote to a file named `2`. `custom/gpuinfo#nvidia` called `hyde-shell app` without `--`, which runs nothing without systemd
- Lockscreen: `hyde-shell lockscreen --select` (the Waybar HyDE menu's "Lockscreen" entry) no longer locks the screen when the configured lockscreen has no layout selector. `--select` was passed on to the lockscreen itself, which only hyprlock's wrapper understood; it now hands over to a wrapper that declares `--select` through argparse.sh, as hyprlock's does, and otherwise reports that there is none
- Waybar: Caffeine mode no longer turns itself off when switching Waybar layouts or themes (follow-up to #2117). Waybar kills the process groups of on-click commands when a SIGUSR2 hot-reload destroys its modules, and the `systemd-inhibit` process started by `caffeine.sh` was still in that group. It now runs in its own session and, when the systemd user manager is reachable, in its own scope, so stopping or restarting the Waybar unit no longer kills it either
- Battery Notification: use synchronous as replace id is not respected  by other daemons and remove some trash code paddings.
- Waybar: `hyde-shell waybar --next`/`--prev` (`SUPER+ALT+Up/Down`) no longer crashes with "ValueError: '…/layouts/backup/…' is not in list" (#2133). Layout backups live in `layouts/backup/` inside a layout directory and were picked up as layouts; since `backup/…` sorts before most names, the fallback that takes the first layout or matches `config.jsonc` by hash could settle on a backup. Backups are no longer treated as layouts, cycling starts from the first or last layout when a backup applied from the backup menu is the current one, a missing state file no longer crashes it, and a home under a directory named `backup` no longer turns every layout into a backup
- Waybar: `waybar.py` searches `/usr/local/share/waybar` and `/usr/share/waybar` for system-wide layouts, modules and includes. The entries lacked their leading `/`, so they resolved against the current directory: system-wide files were never found, and a `usr/share/waybar` tree in the directory it ran from was read instead
- Installer: `install.sh -r` replaces Hyprland's own generated example `hyprland.lua` with HyDE's template (#2132). Hyprland writes that file when it starts with no config, e.g. after an install that failed before deploying; HyDE deploys `hyprland.lua` only when it is absent and the v26.8.1 migration merely prepended its loader, so the example kept loading on top of HyDE, resetting border colors and animations on every theme and binding `XF86AudioMute` a second time, which made the mute key toggle twice. Only a byte-for-byte untouched example (Hyprland's header plus the example the installed Hyprland ships at `<prefix>/share/hypr/hyprland.lua`, optionally behind the v26.8.1 loader) is replaced, atomically, so an interrupted or failed deploy never leaves the user without a `hyprland.lua`; a copy is kept in `~/.local/state/hyde/backup/hyprland-autogenerated/`; an edited one, or one generated by another Hyprland release, stays in place with a warning
- Installer: `theme.switch.sh` no longer fails with "HyDE: command not found" during `install.sh -r` by sourcing `globalcontrol.sh` directly when `hyde-shell init` is unavailable
- Dependencies: removed unreliable version constraint `hyprquery>=0.6.8.r11`. Advise users to update `yay -Sy hyprquery`.
- Wallpaper: `theme.switch.sh` no longer hangs forever when the awww/swww daemon is running but unresponsive. The daemon health-check (`<backend> query`, and `<backend> restore` after a restart) ran as a plain foreground call with no bound, unlike the apply command it precedes; a stalled daemon left it blocking indefinitely. It is now wrapped in `timeout`, the same treatment the apply command already had.
- Waybar: switching layouts, themes or wallpapers no longer crashes, freezes or hides the bar (#2184). `restart_waybar()`'s SIGUSR2 hot-reload used `systemctl --user kill` without `--kill-who`, which defaults to `all` and signals every process in the unit's cgroup, not just Waybar; module helpers that don't handle SIGUSR2 (`bwrap`, image loaders, module scripts) were killed along with the reload. It now targets `--kill-who=main`.
- Wallbash: text can no longer get lost against its own background on some wallpapers (#2185). `wallbash.sh`'s `dcol_txt*` generation used a raw gray-mean brightness check with no safety margin to decide the text color's direction, with no verification that the result was actually legible; on a mid-luminance wallpaper the check could land on a hue-tinted text color that was still close in luminance to its background (GTK apps, among others). `dcol_txt*` is now verified against a real WCAG contrast ratio and, if it falls short of AA (4.5:1), blended toward whichever of pure black/white contrasts better. Separately, `kitty.dcol`'s ANSI black/white slots (`color0/7/8/15`) no longer pull from the per-wallpaper accent curve, which has no contrast guarantee at all; terminal UIs that assume those slots are near-black/near-white (`nmtui`, and other `newt`-based dialogs) stopped being legible when a curve point landed close in luminance to the slot it was meant to contrast against. They now use a dedicated black/white pair verified to clear WCAG AAA (7:1) against each other. `color.set.sh` falls back to the old `dcol_1xa1`/`dcol_4xa9` values when it substitutes a `.dcol` that predates this fix (a cached per-wallpaper file, or a static theme's `theme.dcol`), so those keep their previous (unfixed) look instead of an unresolved placeholder breaking `kitty.conf`; they get the new, verified pair once the colors are regenerated.
  - Known limitation: this does not cover every screenshot in #2185. Chromium-based browsers render their own address-bar suggestion text with an internal color algorithm, not through the GTK named colors this fix touches, so a low-contrast label there is Chromium's own rendering decision, outside wallbash's reach.

### Fixed
- Waybar: honor an optional `$WAYBAR_LAYOUT` in `hypr.theme` during color/theme updates, selecting the layout and matching stylesheet temporarily. Restore the previous layout and independently selected CSS when leaving themes with a preset, preserving them across repeated updates and preset-to-preset switches. Fix theme setting lookup for names containing spaces such as `Mac OS`.
- Waybar: repair the macOS preset, remove its blocking wallpaper decoder, use an accessible semantic palette, and restore spacing between HyDE menu icons and labels
- Hyprland: prevent window borders from being clipped when snapping to monitor edges in 0-gap workflows
- Hyprland: windows that cannot join a group, such as pyprland's dropdown terminal, get the same border colors as every other window; `general.col.nogroup_border` and `nogroup_border_active` were never set, so those windows kept Hyprland's magenta and yellow defaults whatever the theme or wallbash mode
- Hyprland: the dropdown terminal (`SUPER + ALT + T`) no longer reappears and fades out after sliding off-screen when an animation preset is active; pyprland's `no_anim` rule for the `pypr_noanim` tag is registered at runtime and was lost on every config reload, so it is now declared in `window_rules.lua`
- Waybar, wlogout: fix logout button behavior
- Waybar: resolve visual collision between privacy and tray modules by adding margins
- Docs: fix broken HyDE wiki links across the main and translated `README` files
- Waybar: correct spacing and missing icons in window module
- Waybar: choosing a theme, or just a wallpaper within the current theme, from the HyDE menu, the theme module, the wallpaper widget or the macOS layout's menu no longer silently leaves the wallpaper and colour state unapplied; both paths write into `hypr/themes/colors.conf`, which triggers a Hyprland autoreload, whose reload hook sends `SIGUSR2` to the whole `hyde-Hyprland-bar.service` cgroup — killing the in-flight `theme.select.sh`/`theme.switch.sh`/`wallpaper.sh` process tree along with it. These menu actions now launch them via `hyde-shell app -t scope` so they run in their own cgroup instead of waybar's.
- Waybar: `gpuinfo` no longer floods stderr with an `awk` fatal error on every poll when a battery exposes a `power_now` attribute the firmware cannot actually read; the value is now read before it is used instead of being handed straight to `awk`
- Installer: a fresh install no longer aborts on a missing AUR helper before having the chance to install it
- Wallbash: resolve `integer expected` syntax error in `color.set.sh` when evaluating template failure state
- Waybar: `gpuinfo` no longer crashes with a division-by-zero error, leaks a plain-text banner into its JSON output on the first poll after a reboot or a `--reset`, or emits an invalid `"percentage":` with no value when no temperature sensor is available; all three used to break the module's parsing
- Python environment: `uv sync` now targets the HyDE-managed venv at `~/.local/state/hyde/python_env` instead of creating a project-local `.venv`; also forces `--link-mode copy` to avoid silent reflink failures on ext4 that left packages uninstalled
- Hypridle: use Lua DPMS dispatchers so idle screen-off and resume work with the Hyprland Lua config parser
- Theme import: `theme.import.py`'s fzf preview no longer crashes with an `AttributeError` when previewing a theme name that isn't in the cached gallery data
- Theme: `theme.switch.sh` now logs `hyq`'s own error output to `~/.cache/hyde/logs/theme.switch.sh.log` when it fails to dump `hypr.theme` to Lua, instead of discarding it; the generic "could not dump hypr.theme" message previously left no way to tell why, and this runtime script has no log file at all otherwise since it never goes through install.sh's `HYDE_LOG` (#2098)

## v26.08.21

### Added
- Hyprland: automatically load `monitors.lua`. `nwg-displays` now works without requiring manual imports, while still allowing users to override them in `hyprland.lua`.
- Docs: `MIGRATION-LUA.md`, a transition guide for upgrading from the hyprlang configuration — what moved where, the silent failures and their causes, and the files the upgrade leaves behind
- swaync: notification popup padding, control center margin, and corner rounding follow the active theme's `general:gaps_out` and `decoration:rounding`

### Removed
- Hyprland: dropped the legacy hyprlang dot, the files it deployed no longer exist

### Fixed
- Waybar: resolved an issue in the memory module where state-specific formats overrode `format-alt` when memory usage exceeded 30%.
- Waybar: enforced decimal rounding for values in the memory module
- Hyprland: restored missing background blur on UI layers (Waybar, Rofi, etc.)
- Core: `keyboardswitch.sh` triggers correct language notification; layout switch targets current device instead of cycling all devices, eliminating the IPC race condition and preventing multiple input devices from desyncing
- Rofi selector: the launcher grid is sized from the display again when the focused-monitor query comes back empty, instead of collapsing to a single column; the width had no fallback while the other two selectors both default to 1920
- Waybar: the theme picker opens again from the theme module, the HyDE menu and the macOS layout's menu; all three called `themeselect`, which the v26.7.4 migration renamed to `theme.select`
- Hyprlock: the lock screen comes up with its layout again instead of a black screen; the directory holding the shipped layouts was left behind by the move to the dot metafiles, so the selector listed nothing, `$LAYOUT_PATH` pointed at a file that was never deployed, and wallbash skipped the template rather than create the directory
- Hyprland: the shader selector offers the shipped shaders again, and the colors wallbash writes for the lock screen have somewhere to land; both directories stopped being deployed when the installer moved off the restore list
- wlogout: the menu is drawn with the HyDE layouts, icons and styles again instead of the upstream defaults
- Notifications: an install brings a notification daemon again; `dunst` and the configuration it reads were left in a group the installer never loads, so nothing served notifications and every wallbash pass reported a missing directory for a dot that was never deployed
- Core: an install no longer leaves the whole core package set uninstalled because one name is missing from the Arch repositories; `wlogout` and `libinput-gestures` are asked of an AUR helper, which is where they live, instead of pacman, which installs a dependency block with a single command and aborts all of it on a name it cannot resolve
- Core: the dependency steps install the packages they were given again; the configs the installer writes at run time declared their group include at the document root, where deez does not read it, so both steps resolved an empty set, installed nothing but the machine-specific packages, and reported the packages verified
- Hyprland: rofi style selector keybind now correctly opens style menu instead of the default application launcher
- Hyprland: a session started without `HYPRLAND_CONFIG`, from a TTY or a display manager, no longer trips emergency mode with `module 'lua.hyde.path' not found`; the entry point resolves the modules shipped beside it from its own path
- Fish: `~/.local/bin` reaches `PATH` again, so `hyde-shell` and everything the keybinds call resolve in a fish session; the directory was handed to `fish_add_path` joined to the rest of `PATH` by colons, which is one path that exists nowhere and is dropped without a word
- Weather Applet: Avoid crashes from unknown weather codes or unavailable wttr.in responses.
- Core: an install no longer ends at the Lua step on a machine that cannot build `lgi`; the introspection headers it compiles against are declared as a dependency, and an optional rock that still fails is reported and skipped instead of taking the run down before any dotfile is deployed
- Hyprland: a session on a machine with a discrete NVIDIA GPU no longer comes up with a timed-out configuration; driver detection reads `/proc` and `/sys`, and the library directories are found by opening the candidate paths, so the budget Hyprland allows the whole configuration is no longer spent waiting on a subprocess
- Core: an install deploys the cursor dots again instead of aborting on an existing theme file; the locked `deez-dots` revision predated the extraction fix, so every install kept running the defect the fix had already closed
- Core: Pyprland commands keep their arguments when `nc`, `socat`, and `ncat` are unavailable, so commands such as `hyde-shell pypr toggle console` work through the CLI fallback again
- Hyprland: a session started without `XDG_CONFIG_HOME`, such as one launched from a TTY, no longer dies with a Lua error before the first window; the unset variable is treated as unset instead of being pasted into a path
- Hyprland: a home directory containing an apostrophe no longer makes the session load its libraries from the system directory instead of the user's own, and an empty `XDG_RUNTIME_DIR` reads as unset rather than resolving against the working directory
- Waybar: the theme module and the HyDE menu call `theme.switch` again; `themeswitch` was removed and the calls failed outright
- Dolphin: the "Set As Wallpaper" service menu switches the theme again
- Fish: `HYPRLAND_CONFIG` points at the deployed `hypr/hyde.lua` instead of a config the Lua release deleted, so a session started outside uwsm no longer comes up without a config
- Hyprland: the config editor offers the user's `hypr/hyprland.lua` instead of four files nothing reads, which it used to create empty on save
- System monitor: a console monitor no longer launches with no terminal attached, and `[sysmonitor] terminal` is a real setting
- Docs: the keybinding reference describes the Lua configuration instead of the removed `userprefs.conf`, documents binds that were missing from it, corrects four descriptions that no longer matched the code, and explains why an override needs the original bind's flags
- Docs: the shipped `hypr/hyprland.lua` stub shows a working bind instead of pointing at a wiki that does not exist
- Docs: the keybinding links in the German, Arabic, French, Dutch and Turkish readmes resolve again
- Core: every migration that has not been applied yet now runs in version order and is recorded, instead of only the newest one running and retiring the rest unseen
- Core: app launchers no longer show a false error when an unrelated `DEBUG` variable contains a non-boolean value such as `release`
- Desktop: the generated battery notification startup command now launches `batterynotify.lua` instead of the removed shell implementation
- Hyprland: Lua keybinds again match the documented shortcuts for window management, screenshots, wallpapers, Waybar, selectors, workspaces and the scratchpad
- Screenshot: area capture now uses the fixed upstream Grimblast selector instead of prompting for the region twice; the dot carried no version of its own, so existing installs kept resolving to the default and never re-synced
- Screenshot: Satty defaults to the compatible GTK GL renderer when no explicit `GSK_RENDERER` is configured
- Screenshot: the "print all monitors" keybind now invokes a full-output capture instead of capturing only the focused monitor
- Waybar `hyprland/workspaces` module adapted to use lua dispatchers
- Hyprland: `Super + Ctrl + arrows` no longer changes the group and the workspace at the same time.
  Group navigation uses `Super + Ctrl + H/L`
- Hyprland: the right Control key no longer hides Waybar on its own. Hiding moved to `Super + Ctrl + B`
- Hyprland: workspaces 11-20 on the numpad respond again
- OCR: the language list in the result notification is no longer split across arguments
- Wallpaper: the duplicate check in the kon backend compares against the whole hash list again
- Repo: dropped two stray gitlinks that made `git submodule` fail on a fresh clone
- Waydeeper: drop unsupported `--inpaint` option and inpaint model, use `--3d` instead
- swaync: use themes from the `.local/share/wallbash` template instead of a stale copy that permanently shadowed it
- swaync: an install deploys `~/.config/swaync` again; its dot lived only in `notification-daemon.toml`, a group nothing includes, so nothing ever reached it

## v26.7.4 | 4th Week of July 2026 Release

**Alright** Looks like hyprland 0.56.1 warns user to use lua so here you go!

Run `install.sh -r` to update.

Please report and try to fix any bugs. Thank you!
Life is tight as of the moment. Any help will do. 💓


### Added
- GTK: hyde will have our own dconf db called 'hyde_hyprland'. That means dconf settings are isolated for HyDE Hyprland ONLY
- Hyprland: Added 'hyde-shell layouts --select' to select hyprland layouts from default or custom layouts.
  Add your custom layout modifications to '~/.config/hypr/lua/layouts/custom.lua'


### Changed

- Hyprland: Use lua for all its config
- Hyprland: Deprecate old hyprlang configs
- Core: Added lua and luarocks dependencies
- Core: Convert some script to lua
- Hyprland: Removed '[hyprland-start]'. Use 'desktop.start' instead.
- Desktop: Added 'desktop.start' to handle startup commands.
- Core: Some config changes in '~/.config/hyde/config.toml', Please see the schema for more info.
- Hyprland: Drop of hyprlang support
- GTK: Have a separate 'DCONF_PROFILE' for GTK apps! For QT, twas always handled by qt6ct and should not
    mangle with QT. But KDE apps uses ~/.config/kdeglobals which might break KDE apps for multi DE. (No fix for now)


### Fixed
- Fix cantarell font
- Some minor bugs

## v26.4.5 | End of April Release

### Changed
- Pyprland: Upgraded to v3.3.1
- Hypr: removed 'hypr.altab.py' as it is too slow and and use 'hypr.altab.lua' instead. Test using 'hyde-shell altab' to see if it works!

### Added
- Core: Use 'rsync' for file copy operations. Only recommended if users already have 'rsync' installed.
- Package Manager: Added --no-confirm flag to 'hyde-shell pm.py' commands.
- Lua: Added 'hyde-shell luainit' to initialize the Lua runtime. It is slow and should be optional for now.
- Python: 'hyde-shell pyinit' will now sync like pip to preserve user packages.

## v26.4.3 | 3rd week of April 2026 Release!

### Changed

- Wallpaper: Pt. 1 of multi theming backend.
- Hyprland: Remove 'hyde.conf' as it is too brittle. Use 'hyprland.conf' instead!
- Window: Moved 'windowpin' to 'window.pin'. For consistency.
- pyutils: Kinda clean up libnotify wrapper.
- Updated app2unit. https://github.com/Vladimir-csp/app2unit/blob/87dd9cd14e020b199256854c84f31b62680d1b21/app2unit
- Changed Shader main manu into 'Eye Care' and sub menus will have Temperature, Gamma and the Shaders Selector.
- Waybar: waybar now uses systemd run instead of app2unit to handle env properly.
- Updated the hyde-config binary
- Python-env: Deprecate pip and use uv instead.
- Hypr: Removed '~/.config/hypr/hyde.conf' as it is not being used or a long time now. Please use the 'config.toml' instead
- hyprlock: Added options under [hyprlock]: hide_cursor,ignore_empty_input,immediate_render,text_trim,fractional_scaling,screencopy_mode,fail_timeout. See https://wiki.hypr.land/Hypr-Ecosystem/hyprlock/
- Core: Removed hyq binary .Please install it using your own package-manager. 'yay -Sy hyprquery'

### Added
- Window: added 'hyde-shell window.mute' to toggle window audio. This is a python implementation for 'wl-togglesink'
- Windowrules: add opacity rule and floating rules for Blender to disable transparency, float render window, and set render window size to 50% of monitor
- l10n: Added a bash POC for localization. Python already has built in support for localization. This is just a POC for bash scripts. It is not yet fully implemented and is not yet available for all scripts. So we can share language packs. Please open a discussion if you are interested in helping with localization. (keeping this here just to see who really cared lol.)
- hyprsunset: Added identity param to be used temp
- Waybar: Added Eyecare menu
- Session: *Experimental* feature which might be helpful as session restore in wayland is being worked on. 'hyde-shell session --help' to learn more!
- Hyprland: *Experimental* Added an Alt-tab like feature that behaves like a browser. It is slow so I might port it to go.
- Wallpaper: [waydeeper](https://github.com/EdenQwQ/waydeeper) can be used as wallpaper backend. To use it, waydeeper should be installed manually.
- Lua: ****Experimental** Lua support. Please open a discussion if you are interested in helping with Lua support. Uses hererocks to install lua.

### Fixed
- Weather: Fix [#1664](https://github.com/HyDE-Project/HyDE/issues/1664)
- Waybar: Fix some errors on env.


## v26.1.2


### Fixed

- Waybar: visual fixes for menus, tooltips and tray (borders, radii, checkbox/radio shapes)
- Broken venvs are now auto-rebuilt when installing a dependency

### Changed

- Waybar: improved menus and popups; added fade animation and theme color support (#1542, #1549)
- Font: avoid forcing font hinting to "full"; prefer system default (commits 7ceff6a, bf7cee2)
- Misc: removed stray "hyprquery" binary (af551c6) and branch sync/merges (dev → rc, docs-ptbr)
- Docs: Portuguese translations for documentation and keybinds (#1543)
- Cpuinfo: colors are now available as css class instead hardcoding in scripts.
- Gpuinfo: colors are now available as css class instead hardcoding in scripts.


## v25.12.4

### Fixed

- Game launcher: steamdeck holograph
- Formatting using
- Hyprland 0.53 Syntax Revamp
- Some old hyprdots theme parsing.

### Added

- Wallpaper: Added wallpaper '--multi-select' for multiple --outputs. Useful for per monitor or lockscreen/display manager background.
- Wallpaper: Selector option to modify column count
- Theme: Selector option to modify thumbnail types and column count
- CLI: Added 'hyde-shell open' for apps with mimetypes
- Core: Clean up 'hyde-shell wallpaper' script
- Restore: Added option to trash the config to avoid conflicts
- Waybar: Added pavucontrol-qt in the module
- Rofi: Added search functionality to the game launcher menu.
- Cliphist: image-history #1360
- Cliphist: Rofi binds #1360
- Game launcher: lutris inspector py script now uses the lutris DB to get meta dat making it faster than using lutris CLI
- Game launcher: steam inspector py script is translated from fn_steam shell script.
- Game launcher: catalog backend will merge both lutris and steam with hints for duplicates
- Game launcher: "hyde-shell game launcher" now has --style and --backend args
- Python: added pyproject.toml for ruff formatter
- Shell: Added ".editorconfig" for shell scripts.
- Cliphist: Added OCR backend. Invoking "hyde-shell cliphist -scan-image" or 'Alt+V' on clipboard will extract the text of the latest image that exist in cliphist.
- Screenshot: Added QR code reading feature using 'zbar' package. No default hotkey is provided. Call it via 'hyde-shell screenshot sq'
- Weather Applet: Added automatic locale detection for temperature units (°C/°F), time formats (12h/24h), and wind speed (km/h/mph).
- Weather Applet: Implemented multi-language support based on system locale and added 'WEATHER_LANG' for manual overrides.
- Weather Applet: Added support for a user-defined configuration file at '~/.config/weather.env'.

### Changed

- NVIDIA: Updated driver database to separate legacy and modern GPU support. 'nvidia-open-dkms' now targets Turing (NV160) and newer, while 'nvidia-580xx-dkms' covers Maxwell (NV110) through Volta (NV140).
- QT: Move qtXct/colors.conf into qtXct/colors/wallbash.conf. This is how qtXct Settings parses color schemes the proper way.
- Core: Moved core "color" switch inside directory in lib path. Prepare to make '~/.local/lib/hyde' external only scripts and corresponding directories will be sourced or executed internally.
- Wallbash: Remove wallbash.qt as it is a simple cp command now in the qtct.dcol template
- UWSM: Start processes launched with app2unit.sh,rofi,'hyde-shell app' as services

### Migration

##### Hyprland v0.53.0

- Before updating HyDE, Please make sure your hyprland version is 0.53.0!
- After Updating HyDE please make sure to fix any syntax error in ~/.config/hypr/*

We are trying our best to fix any issues. So please try to your best to search for any duplicate issues and potential fixes!

Stay HyDErated!

##### NVIDIA Legacy Support

The driver selection/installation logic has been updated to align with Arch Linux recommendations.

- **Turing (NV160) and newer**: Now defaults to 'nvidia-open-dkms'.
- **Maxwell (NV110) to Volta (NV140)**: Now defaults to 'nvidia-580xx-dkms'.


**Existing Users**
- nv110-nv140 cards, please install 'nvidia-580xx-dkms' before updating your whole system or before rebooting. 'nvidia-open-dkms' could potentially borke your display. Goodluck!
- nv160 (Turing) and above see **Fallback**

**Fallback:**
Users with Turing or newer cards using 'nvidia-open-dkms' can fallback to 'nvidia-580xx-dkms' if they encounter issues, as the 580xx branch still supports these architectures.


- Read wiki https://wiki.archlinux.org/title/NVIDIA
- See common solutions https://github.com/HyDE-Project/HyDE/discussions/1477


## v25.10.1

### Fixed
- Hyprland: Fix errors when 'HYPRLAND_CONFIG' is not set yet
- Fish: Please Move you configs to '~/.config/fish/conf.d'

### Added

- QT6CT: Added explicit font configuration for QT6 Applications see [#1309](https://github.com/HyDE-Project/HyDE/issues/1309)
- QT5CT: Added explicit font configuration for QT5 Applications see [#1309](https://github.com/HyDE-Project/HyDE/issues/1309)
- GTK3: Added explicit font configuration for GTK3 Applications see [#1309](https://github.com/HyDE-Project/HyDE/issues/1309)

### Changed

- Audio volume control: use 'wpctl' instead of 'pamixer' for managing audio volume when PipeWire server is running.
- Fish: 'config.fish' is now user defined config
- Fish: 'confi.d/hyde.fish' is used for HyDE only stuff. To override this create a separate file or use 'config.fish'


### Migration

For fish shell users:
Please empty your '~/.config/fish/config.fish' and use it to modify fish configurations.

## v25.9.3

### Changed

- OCR: 'imagemagick' screenshot preprocessing tuned for better recognition results
- Docs: Improves release policy documentation by #1265

### Added

- Turkish documentation.
- No changes have been made to other codes.
- OCR: 'tesseract' now supports explicit language settings via 'hyde/config.toml':
    '''toml
    [screenshot.ocr]
    tesseract_languages = ["eng"]
    '''
    To use text recognition bind 'hyde-shell screenshot sc' to any hotkey.
- Hyprlock: Added hyprlock preview
- File chooser dialogs in Hyprland now open centered and floating instead of off-screen

### Fixed

- Hyprlock: fix hyprlock crashing by handling it as a systemd scope unit
- Hyprland: Backport Fix installation/update errors

## v25.9.1

This release delivers a new gesture syntax for hyprland v0.51.0. This is a breaking change for users of the previous gesture syntax. Please update HyDE before opening an issue.

For contributors, if you need to make the workspace animation vertical, example the 'vertical.conf' animation, please **explicitly** add the following line to file.


'''
gesture = 3, horizontal, unset # unsets the default horizontal gesture
gesture = 3, vertical, workspace
'''

### Changed

- Waybar: Make temperature background transparent
- hyde-shell: silent pyinit command
- Binds: Use 'hyde-shell logout' for cleaner session logout
- Gestures: Chase hyprland v0.51.0 gesture syntax

### Added
- pinch gesture to toggle tile and floating

## v25.8.3

### Fixed

- Typos,spelling and and cleanup
- Dunst: Fix dunst crashing when the font cannot handle unsupported characters -- Thanks to [#1131](https://github.com/HyDE-Project/HyDE/issues/1131)
- UWSM: Clean up the xdg freedesktop.org spec as uwsm handles it
- Wallpaper: fix #1136 as exporting arrays are not supported in bash
- Lockscreen: Fix zombie hyprlock

### Changed

- Core: Move wallbash to ~/.local/share/wallbash
- Wlogout: Add support for for uwsm
- Flatpak: make themes,icons as rw for flatpak --user
- Added multi-gpu message to nvidia.conf
- Logs now will have '\*.log' as extension
- Waybar: run as a systemd scope unit on startup
- Wallpaper: run as a systemd scope unit on startup

### Added

- hyde-shell: Add 'logout' command to handle with/out uwsm
- waybar: Add lighter temperature module (Needs manual setup)
- Add credits page
- waybar: Try to force initialization on restore (redundancy) might fix [#1160](https://github.com/HyDE-Project/HyDE/issues/1160)
- Added pyprland boilerplate, no configs for now
- Hyprland: Graciously handle some of the issues hyprland config issues for unknown SHELL
- Pyprland: Use nc or socat to communicate with pyprland instead of pure python
- Pyprland: Add boilerplate config for pyprland

## v25.8.1

Big CHANGE in HyDE! We are now using 'uwsm' for session management and app2unit for application management.

**PLEASE run install.sh again to upgrade and install missing dependencies and REBOOT!**

In SDDM, please choose 'Hyprland (UWSM Managed)' as your session. Or else you will handle the session yourself!

### Changed

- Hyprlock: Sourcing hyprlock/HyDE.conf as default theme
- Core: Improved theming script stack
- Removed 'xdg-config/hypr/hyde.conf' as it is too brittle. Use hyprland.conf instead!
- Moved all core hypr stuff to '~/.local/share/hypr'

### Added

- Core: Added 'app2unit.sh' as core script. This is a wrapper for the 'app' e.g. 'hyde-shell app mediaplayer.py' this runs the script as systemd scope. Using app2unit.sh as 'uwsm app' is slower.
- Core: Added 'xdg-terminal-exec' as core script. Added this in here because the upstream xdg-terminal-exec is not yet available officially.
- Development: Added 'Scripts/hydevm' for development. See its README.md for more info.
- Package: UWSM as dependency for HyDE.
- Core: app2unit.sh and xdg-terminal-exec as as static dependencies. These tools are not widely available and are not part of the core dependencies.
- The ~/.config/xdg-terminals.list file is now used to determine which terminal to use.
- Wallbash: Added spotify flatpak support
- Migration script implementation

### Fixed

- Waybar: Some fixes for modules
- Waybar: gpuinfo throws errors eg broken pipe
- Lib: Clean up variables that are using HYDE*, we will try to use the XDG\_* variables instead.
- Core: Fixed some issues with the theming script stack.

## v25.7.3

We use a dedicated Python environment to keep HyDE clean and dependency-free. Just run your scripts with 'hyde-shell'— this handles the environment for you.

Examples:
 'hyde-shell mediaplayer.py'
 'hyde-shell waybar'

### Added

- CHANGELOG.md to track notable changes.
- Features and fixes for mediaplayer. #865
- HyDE's python environment rebuild on installation
- PyGObject for the python environment
- Mediaplayer: Add support for generic MPRIS metadata
- Mediaplayer: RIght click menu for mediaplayer
- Mediaplayer: Scroll up/down to seek
- Waybar: Added a POC implementation of drawers in group modules
- Waybar: Made mpris comparable to custom/mediaplayer. Should be noted mpris is not very customizable.
- Waybar: Added generic gamemode module which detects if games are running in feral mode
- Waybar: 'hyde-shell waybar --select' now will ask for **layout and style** options.
- Core:Solid theming fallback

### Removed

- Waybar: Remove test layouts.

### Changed

- Launch Scripts using 'hyde-shell' instead of '$scrPath/'
- Hyprland: Remove dconf setting in Hyprland config and add a separate dconf stack on color setup. This removes some hiccups on hyprctl reload.
- Updated 'hyq' hyprquery v0.6.3r2
- Updated 'hydectl'

### Fixed

- Waybar: Avoid multi user process conflict
- Mediaplayer: crash when player is not playing.
- Waybar: QOL fixes.
- Rofi: Fallback scaling for some script to not rely with hyprland
