//! Read-only package update checker for HyDE's Waybar `custom/updates` module.
//!
//! The tool replaces the Python `system.update.py` + `pm.py` +
//! `package_managers/*.py` query path. It never installs, syncs, or upgrades
//! packages and never requires root.

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_MANAGER_TIMEOUT_MS: u64 = 3_000;
const DEFAULT_TOTAL_TIMEOUT_MS: u64 = 5_000;
const TEXT_ICON: &str = "\u{f0baf}"; // nf-md-package_variant_closed / 󰮯
const OK_ICON: &str = "\u{f058}"; // nf-fa-check_circle / 

#[derive(Debug, Clone, PartialEq, Eq)]
struct UpdateRecord {
    name: String,
    count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ManagerMeta {
    name: &'static str,
    priority: i32,
    conflicts: &'static [&'static str],
}

const MANAGERS: &[ManagerMeta] = &[
    ManagerMeta {
        name: "apt",
        priority: 10,
        conflicts: &[],
    },
    ManagerMeta {
        name: "dnf",
        priority: 10,
        conflicts: &[],
    },
    ManagerMeta {
        name: "pacman",
        priority: 10,
        conflicts: &["paru", "paru-bin", "yay", "yay-bin"],
    },
    ManagerMeta {
        name: "zypper",
        priority: 10,
        conflicts: &[],
    },
    ManagerMeta {
        name: "paru",
        priority: 20,
        conflicts: &["yay", "yay-bin"],
    },
    ManagerMeta {
        name: "yay",
        priority: 20,
        conflicts: &["paru", "paru-bin"],
    },
    ManagerMeta {
        name: "flatpak",
        priority: 30,
        conflicts: &[],
    },
];

#[derive(Debug)]
struct CmdOutput {
    stdout: String,
    timed_out: bool,
}

#[derive(Debug)]
enum RunError {
    Spawn(String),
    Io(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Spawn(msg) | RunError::Io(msg) => f.write_str(msg),
        }
    }
}

fn executable_in_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Mirrors `pm.py::list_available_managers()` ordering and conflict handling:
/// managers are sorted by (priority, name), then grouped by priority, and a
/// manager is skipped when an earlier manager in the same priority group lists
/// it as a conflict.
fn resolve_managers(installed: &[&str]) -> Vec<String> {
    let mut managers: Vec<ManagerMeta> = MANAGERS
        .iter()
        .copied()
        .filter(|meta| installed.contains(&meta.name))
        .collect();
    managers.sort_by(|a, b| (a.priority, a.name).cmp(&(b.priority, b.name)));

    let mut selected: Vec<ManagerMeta> = Vec::new();
    let mut group: Vec<ManagerMeta> = Vec::new();
    let mut current_priority: Option<i32> = None;

    for meta in managers {
        if current_priority.is_none() || current_priority == Some(meta.priority) {
            group.push(meta);
            current_priority = Some(meta.priority);
        } else {
            selected.extend(resolve_conflicts_in_group(group));
            group = vec![meta];
            current_priority = Some(meta.priority);
        }
    }
    if !group.is_empty() {
        selected.extend(resolve_conflicts_in_group(group));
    }
    selected
        .into_iter()
        .map(|meta| meta.name.to_string())
        .collect()
}

fn resolve_conflicts_in_group(group: Vec<ManagerMeta>) -> Vec<ManagerMeta> {
    let mut selected: Vec<ManagerMeta> = Vec::new();
    for meta in group {
        let overridden = selected
            .iter()
            .any(|sel| sel.conflicts.contains(&meta.name));
        if !overridden {
            selected.push(meta);
        }
    }
    selected
}

fn list_available_managers() -> Vec<String> {
    let installed: Vec<&str> = MANAGERS
        .iter()
        .filter(|meta| executable_in_path(meta.name).is_some())
        .map(|meta| meta.name)
        .collect();
    resolve_managers(&installed)
}

fn env_timeout_ms(key: &str, default: u64) -> Duration {
    let ms = env::var(key)
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
        .unwrap_or(default);
    Duration::from_millis(ms)
}

