//! Update checker for HyDE's Waybar `custom/updates` module and Rust
//! replacement for the Python `system.update.py`, `pm.py`, `package_managers/*`
//! and shell `pm.sh` helpers.
//!
//! Status collection is read-only and never requires root. The interactive
//! `up` action and the `pm` subcommand can install, sync, and upgrade packages
//! through the configured manager; privileged commands use `sudo` with the
//! terminal inherited so it prompts for the user's password normally.

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

mod pm;

const DEFAULT_MANAGER_TIMEOUT_MS: u64 = 3_000;
const DEFAULT_TOTAL_TIMEOUT_MS: u64 = 5_000;
// Fresh (network) refresh runs in the background, so it can afford real
// sync time; the Waybar status path never waits for it when a cache exists.
const DEFAULT_FRESH_MANAGER_TIMEOUT_MS: u64 = 20_000;
const DEFAULT_FRESH_TOTAL_TIMEOUT_MS: u64 = 45_000;
// A cache older than this is revalidated in the background on status runs.
const DEFAULT_REFRESH_STALE_SECS: u64 = 3_600;
// A refresh lock older than this is treated as abandoned.
const REFRESH_LOCK_STALE_SECS: u64 = 600;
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
    stderr: String,
    exit_code: i32,
    timed_out: bool,
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

#[cfg(unix)]
fn terminate_process_group(child: &mut Child) {
    const SIGKILL: i32 = 9;
    let pgid = child.id() as i32;
    if pgid > 0 {
        // SAFETY: kill(2) takes two integer arguments and has no memory
        // safety preconditions. The child was started with process_group(0),
        // so its process group id equals its pid.
        unsafe {
            kill(-pgid, SIGKILL);
        }
    }
    let _ = child.kill();
}