fn run_command(args: &[&str], timeout: Duration) -> Result<CmdOutput, RunError> {
    if args.is_empty() {
        return Err(RunError::Spawn("empty command".to_string()));
    }
    let mut child = Command::new(args[0])
        .args(&args[1..])
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| RunError::Spawn(format!("could not start {}: {err}", args[0])))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || read_all(stdout_pipe));
    let stderr_handle = thread::spawn(move || read_all(stderr_pipe));

    let start = Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Io(format!(
                    "could not wait for {}: {err}",
                    args[0]
                )));
            }
        }
    }

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    if !stderr_bytes.is_empty() && timed_out {
        // Keep stderr visible for diagnostics without mixing it with stdout JSON.
        let _ = io::stderr().write_all(&stderr_bytes);
    }
    Ok(CmdOutput {
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        timed_out,
    })
}

fn read_all<R: Read>(pipe: Option<R>) -> Vec<u8> {
    let Some(mut pipe) = pipe else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    let _ = pipe.read_to_end(&mut buf);
    buf
}

fn count_non_empty_lines(output: &str) -> i64 {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count() as i64
}

fn count_flatpak_updates(output: &str) -> i64 {
    output
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with("Application"))
        .count() as i64
}

fn count_apt_updates(output: &str) -> i64 {
    output
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("Listing"))
        .count() as i64
}

fn count_dnf_updates(output: &str) -> i64 {
    let mut count = 0i64;
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("Last ") || line.starts_with("Obsoleting") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0].contains('.') {
            count += 1;
        }
    }
    count
}

fn count_zypper_updates(output: &str) -> i64 {
    output
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty()
                && !line.starts_with('#')
                && !line.starts_with("Loading")
                && !line.starts_with("Repository")
                && !line.starts_with("S |")
        })
        .count() as i64
}

fn command_for_count(name: &str) -> Option<Vec<&'static str>> {
    match name {
        // Read the already-synced local pacman database instead of invoking
        // checkupdates, which performs a network sync with a temporary DB.
        "pacman" => Some(vec!["pacman", "-Qu"]),
        "yay" => Some(vec!["yay", "-Qua"]),
        "paru" => Some(vec!["paru", "-Qua"]),
        // --cached avoids blocking on a remote metadata refresh.
        "flatpak" => Some(vec![
            "flatpak",
            "remote-ls",
            "--updates",
            "--cached",
            "--columns=application",
        ]),
        "apt" => Some(vec!["apt", "list", "--upgradeable"]),
        "dnf" => Some(vec!["dnf", "check-update", "-q"]),
        "zypper" => Some(vec!["zypper", "list-updates"]),
        _ => None,
    }
}

fn command_for_list_updates(name: &str) -> Option<Vec<&'static str>> {
    match name {
        "pacman" => Some(vec!["pacman", "-Qu"]),
        "yay" => Some(vec!["yay", "-Qua"]),
        "paru" => Some(vec!["paru", "-Qua"]),
        "flatpak" => Some(vec![
            "flatpak",
            "remote-ls",
            "--updates",
            "--cached",
            "--columns=application",
        ]),
        "apt" => Some(vec!["apt", "list", "--upgradeable"]),
        "dnf" => Some(vec!["dnf", "check-update"]),
        "zypper" => Some(vec!["zypper", "list-updates"]),
        _ => None,
    }
}

fn parse_count(name: &str, output: &str) -> i64 {
    match name {
        "flatpak" => count_flatpak_updates(output),
        "apt" => count_apt_updates(output),
        "dnf" => count_dnf_updates(output),
        "zypper" => count_zypper_updates(output),
        // pacman, yay, paru: non-empty lines. This also preserves the old
        // checkupdates/pacman -Qu behavior when pacman exits 1 with no updates.
        _ => count_non_empty_lines(output),
    }
}

fn count_updates_for_manager(name: &str, timeout: Duration) -> Result<i64, String> {
    let Some(args) = command_for_count(name) else {
        return Err(format!("unsupported package manager '{name}'"));
    };
    let output = run_command(&args, timeout).map_err(|err| err.to_string())?;
    if output.timed_out {
        return Err(format!("timed out after {} ms", timeout.as_millis()));
    }
    Ok(parse_count(name, &output.stdout).max(0))
}

fn collect_records() -> Vec<UpdateRecord> {
    collect_records_with_timeouts(
        env_timeout_ms("HYDE_UPDATE_MANAGER_TIMEOUT_MS", DEFAULT_MANAGER_TIMEOUT_MS),
        env_timeout_ms("HYDE_UPDATE_TOTAL_TIMEOUT_MS", DEFAULT_TOTAL_TIMEOUT_MS),
    )
}

fn collect_records_with_timeouts(
    manager_timeout: Duration,
    total_timeout: Duration,
) -> Vec<UpdateRecord> {
    let managers = list_available_managers();
    if managers.is_empty() {
        return Vec::new();
    }

    let start = Instant::now();
    let deadline = start + total_timeout;
    let worker_budget = manager_timeout.min(total_timeout);
    let (tx, rx) = mpsc::channel::<(usize, i64)>();

    let mut handles = Vec::with_capacity(managers.len());
    for (index, name) in managers.iter().cloned().enumerate() {
        let tx = tx.clone();
        handles.push(thread::spawn(move || {
            let count = match count_updates_for_manager(&name, worker_budget) {
                Ok(count) => count,
                Err(message) => {
                    eprintln!("[hyde-system-update] {name}: {message}");
                    0
                }
            };
            let _ = tx.send((index, count));
        }));
    }
    drop(tx);

    let mut counts = vec![0i64; managers.len()];
    let mut received = 0usize;
    while received < managers.len() {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout(deadline.saturating_duration_since(now)) {
            Ok((index, count)) => {
                counts[index] = count;
                received += 1;
            }
            Err(_) => break,
        }
    }
    if received < managers.len() {
        eprintln!(
            "[hyde-system-update] total timeout after {} ms; reporting unfinished managers as 0",
            total_timeout.as_millis()
        );
    }
    // Workers are bounded by worker_budget <= total_timeout and kill their
    // child before returning, so joining here cannot hang past the deadline.
    for handle in handles {
        let _ = handle.join();
    }

    managers
        .into_iter()
        .zip(counts)
        .map(|(name, count)| UpdateRecord {
            name,
            count: count.max(0),
        })
        .collect()
}

fn state_dir() -> PathBuf {
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    runtime.join("hyde")
}

fn update_info_path() -> PathBuf {
    state_dir().join("update_info.json")
}

fn store_records(records: &[UpdateRecord]) {
    let path = update_info_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut payload = String::from("{\"managers\": ");
    payload.push_str(&records_to_json_array(records));
    payload.push('}');
    if let Err(err) = fs::write(&path, payload) {
        eprintln!(
            "[hyde-system-update] could not write cache {}: {err}",
            path.display()
        );
    }
}

fn records_to_json_array(records: &[UpdateRecord]) -> String {
    let mut out = String::from("[");
    for (index, record) in records.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let name = json_string(&record.name);
        out.push_str(&format!(
            "{{\"name\": {name}, \"count\": {}}}",
            record.count.max(0)
        ));
    }
    out.push(']');
    out
}

fn read_records() -> Vec<UpdateRecord> {
    let path = update_info_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(items) = payload.get("managers").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for item in items {
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(count) = item.get("count").and_then(|v| v.as_i64()) else {
            continue;
        };
        records.push(UpdateRecord {
            name: name.to_string(),
            count: count.max(0),
        });
    }
    records
}

fn total_updates(records: &[UpdateRecord]) -> i64 {
    records.iter().map(|record| record.count).sum()
}