#[cfg(not(unix))]
fn terminate_process_group(child: &mut Child) {
    let _ = child.kill();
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

enum PipeEvent {
    Data(bool, Vec<u8>),
    Eof(bool),
    Error(bool, String),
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
    run_command_with_locale(args, timeout, true)
}

fn run_command_preserving_locale(args: &[&str], timeout: Duration) -> Result<CmdOutput, RunError> {
    run_command_with_locale(args, timeout, false)
}

fn run_command_with_locale(
    args: &[&str],
    timeout: Duration,
    force_c_locale: bool,
) -> Result<CmdOutput, RunError> {
    if args.is_empty() {
        return Err(RunError::Spawn("empty command".to_string()));
    }
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    // Parsed/captured queries use the C locale for stable output; interactive
    // list/preview commands keep the user's locale (HyDE #2219).
    if force_c_locale {
        cmd.env("LANG", "C").env("LC_ALL", "C");
    }
    #[cfg(unix)]
    {
        // Isolate manager processes so a timeout can terminate descendants too.
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| RunError::Spawn(format!("could not start {}: {err}", args[0])))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let (pipe_tx, pipe_rx) = mpsc::channel::<PipeEvent>();
    spawn_pipe_reader(false, stdout_pipe, pipe_tx.clone());
    spawn_pipe_reader(true, stderr_pipe, pipe_tx);
    // Drop the last sender so the main thread sees disconnection if readers exit.

    let start = Instant::now();
    let mut timed_out = false;
    let mut exit_code = 1;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code().unwrap_or(1);
                break;
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    terminate_process_group(&mut child);
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(err) => {
                terminate_process_group(&mut child);
                let _ = child.wait();
                return Err(RunError::Io(format!(
                    "could not wait for {}: {err}",
                    args[0]
                )));
            }
        }
    }

    // A descendant that escaped the process group can hold the pipes open.
    // Drain whatever the readers already received within a short bound. Bytes
    // are streamed as they arrive, so a partial result is retained; if stdout
    // or stderr never reaches EOF on a non-timed-out run, treat the query as
    // failed rather than silently discarding output and reporting success.
    let drain_deadline = Instant::now() + Duration::from_millis(50);
    let mut stdout_bytes = Vec::new();
    let mut stderr_bytes = Vec::new();
    let mut got_stdout_eof = false;
    let mut got_stderr_eof = false;
    let mut read_error: Option<String> = None;
    while !(got_stdout_eof && got_stderr_eof) {
        let remaining = drain_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match pipe_rx.recv_timeout(remaining) {
            Ok(PipeEvent::Data(false, bytes)) => stdout_bytes.extend_from_slice(&bytes),
            Ok(PipeEvent::Data(true, bytes)) => stderr_bytes.extend_from_slice(&bytes),
            Ok(PipeEvent::Eof(false)) => got_stdout_eof = true,
            Ok(PipeEvent::Eof(true)) => got_stderr_eof = true,
            Ok(PipeEvent::Error(is_stderr, message)) => {
                if is_stderr {
                    got_stderr_eof = true;
                } else {
                    got_stdout_eof = true;
                }
                if read_error.is_none() {
                    read_error = Some(message);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if !timed_out {
        if !got_stdout_eof || !got_stderr_eof {
            return Err(RunError::Io(format!(
                "{} did not close its output streams",
                args[0]
            )));
        }
        if let Some(message) = read_error {
            return Err(RunError::Io(format!(
                "could not read output from {}: {message}",
                args[0]
            )));
        }
    }

    if !stderr_bytes.is_empty() && timed_out {
        // Keep stderr visible for diagnostics without mixing it with stdout JSON.
        let _ = io::stderr().write_all(&stderr_bytes);
    }
    Ok(CmdOutput {
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        exit_code,
        timed_out,
    })
}

fn spawn_pipe_reader<R: Read + Send + 'static>(
    is_stderr: bool,
    pipe: Option<R>,
    tx: mpsc::Sender<PipeEvent>,
) {
    thread::spawn(move || {
        let Some(mut pipe) = pipe else {
            let _ = tx.send(PipeEvent::Eof(is_stderr));
            return;
        };
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => {
                    let _ = tx.send(PipeEvent::Eof(is_stderr));
                    break;
                }
                Ok(n) => {
                    if tx
                        .send(PipeEvent::Data(is_stderr, buf[..n].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    let _ = tx.send(PipeEvent::Error(is_stderr, err.to_string()));
                    break;
                }
            }
        }
    });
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

/// Counting command for the fast local path (`fresh == false`) and for the
/// background revalidation (`fresh == true`). The local path reads already
/// synced databases only, so it can miss updates published since the last
/// sync; the fresh path performs the real sync (checkupdates' temporary DB,
/// Flatpak remote metadata) that restores the original freshness semantics.
fn command_for_count_mode(name: &str, fresh: bool) -> Option<Vec<&'static str>> {
    match name {
        "pacman" if fresh && executable_in_path("checkupdates").is_some() => {
            Some(vec!["checkupdates"])
        }
        "pacman" => Some(vec!["pacman", "-Qu"]),
        // -Qua queries the AUR live, so it is already fresh for AUR packages.
        "yay" => Some(vec!["yay", "-Qua"]),
        "paru" => Some(vec!["paru", "-Qua"]),
        "flatpak" if fresh => Some(vec![
            "flatpak",
            "remote-ls",
            "--updates",
            "--columns=application",
        ]),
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

fn count_exit_status_ok_mode(name: &str, code: i32, fresh: bool) -> bool {
    match name {
        // checkupdates exits 2 when no updates are available, 1 on error.
        "pacman" if fresh && executable_in_path("checkupdates").is_some() => {
            matches!(code, 0 | 2)
        }
        // pacman and AUR helpers exit 1 when the local database has no updates.
        "pacman" | "yay" | "paru" => matches!(code, 0 | 1),
        // dnf check-update exits 100 when updates are available.
        "dnf" => matches!(code, 0 | 100),
        // apt reports failures (for example lock/broken state) as exit 100;
        // flatpak and zypper also return 0 on success.
        _ => code == 0,
    }
}

fn count_updates_for_manager(name: &str, timeout: Duration) -> Result<i64, String> {
    count_updates_for_manager_mode(name, timeout, false)
}

fn count_updates_for_manager_mode(
    name: &str,
    timeout: Duration,
    fresh: bool,
) -> Result<i64, String> {
    let Some(args) = command_for_count_mode(name, fresh) else {
        return Err(format!("unsupported package manager '{name}'"));
    };
    let output = run_command(&args, timeout).map_err(|err| err.to_string())?;
    if output.timed_out {
        return Err(format!("timed out after {} ms", timeout.as_millis()));
    }
    if !count_exit_status_ok_mode(name, output.exit_code, fresh) {
        let detail = output.stderr.trim();
        if detail.is_empty() {
            return Err(format!(
                "query failed with exit status {}",
                output.exit_code
            ));
        }
        return Err(format!(
            "query failed with exit status {}: {detail}",
            output.exit_code
        ));
    }
    Ok(parse_count(name, &output.stdout).max(0))
}

fn collect_records() -> Vec<UpdateRecord> {
    collect_records_mode(false)
}

fn collect_records_fresh() -> Vec<UpdateRecord> {
    collect_records_mode(true)
}

fn collect_records_mode(fresh: bool) -> Vec<UpdateRecord> {
    if fresh {
        // Generic timeout variables are fallbacks for the fresh path:
        // a valid fresh-specific value wins, even when it is larger.
        collect_records_with_timeouts_mode(
            env_timeout_ms(
                "HYDE_UPDATE_FRESH_MANAGER_TIMEOUT_MS",
                env_timeout_ms(
                    "HYDE_UPDATE_MANAGER_TIMEOUT_MS",
                    DEFAULT_FRESH_MANAGER_TIMEOUT_MS,
                )
                .as_millis() as u64,
            ),
            env_timeout_ms(
                "HYDE_UPDATE_FRESH_TOTAL_TIMEOUT_MS",
                env_timeout_ms(
                    "HYDE_UPDATE_TOTAL_TIMEOUT_MS",
                    DEFAULT_FRESH_TOTAL_TIMEOUT_MS,
                )
                .as_millis() as u64,
            ),
            true,
        )
    } else {
        collect_records_with_timeouts_mode(
            env_timeout_ms("HYDE_UPDATE_MANAGER_TIMEOUT_MS", DEFAULT_MANAGER_TIMEOUT_MS),
            env_timeout_ms("HYDE_UPDATE_TOTAL_TIMEOUT_MS", DEFAULT_TOTAL_TIMEOUT_MS),
            false,
        )
    }
}

fn collect_records_with_timeouts_mode(
    manager_timeout: Duration,
    total_timeout: Duration,
    fresh: bool,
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
            let count = match count_updates_for_manager_mode(&name, worker_budget, fresh) {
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

/// Stores records from a fresh (network-syncing) collection: this is the
/// only path allowed to advance `updated_at`, the cache's freshness stamp.
fn store_records(records: &[UpdateRecord]) {
    store_records_at(records, Some(unix_now_secs()));
}

/// Stores records collected locally or copied from the cache without
/// renewing freshness: the previous `updated_at` (if any) is preserved, so
/// a local-only write can never make an expired cache look fresh and skip
/// the next background revalidation.
fn store_records_preserving_freshness(records: &[UpdateRecord]) {
    let previous = read_cache().and_then(|(_, updated_at)| updated_at);
    store_records_at(records, previous);
}

fn store_records_at(records: &[UpdateRecord], updated_at: Option<u64>) {
    let path = update_info_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut payload = String::from("{\"managers\": ");
    payload.push_str(&records_to_json_array(records));
    if let Some(updated_at) = updated_at {
        payload.push_str(&format!(", \"updated_at\": {updated_at}"));
    }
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

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn read_records() -> Vec<UpdateRecord> {
    read_cache().map(|(records, _)| records).unwrap_or_default()
}

/// Reads the cache with its write timestamp. `None` means no usable cache;
/// a cache written before timestamps existed yields `updated_at == None`
/// and is treated as stale so it gets revalidated once.
fn read_cache() -> Option<(Vec<UpdateRecord>, Option<u64>)> {
    let path = update_info_path();
    let raw = fs::read_to_string(&path).ok()?;
    let payload = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    let items = payload.get("managers").and_then(|v| v.as_array())?;
    let updated_at = payload.get("updated_at").and_then(|v| v.as_u64());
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
    Some((records, updated_at))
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

fn refresh_lock_path() -> PathBuf {
    state_dir().join("update_refresh.lock")
}

struct RefreshLock {
    path: PathBuf,
}

impl Drop for RefreshLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Single-flight guard for the background refresh: exactly one process
/// revalidates at a time, and a lock abandoned by a killed process is
/// reclaimed after REFRESH_LOCK_STALE_SECS.
fn acquire_refresh_lock() -> Option<RefreshLock> {
    let path = refresh_lock_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    for attempt in 0..2 {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                return Some(RefreshLock { path });
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && attempt == 0 => {
                let stale = fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= REFRESH_LOCK_STALE_SECS);
                if !stale {
                    return None;
                }
                let _ = fs::remove_file(&path);
            }
            Err(_) => return None,
        }
    }
    None
}

fn refresh_lock_held() -> bool {
    let path = refresh_lock_path();
    fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age.as_secs() < REFRESH_LOCK_STALE_SECS)
}

fn cache_is_stale(updated_at: Option<u64>) -> bool {
    let stale_secs = env::var("HYDE_UPDATE_REFRESH_STALE_SECS")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_REFRESH_STALE_SECS);
    cache_is_stale_within(updated_at, stale_secs)
}

fn cache_is_stale_within(updated_at: Option<u64>, stale_secs: u64) -> bool {
    match updated_at {
        Some(written) => unix_now_secs().saturating_sub(written) >= stale_secs,
        None => true,
    }
}

/// Spawns a detached `refresh-cache` run of this binary. The status path
/// has already printed the cached value, so Waybar never waits on network.
fn spawn_background_refresh() {
    if refresh_lock_held() {
        return;
    }
    let Ok(exe) = env::current_exe() else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("refresh-cache")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        // Own process group so closing Waybar/the terminal cannot kill it.
        cmd.process_group(0);
    }
    let _ = cmd.spawn();
}

fn refresh_cache_mode() -> i32 {
    let Some(_lock) = acquire_refresh_lock() else {
        return 0;
    };
    let records = collect_records_fresh();
    store_records(&records);
    refresh_waybar();
    0
}

fn status_mode() -> i32 {
    // Stale-while-revalidate: with a cache present, print it immediately
    // (it can be up to HYDE_UPDATE_REFRESH_STALE_SECS old, plus one refresh)
    // and revalidate in the background with real syncs; the refresh signals
    // Waybar (RTMIN+20) when fresh counts land. Without a cache there is
    // nothing stale to show, so collect once, fresh, under the fresh caps.
    let records = match read_cache() {
        // An empty manager list is not worth serving stale: a manager may
        // have been installed since, and collecting is cheap when none exist.
        Some((records, updated_at)) if !records.is_empty() => {
            if cache_is_stale(updated_at) {
                spawn_background_refresh();
            }
            records
        }
        _ => {
            let records = collect_records_fresh();
            store_records(&records);
            records
        }
    };
    let line = status_json(&records);
    if let Err(err) = writeln!(io::stdout(), "{line}") {
        if err.kind() != io::ErrorKind::BrokenPipe {
            eprintln!("[hyde-system-update] could not write status: {err}");
            return 1;
        }
    }
    0
}

fn cached_records() -> Vec<UpdateRecord> {
    let records = read_records();
    if !records.is_empty() {
        return records;
    }
    let records = collect_records();
    store_records_preserving_freshness(&records);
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
        match run_command_preserving_locale(&args, timeout) {
            Ok(output) if !output.timed_out => {
                if !output.stderr.is_empty() {
                    let _ = io::stderr().write_all(output.stderr.as_bytes());
                }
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

fn parse_yes_no(answer: &str, default_yes: bool) -> bool {
    let answer = answer.trim().to_lowercase();
    if answer.is_empty() {
        default_yes
    } else {
        matches!(answer.as_str(), "y" | "yes")
    }
}

fn prompt_yes_no(prompt: &str, default_yes: bool) -> bool {
    let default = if default_yes { "[Y/n]" } else { "[y/N]" };
    print!("\n{prompt} {default} ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    // EOF (closed stdin) or a read error must never confirm: only an actual
    // Enter keypress (a newline was read) may take the default.
    match io::stdin().read_line(&mut answer) {
        Ok(0) | Err(_) => return false,
        Ok(_) => {}
    }
    parse_yes_no(&answer, default_yes)
}

fn run_upgrades(records: &[UpdateRecord]) -> i32 {
    for record in records {
        if record.count == 0 {
            continue;
        }
        println!("\n\x1b[1mUpdating {}\x1b[0m", record.name);
        println!("{}", "~".repeat(60));
        // The terminal is inherited, so sudo/yay/paru prompt for the user's
        // password here when needed.
        match pm::upgrade(&record.name, false) {
            Ok(0) => {}
            Ok(code) => return code,
            Err(message) => {
                eprintln!("pm: {message}");
                return 1;
            }
        }
    }
    0
}

fn interactive(records: Option<Vec<UpdateRecord>>) -> i32 {
    let records = records.unwrap_or_else(|| {
        let cached = read_records();
        if cached.is_empty() {
            let collected = collect_records();
            store_records_preserving_freshness(&collected);
            collected
        } else {
            cached
        }
    });
    show_fastfetch();
    println!();
    print_summary(&records);
    show_previews(&records);

    let mut exit_code = 0;
    let had_updates = total_updates(&records) > 0;
    let mut did_attempt_upgrade = false;
    if had_updates {
        if prompt_yes_no("Apply updates now", true) {
            did_attempt_upgrade = true;
            exit_code = run_upgrades(&records);
        } else {
            println!("\n\x1b[1;33mSkipped updates.\x1b[0m");
        }
    }

    let final_records = if did_attempt_upgrade {
        let refreshed = collect_records();
        println!();
        print_summary(&refreshed);
        refreshed
    } else {
        collect_records()
    };

    // Persist the refreshed counts and signal Waybar before blocking on the
    // close prompt, so closing the terminal cannot leave a stale cache/badge.
    store_records_preserving_freshness(&final_records);
    refresh_waybar();

    wait_for_enter();

    // Keep the post-prompt refresh so changes made while the terminal stayed
    // open are still reflected when it closes.
    let after_enter = collect_records();
    store_records_preserving_freshness(&after_enter);
    refresh_waybar();
    exit_code
}

fn launch_interactive(records: Vec<UpdateRecord>) -> i32 {
    // These records came from the cache (or a local collection); storing
    // them must not renew the freshness stamp.
    store_records_preserving_freshness(&records);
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
        ["refresh-cache"] => "refresh-cache",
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
        "refresh-cache" => refresh_cache_mode(),
        "interactive" => interactive(None),
        "up" => launch_interactive(cached_records()),
        _ => status_mode(),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = if args.first().map(String::as_str) == Some("pm") {
        pm::pm_main(&args[1..])
    } else {
        system_update_main(&args)
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yes_no_prompt_never_confirms_without_explicit_input() {
        // Bare Enter takes the default; anything else must be explicit.
        assert!(parse_yes_no("\n", true));
        assert!(!parse_yes_no("\n", false));
        assert!(parse_yes_no("y\n", false));
        assert!(parse_yes_no("YES\n", false));
        assert!(!parse_yes_no("n\n", true));
        assert!(!parse_yes_no("garbage\n", true));
    }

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
    fn fresh_commands_sync_for_real() {
        // Flatpak drops --cached only on the fresh path.
        let local = command_for_count_mode("flatpak", false).unwrap();
        let fresh = command_for_count_mode("flatpak", true).unwrap();
        assert!(local.contains(&"--cached"));
        assert!(!fresh.contains(&"--cached"));
        // AUR helpers already query live; both paths agree.
        assert_eq!(
            command_for_count_mode("yay", true),
            command_for_count_mode("yay", false)
        );
        // checkupdates exit 2 (no updates) is success only on the fresh
        // pacman path when checkupdates is installed.
        if executable_in_path("checkupdates").is_some() {
            assert_eq!(
                command_for_count_mode("pacman", true).unwrap(),
                vec!["checkupdates"]
            );
            assert!(count_exit_status_ok_mode("pacman", 2, true));
            assert!(!count_exit_status_ok_mode("pacman", 1, true));
        } else {
            assert_eq!(
                command_for_count_mode("pacman", true).unwrap(),
                vec!["pacman", "-Qu"]
            );
        }
        assert!(cache_is_stale_within(None, 3600));
        assert!(!cache_is_stale_within(Some(unix_now_secs()), 3600));
        assert!(cache_is_stale_within(Some(unix_now_secs()), 0));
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