fn build_tooltip(records: &[UpdateRecord]) -> String {
    if records.is_empty() {
        return "No supported package managers found".to_string();
    }
    let total = total_updates(records);
    if total == 0 {
        return format!("{OK_ICON} Packages are up to date");
    }
    let mut lines = vec![format!("Updates {total}")];
    for record in records {
        lines.push(format!("{}: {}", record.name, record.count));
    }
    lines.join("\n")
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

fn status_json(records: &[UpdateRecord]) -> String {
    let total = total_updates(records);
    let text = if total == 0 {
        String::new()
    } else {
        format!("{TEXT_ICON} {total}")
    };
    let tooltip = build_tooltip(records);
    let class = if total == 0 { "up-to-date" } else { "updates" };
    format!(
        "{{\"text\": {}, \"tooltip\": {}, \"class\": {}}}",
        json_string(&text),
        json_string(&tooltip),
        json_string(class)
    )
}

fn refresh_waybar() {
    let _ = Command::new("pkill")
        .args(["-RTMIN+20", "waybar"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn status_mode() -> i32 {
    let records = collect_records();
    store_records(&records);
    println!("{}", status_json(&records));
    0
}

fn cached_records() -> Vec<UpdateRecord> {
    let records = read_records();
    if !records.is_empty() {
        return records;
    }
    let records = collect_records();
    store_records(&records);
    records
}

fn print_summary(records: &[UpdateRecord]) {
    println!("\x1b[1mSystem Update\x1b[0m");
    println!("{}", "=".repeat(60));
    println!("{:<16}{:>8}  State", "Manager", "Pending");
    println!("{}", "-".repeat(60));
    for record in records {
        let state = if record.count > 0 {
            "\x1b[1;33mpending\x1b[0m"
        } else {
            "\x1b[1;32mup to date\x1b[0m"
        };
        println!("{:<16}{:>8}  {state}", record.name, record.count);
    }
    println!("{}", "-".repeat(60));
    let total = total_updates(records);
    let total_state = if total > 0 {
        "\x1b[1;33mupdates pending\x1b[0m"
    } else {
        "\x1b[1;32mup to date\x1b[0m"
    };
    println!("{:<16}{:>8}  {total_state}", "Total", total);
}

fn show_previews(records: &[UpdateRecord]) {
    let pending: Vec<&UpdateRecord> = records.iter().filter(|r| r.count > 0).collect();
    if pending.is_empty() {
        println!("\n\x1b[1;32mSystem is already up to date.\x1b[0m");
        return;
    }
    println!("\n\x1b[1mPending Updates\x1b[0m");
    for record in pending {
        println!("\n{}", record.name);
        println!("{}", "~".repeat(60));
        let Some(args) = command_for_list_updates(&record.name) else {
            continue;
        };
        let timeout = env_timeout_ms("HYDE_UPDATE_MANAGER_TIMEOUT_MS", DEFAULT_MANAGER_TIMEOUT_MS);
        match run_command(&args, timeout) {
            Ok(output) if !output.timed_out => {
                print!("{}", output.stdout);
            }
            Ok(_) => println!("\x1b[1;31mCould not list updates: timed out\x1b[0m"),
            Err(err) => println!("\x1b[1;31mCould not list updates: {err}\x1b[0m"),
        }
    }
}

fn show_fastfetch() {
    if executable_in_path("hyde-shell").is_none() {
        return;
    }
    let _ = Command::new("hyde-shell")
        .arg("fastfetch")
        .stdin(Stdio::null())
        .status();
}

fn wait_for_enter() {
    print!("\nPress Enter to close...");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
}

/// Read-only interactive view. The update-checking tool intentionally does not
/// install or upgrade packages.
fn interactive(records: Option<Vec<UpdateRecord>>) -> i32 {
    let records = records.unwrap_or_else(|| {
        let cached = read_records();
        if cached.is_empty() {
            let collected = collect_records();
            store_records(&collected);
            collected
        } else {
            cached
        }
    });
    show_fastfetch();
    println!();
    print_summary(&records);
    show_previews(&records);
    println!("\n\x1b[1;33mRead-only update check\x1b[0m — use hyde-shell pm to apply updates.");
    wait_for_enter();
    0
}

fn launch_interactive(records: Vec<UpdateRecord>) -> i32 {
    store_records(&records);
    if let Ok(exe) = env::current_exe() {
        let status = Command::new("xdg-terminal-exec")
            .args([
                "--title=systemupdate",
                "--",
                exe.to_string_lossy().as_ref(),
                "interactive",
            ])
            .status();
        if status.is_ok() {
            return 0;
        }
    }
    if io::stdout().is_terminal() {
        return interactive(Some(records));
    }
    eprintln!("system_update: xdg-terminal-exec is not available");
    1
}

fn determine_pm(forced: Option<&str>) -> Result<String, String> {
    if let Some(name) = forced {
        if executable_in_path(name).is_none() {
            return Err(format!("required command '{name}' is not available"));
        }
        return Ok(name.to_string());
    }
    if let Ok(env_pm) = env::var("PM") {
        if !env_pm.is_empty() && executable_in_path(&env_pm).is_some() {
            return Ok(env_pm);
        }
    }
    list_available_managers()
        .into_iter()
        .next()
        .ok_or_else(|| "no supported package manager found".to_string())
}

fn pm_help(program: &str) {
    println!(
        "usage: {program} pm [--pm MANAGER] [--available] [--no-confirm] \
         {{which,count-updates,list-updates}}"
    );
}

fn pm_main(args: &[String]) -> i32 {
    let program = env::args()
        .next()
        .unwrap_or_else(|| "hyde-system-update".to_string());
    let mut force_pm: Option<String> = None;
    let mut available = false;
    let mut action: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                pm_help(&program);
                return 0;
            }
            "--no-confirm" => {}
            "--available" => available = true,
            "--pm" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("{program} pm: error: argument --pm: expected one argument");
                    return 2;
                }
                force_pm = Some(args[i].clone());
            }
            raw if raw.starts_with("--pm=") => {
                force_pm = Some(raw["--pm=".len()..].to_string());
            }
            raw if raw.starts_with('-') => {
                eprintln!("{program} pm: error: unrecognized arguments: {raw}");
                return 2;
            }
            raw => {
                if action.is_some() {
                    eprintln!("{program} pm: error: unrecognized arguments: {raw}");
                    return 2;
                }
                action = Some(raw.to_string());
            }
        }
        i += 1;
    }

    if available {
        for manager in list_available_managers() {
            println!("{manager}");
        }
        return 0;
    }

    let Some(action) = action else {
        eprintln!("{program} pm: error: the following arguments are required: action");
        return 2;
    };
    let normalized = match action.as_str() {
        "which" | "w" => "which",
        "count-updates" | "cu" => "count-updates",
        "list-updates" | "lu" => "list-updates",
        other => {
            eprintln!(
                "{program} pm: error: action '{other}' is not supported by the read-only update checker"
            );
            return 2;
        }
    };
    let manager = match determine_pm(force_pm.as_deref()) {
        Ok(manager) => manager,
        Err(message) => {
            eprintln!("pm: {message}");
            return 1;
        }
    };
    match normalized {
        "which" => {
            println!("{manager}");
            0
        }
        "count-updates" => {
            let timeout =
                env_timeout_ms("HYDE_UPDATE_MANAGER_TIMEOUT_MS", DEFAULT_MANAGER_TIMEOUT_MS);
            match count_updates_for_manager(&manager, timeout) {
                Ok(count) => {
                    println!("{}", count.max(0));
                    0
                }
                Err(message) => {
                    eprintln!("pm: {manager}: {message}");
                    1
                }
            }
        }
        "list-updates" => {
            let Some(cmd) = command_for_list_updates(&manager) else {
                eprintln!("pm: list-updates is not supported for package manager '{manager}'");
                return 1;
            };
            let timeout =
                env_timeout_ms("HYDE_UPDATE_MANAGER_TIMEOUT_MS", DEFAULT_MANAGER_TIMEOUT_MS);
            match run_command(&cmd, timeout) {
                Ok(output) if !output.timed_out => {
                    print!("{}", output.stdout);
                    0
                }
                Ok(_) => {
                    eprintln!("pm: {manager}: timed out");
                    1
                }
                Err(err) => {
                    eprintln!("pm: {manager}: {err}");
                    1
                }
            }
        }
        _ => 2,
    }
}

fn system_update_main(args: &[String]) -> i32 {
    // Tolerate the descriptive Waybar form `system.update every 86400s`.
    let normalized_args: Vec<&str> = if args.first().map(String::as_str) == Some("every") {
        Vec::new()
    } else {
        args.iter().map(String::as_str).collect()
    };
    let action = match normalized_args.as_slice() {
        [] => "status",
        ["status"] => "status",
        ["up"] => "up",
        ["interactive"] => "interactive",
        ["refresh-waybar"] => "refresh-waybar",
        other => {
            eprintln!(
                "system_update: error: unrecognized arguments: {}",
                other.join(" ")
            );
            return 2;
        }
    };
    match action {
        "refresh-waybar" => {
            refresh_waybar();
            0
        }
        "interactive" => interactive(None),
        "up" => launch_interactive(cached_records()),
        _ => status_mode(),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = if args.first().map(String::as_str) == Some("pm") {
        pm_main(&args[1..])
    } else {
        system_update_main(&args)
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_arch_managers_like_python() {
        assert_eq!(
            resolve_managers(&["pacman", "yay", "flatpak"]),
            vec!["pacman", "yay", "flatpak"]
        );
        assert_eq!(
            resolve_managers(&["pacman", "paru", "yay", "flatpak"]),
            vec!["pacman", "paru", "flatpak"]
        );
        assert_eq!(
            resolve_managers(&["apt", "flatpak", "dnf"]),
            vec!["apt", "dnf", "flatpak"]
        );
        assert_eq!(resolve_managers(&[]), Vec::<String>::new());
    }

    #[test]
    fn counts_pacman_yay_paru_lines() {
        let sample = "linux 6.1 -> 6.2\nvim 1 -> 2\n\n";
        assert_eq!(parse_count("pacman", sample), 2);
        assert_eq!(parse_count("yay", sample), 2);
        assert_eq!(parse_count("paru", sample), 2);
        assert_eq!(parse_count("pacman", ""), 0);
    }

    #[test]
    fn counts_flatpak_and_skips_header() {
        let sample = "Application\tVersion\norg.foo.Bar\t1.2\n\norg.baz.Qux\t2.0\n";
        assert_eq!(count_flatpak_updates(sample), 2);
        assert_eq!(count_flatpak_updates(""), 0);
    }

    #[test]
    fn counts_apt_dnf_zypper() {
        assert_eq!(
            count_apt_updates("Listing...\npkg/stable 1 amd64 [upgradable]\n\n"),
            1
        );
        assert_eq!(
            count_dnf_updates(
                "Last metadata expiration check: 0:01 ago\npkg.x86_64 1-1 -> 2-1 updates\nObsoleting Packages\nfoo\n"
            ),
            1
        );
        assert_eq!(
            count_zypper_updates(
                "Loading repository data...\nRepository 'main'\nS | Name | Summary\nv | vim | editor\n"
            ),
            1
        );
    }

    #[test]
    fn renders_python_compatible_json_contract() {
        let empty = status_json(&[]);
        assert_eq!(
            empty,
            "{\"text\": \"\", \"tooltip\": \"No supported package managers found\", \"class\": \"up-to-date\"}"
        );
        let up_to_date = status_json(&[UpdateRecord {
            name: "pacman".to_string(),
            count: 0,
        }]);
        assert_eq!(
            up_to_date,
            "{\"text\": \"\", \"tooltip\": \"\u{f058} Packages are up to date\", \"class\": \"up-to-date\"}"
        );
        let updates = status_json(&[
            UpdateRecord {
                name: "pacman".to_string(),
                count: 2,
            },
            UpdateRecord {
                name: "flatpak".to_string(),
                count: 1,
            },
        ]);
        assert_eq!(
            updates,
            "{\"text\": \"\u{f0baf} 3\", \"tooltip\": \"Updates 3\\npacman: 2\\nflatpak: 1\", \"class\": \"updates\"}"
        );
    }
}
