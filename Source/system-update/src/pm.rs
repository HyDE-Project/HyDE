//! Package-manager compatibility backend for `hyde-shell pm` and `pm.sh`.
//!
//! Mutating actions inherit the terminal so `sudo`/`yay`/`paru` can prompt for
//! the user's password directly. Query helpers reuse the bounded runner from
//! the parent module.

use crate::{
    command_for_list_updates, count_updates_for_manager, env_timeout_ms, executable_in_path,
    list_available_managers,
};
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const AUR_HELPERS: &[&str] = &["paru", "paru-bin", "yay", "yay-bin"];
// Detection order matches the old `pm.sh` `PMS` list.
const PM_DETECT_ORDER: &[&str] = &[
    "paru", "yay", "pacman", "apt", "dnf", "zypper", "apk", "brew", "scoop", "flatpak",
];
const ANSI_RE: &str = "\x1b[";

#[derive(Debug, Clone)]
struct PackageEntry {
    name: String,
    group: Option<String>,
    version: Option<String>,
    status: Option<String>,
}

struct ColorProfile {
    name: &'static str,
    group: &'static str,
    version: &'static str,
    status: &'static str,
    reset: &'static str,
}

#[derive(Debug, Clone)]
struct ParsedArgs {
    force_pm: Option<String>,
    available: bool,
    no_confirm: bool,
    help: bool,
    action: Option<String>,
    rest: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    let mut parsed = ParsedArgs {
        force_pm: None,
        available: false,
        no_confirm: env::var("PACKAGE_MANAGER_NO_CONFIRM")
            .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false),
        help: false,
        action: None,
        rest: Vec::new(),
    };
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => parsed.help = true,
            "h" | "help" if parsed.action.is_none() => parsed.help = true,
            "--no-confirm" => parsed.no_confirm = true,
            "--available" => parsed.available = true,
            "--pm" => {
                i += 1;
                if i >= args.len() {
                    return Err("argument --pm: expected one argument".to_string());
                }
                parsed.force_pm = Some(args[i].clone());
            }
            raw if raw.starts_with("--pm=") => {
                parsed.force_pm = Some(raw["--pm=".len()..].to_string());
            }
            raw if raw.starts_with('-') => {
                return Err(format!("unrecognized arguments: {raw}"));
            }
            raw => {
                if parsed.action.is_none() {
                    parsed.action = Some(raw.to_string());
                } else {
                    parsed.rest.push(raw.to_string());
                }
            }
        }
        i += 1;
    }
    Ok(parsed)
}

fn write_stdout_text(text: &str) -> Result<(), String> {
    let mut out = io::stdout();
    match out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(format!("could not write output: {err}")),
    }
}

fn usage() {
    let text = "Package manager wrapper (read/write)\n\n\
         Usage: hyde-system-update pm [--pm NAME] [--no-confirm] <command>\n\n\
         Commands:\n\
           install, i [pkg...]          Install packages (fzf selection when omitted)\n\
           remove, r [pkg...]           Remove packages (fzf selection when omitted)\n\
           upgrade, u                   Upgrade all packages\n\
           fetch, f, sync               Refresh package databases\n\
           info, n <pkg>                Show package information\n\
           list, l <all|installed>      List packages\n\
           list-installed, li           List installed packages\n\
           list-all, la                 List all packages\n\
           search, s <all|installed>    Interactive fzf search\n\
           search-installed, si         Search installed packages\n\
           search-all, sa               Search all packages\n\
           which, w                     Print the active package manager\n\
           query, pq <pkg>              Check whether a package is installed\n\
           file-query, fq <path>        Find the owner of a file\n\
           count-updates, cu            Count pending updates\n\
           list-updates, lu             List pending updates\n\n\
         Flags:\n\
           --pm <name>                  Force package manager\n\
           --no-confirm                 Append --noconfirm / -y\n\
           --available                  List available managers\n\
           -h, --help, help             Show this help\n";
    let _ = write_stdout_text(text);
}

fn die(message: &str) -> i32 {
    eprintln!("pm: {message}");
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
    for name in PM_DETECT_ORDER {
        if executable_in_path(name).is_some() {
            return Ok((*name).to_string());
        }
    }
    Err("no supported package manager found".to_string())
}

fn color_mode() -> bool {
    match env::var("PM_COLOR").ok().as_deref() {
        Some("always") => true,
        Some("never") => false,
        _ => io::stdout().is_terminal(),
    }
}

fn build_colors(always: bool) -> ColorProfile {
    if always {
        ColorProfile {
            name: "\x1b[1m",
            group: " \x1b[1;35m",
            version: " \x1b[1;36m",
            status: " \x1b[1;32m",
            reset: "\x1b[0m",
        }
    } else {
        ColorProfile {
            name: "",
            group: " ",
            version: " ",
            status: " ",
            reset: "",
        }
    }
}

fn format_entries(entries: &[PackageEntry], source: &str, colors: &ColorProfile) -> Vec<String> {
    let mut lines = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut line = format!("{}{}", colors.name, entry.name);
        if source == "all" {
            if let Some(group) = &entry.group {
                line.push_str(&format!("{}{group}", colors.group));
            }
            if let Some(version) = &entry.version {
                line.push_str(&format!("{}{version}", colors.version));
            }
            if let Some(status) = &entry.status {
                line.push_str(&format!("{}{status}", colors.status));
            }
        } else if let Some(version) = &entry.version {
            line.push_str(&format!("{}{version}", colors.version));
        }
        line.push_str(colors.reset);
        lines.push(line.trim().to_string());
    }
    lines
}

fn run_inherit(args: &[&str], no_confirm: bool) -> Result<i32, String> {
    if args.is_empty() {
        return Err("empty command".to_string());
    }
    if args[0] == "sudo" && executable_in_path("sudo").is_none() {
        return Err("required command 'sudo' is not available".to_string());
    }
    let mut cmd = Command::new(args[0]);
    // Interactive commands keep the user's locale so progress bars render
    // correctly (see HyDE changelog #2219).
    cmd.args(&args[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if no_confirm {
        cmd.env("PACKAGE_MANAGER_NO_CONFIRM", "1");
    }
    let status = cmd
        .status()
        .map_err(|err| format!("could not run {}: {err}", args[0]))?;
    Ok(status.code().unwrap_or(1))
}

fn run_capture_status(args: &[&str], check: bool) -> Result<(i32, String), String> {
    if args.is_empty() {
        return Err("empty command".to_string());
    }
    let output = Command::new(args[0])
        .args(&args[1..])
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("could not run {}: {err}", args[0]))?;
    let code = output.status.code().unwrap_or(1);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if check && code != 0 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "command failed ({code}): {}\n{}",
            args.join(" "),
            stderr.trim()
        ));
    }
    Ok((code, stdout))
}

fn confirm_flag(manager: &str, no_confirm: bool, args: &mut Vec<String>) {
    if !no_confirm {
        return;
    }
    match manager {
        "flatpak" | "apt" | "dnf" | "zypper" => args.push("-y".to_string()),
        "apk" => args.push("--no-confirm".to_string()),
        "brew" | "scoop" => {}
        _ => args.push("--noconfirm".to_string()),
    }
}

fn run_mutation(manager: &str, mut args: Vec<String>, no_confirm: bool) -> Result<i32, String> {
    confirm_flag(manager, no_confirm, &mut args);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_inherit(&refs, no_confirm)
}

fn install_aur_helper(helper: &str, no_confirm: bool) -> Result<i32, String> {
    let mut base = vec![
        "sudo".to_string(),
        "pacman".to_string(),
        "-S".to_string(),
        "--needed".to_string(),
        "git".to_string(),
        "base-devel".to_string(),
    ];
    if no_confirm {
        base.push("--noconfirm".to_string());
    }
    let refs: Vec<&str> = base.iter().map(String::as_str).collect();
    let code = run_inherit(&refs, no_confirm)?;
    if code != 0 {
        return Ok(code);
    }
    let temp = create_private_temp_dir(helper)?;
    let repo_url = format!("https://aur.archlinux.org/{helper}.git");
    let repo_path = temp.join(helper);
    let code = run_inherit(
        &[
            "git",
            "clone",
            &repo_url,
            repo_path.to_string_lossy().as_ref(),
        ],
        no_confirm,
    )?;
    if code != 0 {
        let _ = fs::remove_dir_all(&temp);
        return Ok(code);
    }
    let mut makepkg = Command::new("makepkg");
    makepkg.arg("-si");
    if no_confirm {
        makepkg.arg("--noconfirm");
    }
    makepkg.current_dir(&repo_path);
    let status = makepkg
        .status()
        .map_err(|err| format!("could not run makepkg: {err}"))?;
    let _ = fs::remove_dir_all(&temp);
    Ok(status.code().unwrap_or(1))
}

/// Create a fresh, private build directory for an AUR helper.
///
/// The name carries a random suffix and creation uses `create_dir` (which
/// fails if the path already exists, including as a pre-planted symlink),
/// retrying with a new suffix instead of deleting whatever is there. On Unix
/// the directory is mode 0700 so other users cannot tamper with the clone
/// that `makepkg` will execute.
fn create_private_temp_dir(helper: &str) -> Result<PathBuf, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    for attempt in 0..16u32 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut seed = nanos ^ ((std::process::id() as u128) << 64) ^ (attempt as u128);
        // xorshift128-style scramble so the suffix is not guessable from time+pid.
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let path = env::temp_dir().join(format!("hyde-pm-{helper}-{seed:032x}"));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("could not create temp dir: {err}")),
        }
    }
    Err("could not create temp dir: too many collisions".to_string())
}

fn install(manager: &str, packages: &[String], no_confirm: bool) -> Result<i32, String> {
    if packages.is_empty() {
        return Err("expected at least one package".to_string());
    }
    let mut remaining: Vec<String> = packages.to_vec();
    if manager == "pacman" {
        for helper in AUR_HELPERS {
            if remaining.iter().any(|pkg| pkg == helper) {
                let code = install_aur_helper(helper, no_confirm)?;
                if code != 0 {
                    return Ok(code);
                }
                remaining.retain(|pkg| pkg != helper);
            }
        }
        if remaining.is_empty() {
            return Ok(0);
        }
    }
    let mut args: Vec<String> = match manager {
        "pacman" => vec!["sudo", "pacman", "-S", "--needed"]
            .into_iter()
            .map(String::from)
            .collect(),
        "yay" => vec!["yay", "-S", "--needed"]
            .into_iter()
            .map(String::from)
            .collect(),
        "paru" => vec!["paru", "-S", "--needed"]
            .into_iter()
            .map(String::from)
            .collect(),
        "flatpak" => vec!["flatpak", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        "apt" => vec!["sudo", "apt", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        "dnf" => vec!["sudo", "dnf", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        "zypper" => vec!["sudo", "zypper", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        "apk" => vec!["sudo", "apk", "add"]
            .into_iter()
            .map(String::from)
            .collect(),
        "brew" => vec!["brew", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        "scoop" => vec!["scoop", "install"]
            .into_iter()
            .map(String::from)
            .collect(),
        other => return Err(format!("install is not supported for '{other}'")),
    };
    confirm_flag(manager, no_confirm, &mut args);
    args.extend(remaining);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_inherit(&refs, no_confirm)
}

fn remove(manager: &str, packages: &[String], no_confirm: bool) -> Result<i32, String> {
    if packages.is_empty() {
        return Err("expected at least one package".to_string());
    }
    let mut args: Vec<String> = match manager {
        "pacman" => vec!["sudo", "pacman", "-Rsc"],
        "yay" => vec!["yay", "-Rsc"],
        "paru" => vec!["paru", "-Rsc"],
        "flatpak" => vec!["flatpak", "uninstall"],
        "apt" => vec!["sudo", "apt", "remove"],
        "dnf" => vec!["sudo", "dnf", "remove"],
        "zypper" => vec!["sudo", "zypper", "remove"],
        "apk" => vec!["sudo", "apk", "del"],
        "brew" => vec!["brew", "uninstall"],
        "scoop" => vec!["scoop", "uninstall"],
        other => return Err(format!("remove is not supported for '{other}'")),
    }
    .into_iter()
    .map(String::from)
    .collect();
    confirm_flag(manager, no_confirm, &mut args);
    args.extend(packages.iter().cloned());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_inherit(&refs, no_confirm)
}

pub(crate) fn upgrade(manager: &str, no_confirm: bool) -> Result<i32, String> {
    let args: Vec<String> = match manager {
        "pacman" => vec!["sudo", "pacman", "-Syu"],
        "yay" => vec!["yay", "-Su"],
        "paru" => vec!["paru", "-Su"],
        "flatpak" => vec!["flatpak", "update"],
        "apt" => vec!["sudo", "apt", "upgrade"],
        "dnf" => vec!["sudo", "dnf", "upgrade"],
        "zypper" => vec!["sudo", "zypper", "update"],
        "apk" => vec!["sudo", "apk", "upgrade"],
        "brew" => vec!["brew", "upgrade"],
        "scoop" => vec!["scoop", "update"],
        other => return Err(format!("upgrade is not supported for '{other}'")),
    }
    .into_iter()
    .map(String::from)
    .collect();
    run_mutation(manager, args, no_confirm)
}

fn fetch(manager: &str, no_confirm: bool) -> Result<i32, String> {
    match manager {
        "dnf" => {
            // `dnf check-update` exits 100 when updates exist; old backend ignored status.
            match run_inherit(&["sudo", "dnf", "check-update"], no_confirm) {
                Ok(_) => Ok(0),
                Err(message) => Err(message),
            }
        }
        "flatpak" => run_inherit(&["flatpak", "update", "--appstream"], no_confirm),
        "scoop" => {
            // Keep the old pm.sh behavior of refreshing the cached package list.
            let out = run_capture_status(&["scoop", "search"], false)?.1;
            let dir = cache_dir(manager);
            let _ = fs::create_dir_all(&dir);
            let mut packages = String::new();
            for line in out.lines() {
                let parts = whitespace_parts(line);
                if parts.len() >= 3 && !line.starts_with("---") {
                    packages.push_str(&format!(
                        "{} {} {}\n",
                        parts[0],
                        parts.get(2).unwrap_or(&""),
                        parts.get(1).unwrap_or(&"")
                    ));
                }
            }
            let _ = fs::write(dir.join("packages"), packages);
            Ok(0)
        }
        _ => {
            let mut args: Vec<String> = match manager {
                "pacman" => vec!["sudo", "pacman", "-Sy"],
                "yay" => vec!["yay", "-Sy"],
                "paru" => vec!["paru", "-Sy"],
                "apt" => vec!["sudo", "apt", "update"],
                "zypper" => vec!["sudo", "zypper", "refresh"],
                "apk" => vec!["sudo", "apk", "update"],
                "brew" => vec!["brew", "update"],
                other => return Err(format!("fetch is not supported for '{other}'")),
            }
            .into_iter()
            .map(String::from)
            .collect();
            // Match the old backends: only pacman/yay/paru/zypper accept a
            // no-confirm flag on their database refresh command.
            if no_confirm && matches!(manager, "pacman" | "yay" | "paru" | "zypper") {
                confirm_flag(manager, true, &mut args);
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            run_inherit(&refs, no_confirm)
        }
    }
}

fn info(manager: &str, package: &str, colors: &ColorProfile) -> Result<i32, String> {
    if manager == "pacman" && AUR_HELPERS.contains(&package) {
        println!("{}Repository  :{} aur", colors.name, colors.reset);
        println!("{}Name        :{} {package}", colors.name, colors.reset);
        println!("{}Description :{} AUR helper", colors.name, colors.reset);
        return Ok(0);
    }
    let color_flag = if colors.name.is_empty() {
        "never"
    } else {
        "always"
    };
    let args: Vec<String> = match manager {
        "pacman" => vec![format!("--color={color_flag}"), package.to_string()]
            .into_iter()
            .collect::<Vec<_>>(),
        "yay" => vec![format!("--color={color_flag}"), package.to_string()],
        "paru" => vec![format!("--color={color_flag}"), package.to_string()],
        "flatpak" => vec![package.to_string()],
        "apt" => vec![package.to_string()],
        "dnf" => vec!["-q".to_string(), package.to_string()],
        "zypper" => vec![package.to_string()],
        "apk" => vec![package.to_string()],
        "brew" => vec![package.to_string()],
        "scoop" => vec![package.to_string()],
        other => return Err(format!("info is not supported for '{other}'")),
    };
    let full: Vec<String> = match manager {
        "pacman" => ["pacman", "-Si"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "yay" => ["yay", "-Si"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "paru" => ["paru", "-Si"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "flatpak" => ["flatpak", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "apt" => ["apt-cache", "show"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "dnf" => ["dnf", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "zypper" => ["zypper", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "apk" => ["apk", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "brew" => ["brew", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        "scoop" => ["scoop", "info"]
            .iter()
            .map(|s| s.to_string())
            .chain(args)
            .collect(),
        _ => Vec::new(),
    };
    let refs: Vec<&str> = full.iter().map(String::as_str).collect();
    run_inherit(&refs, false)
}

fn whitespace_parts(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn parse_three_part_table(output: &str) -> Vec<PackageEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let parts = whitespace_parts(line);
        if parts.len() < 3 {
            continue;
        }
        entries.push(PackageEntry {
            name: parts[1].to_string(),
            group: Some(parts[0].to_string()),
            version: Some(parts[2].to_string()),
            status: parts.get(3).map(|s| (*s).to_string()),
        });
    }
    entries
}

fn parse_installed_lines(output: &str) -> Vec<PackageEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let parts = whitespace_parts(line);
        if parts.len() >= 2 {
            entries.push(PackageEntry {
                name: parts[0].to_string(),
                group: None,
                version: Some(parts[1].to_string()),
                status: None,
            });
        }
    }
    entries
}

fn split_name_version(token: &str) -> (String, Option<String>) {
    let bytes = token.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            return (token[..i].to_string(), Some(token[i + 1..].to_string()));
        }
    }
    (token.to_string(), None)
}

fn parse_tab_table(raw: &str) -> Vec<PackageEntry> {
    let mut entries = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line
            .split('\t')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 {
            entries.push(PackageEntry {
                name: parts[0].to_string(),
                group: Some(parts[1].to_string()),
                version: parts.get(2).map(|s| (*s).to_string()),
                status: None,
            });
        }
    }
    entries
}

fn list_entries(manager: &str, source: &str) -> Result<Vec<PackageEntry>, String> {
    let installed = source != "all";
    match manager {
        "pacman" => {
            if installed {
                let out = run_capture_status(&["pacman", "-Q", "--color=never"], true)?.1;
                Ok(parse_installed_lines(&out))
            } else {
                let out = run_capture_status(&["pacman", "-Sl", "--color=never"], true)?.1;
                let mut entries = parse_three_part_table(&out);
                for helper in AUR_HELPERS {
                    entries.push(PackageEntry {
                        name: (*helper).to_string(),
                        group: Some("aur".to_string()),
                        version: None,
                        status: Some("AUR helper".to_string()),
                    });
                }
                Ok(entries)
            }
        }
        "yay" => {
            if installed {
                let out = run_capture_status(&["yay", "-Q", "--color=never"], true)?.1;
                Ok(parse_installed_lines(&out))
            } else {
                let pacman_out = run_capture_status(&["pacman", "-Sl", "--color=never"], true)?.1;
                let yay_out = run_capture_status(&["yay", "-Sla", "--color=never"], true)?.1;
                let mut entries = parse_three_part_table(&pacman_out);
                entries.extend(parse_three_part_table(&yay_out));
                Ok(entries)
            }
        }
        "paru" => {
            if installed {
                let out = run_capture_status(&["paru", "-Q", "--color=never"], true)?.1;
                Ok(parse_installed_lines(&out))
            } else {
                let out = run_capture_status(&["paru", "-Sl", "--color=never"], true)?.1;
                Ok(parse_three_part_table(&out))
            }
        }
        "flatpak" => {
            let args: &[&str] = if installed {
                &["flatpak", "list", "--columns=name,application,version"]
            } else {
                &["flatpak", "remote-ls", "--columns=name,application,version"]
            };
            let out = run_capture_status(args, true)?.1;
            Ok(parse_tab_table(&out))
        }
        "apt" => {
            if installed {
                let out = run_capture_status(&["dpkg-query", "--show"], true)?.1;
                Ok(parse_installed_lines(&out))
            } else {
                let names_out = run_capture_status(&["apt-cache", "pkgnames"], true)?.1;
                let installed_out = run_capture_status(
                    &["dpkg-query", "--show", "-f", "${package} ${version}\n"],
                    true,
                )?
                .1;
                let mut installed_map: HashMap<String, String> = HashMap::new();
                for line in installed_out.lines() {
                    let parts = whitespace_parts(line);
                    if parts.is_empty() {
                        continue;
                    }
                    installed_map.insert(
                        parts[0].to_string(),
                        parts.get(1).map(|s| (*s).to_string()).unwrap_or_default(),
                    );
                }
                let names: BTreeSet<&str> = names_out
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                Ok(names
                    .into_iter()
                    .map(|name| PackageEntry {
                        name: name.to_string(),
                        group: None,
                        version: installed_map.get(name).cloned(),
                        status: installed_map
                            .contains_key(name)
                            .then(|| "[installed]".to_string()),
                    })
                    .collect())
            }
        }
        "dnf" => {
            if installed {
                let out = run_capture_status(
                    &[
                        "dnf",
                        "repoquery",
                        "-q",
                        "--installed",
                        "--qf",
                        "%{name} %{evr}",
                    ],
                    true,
                )?
                .1;
                Ok(parse_installed_lines(&out))
            } else {
                let out = run_capture_status(
                    &["dnf", "repoquery", "-q", "--qf", "%{name} %{repoid} %{evr}"],
                    true,
                )?
                .1;
                let inst_out = run_capture_status(
                    &[
                        "dnf",
                        "repoquery",
                        "-q",
                        "--installed",
                        "--qf",
                        "%{name} %{evr}",
                    ],
                    true,
                )?
                .1;
                let installed_names: BTreeSet<String> = inst_out
                    .lines()
                    .filter_map(|line| line.split_whitespace().next().map(String::from))
                    .collect();
                Ok(out
                    .lines()
                    .filter_map(|line| {
                        let parts = whitespace_parts(line);
                        if parts.len() < 3 {
                            return None;
                        }
                        let mut status = parts.get(3).map(|s| (*s).to_string());
                        if installed_names.contains(parts[0]) {
                            status = Some("[installed]".to_string());
                        }
                        Some(PackageEntry {
                            name: parts[0].to_string(),
                            group: Some(parts[1].to_string()),
                            version: Some(parts[2].to_string()),
                            status,
                        })
                    })
                    .collect())
            }
        }
        "zypper" => {
            let flag = if installed { "-i" } else { "-u" };
            let out = run_capture_status(&["zypper", "se", flag, "--details"], true)?.1;
            let mut entries = Vec::new();
            for line in out.lines() {
                if line.starts_with("S |") || line.trim().is_empty() {
                    continue;
                }
                let parts: Vec<&str> = line.split('|').collect();
                if parts.len() >= 5 {
                    entries.push(PackageEntry {
                        name: parts[1].trim().to_string(),
                        group: Some(parts[2].trim().to_string()),
                        version: Some(parts[3].trim().to_string()),
                        status: Some(parts[0].trim().to_string()),
                    });
                }
            }
            Ok(entries)
        }
        "apk" => {
            let flag = if installed {
                "--installed"
            } else {
                "--available"
            };
            let out = run_capture_status(&["apk", "list", flag], true)?.1;
            let mut entries = Vec::new();
            for line in out.lines() {
                let parts = whitespace_parts(line);
                let Some(token) = parts.first() else {
                    continue;
                };
                let (name, version) = split_name_version(token);
                let group = parts
                    .iter()
                    .find(|part| part.starts_with('{'))
                    .map(|part| part.trim_matches(|c| c == '{' || c == '}').to_string());
                let status = line
                    .contains("[installed]")
                    .then(|| "[installed]".to_string());
                entries.push(PackageEntry {
                    name,
                    group,
                    version,
                    status,
                });
            }
            Ok(entries)
        }
        "brew" => {
            if installed {
                let out = run_capture_status(&["brew", "list", "-1"], true)?.1;
                Ok(out
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(|line| PackageEntry {
                        name: line.to_string(),
                        group: None,
                        version: None,
                        status: None,
                    })
                    .collect())
            } else {
                let formulae = run_capture_status(&["brew", "formulae"], true)?.1;
                let mut names: BTreeSet<String> = formulae
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(String::from)
                    .collect();
                if run_capture_status(&["uname", "-s"], false)
                    .map(|(_, out)| out.trim() == "Darwin")
                    .unwrap_or(false)
                {
                    if let Ok((_, casks)) = run_capture_status(&["brew", "casks"], true) {
                        names.extend(
                            casks
                                .lines()
                                .map(str::trim)
                                .filter(|line| !line.is_empty())
                                .map(String::from),
                        );
                    }
                }
                let installed_out = run_capture_status(&["brew", "list", "-1"], true)?.1;
                let installed_names: BTreeSet<String> = installed_out
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(String::from)
                    .collect();
                Ok(names
                    .into_iter()
                    .map(|name| PackageEntry {
                        status: installed_names
                            .contains(&name)
                            .then(|| "[installed]".to_string()),
                        name,
                        group: None,
                        version: None,
                    })
                    .collect())
            }
        }
        "scoop" => {
            let list_out = run_capture_status(&["scoop", "list"], true)?.1;
            let mut installed_entries = Vec::new();
            let mut installed_names = BTreeSet::new();
            for line in list_out.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with("---") || trimmed.starts_with("Name") {
                    continue;
                }
                let parts = whitespace_parts(trimmed);
                if parts.len() >= 2 {
                    installed_names.insert(parts[0].to_string());
                    installed_entries.push(PackageEntry {
                        name: parts[0].to_string(),
                        group: None,
                        version: Some(parts[1].to_string()),
                        status: None,
                    });
                }
            }
            if installed {
                return Ok(installed_entries);
            }
            let cache_file = cache_dir("scoop").join("packages");
            let cache = match fs::read_to_string(&cache_file) {
                Ok(raw) if !raw.trim().is_empty() => raw,
                _ => {
                    let out = run_capture_status(&["scoop", "search"], true)?.1;
                    let mut packages = String::new();
                    for line in out.lines() {
                        let parts = whitespace_parts(line);
                        if parts.len() >= 3 && !line.starts_with("---") {
                            packages.push_str(&format!(
                                "{} {} {}\n",
                                parts[0],
                                parts.get(2).unwrap_or(&""),
                                parts.get(1).unwrap_or(&"")
                            ));
                        }
                    }
                    packages
                }
            };
            Ok(cache
                .lines()
                .filter_map(|line| {
                    let parts = whitespace_parts(line);
                    let name = parts.first()?.to_string();
                    Some(PackageEntry {
                        status: installed_names
                            .contains(&name)
                            .then(|| "[installed]".to_string()),
                        name,
                        group: parts.get(1).map(|s| (*s).to_string()),
                        version: parts.get(2).map(|s| (*s).to_string()),
                    })
                })
                .collect())
        }
        other => Err(format!("list is not supported for '{other}'")),
    }
}

fn is_installed(manager: &str, package: &str) -> Result<bool, String> {
    match manager {
        "pacman" => Ok(run_capture_status(&["pacman", "-Q", package], false)?.0 == 0),
        "yay" => Ok(run_capture_status(&["yay", "-Q", package], false)?.0 == 0),
        "paru" => Ok(run_capture_status(&["paru", "-Q", package], false)?.0 == 0),
        "flatpak" => {
            let out = run_capture_status(&["flatpak", "list", "--columns=application"], true)?.1;
            Ok(out.lines().any(|line| line.trim() == package))
        }
        "apt" => Ok(run_capture_status(&["dpkg", "-l", package], false)?.0 == 0),
        "dnf" | "zypper" => Ok(run_capture_status(&["rpm", "-q", package], false)?.0 == 0),
        "apk" => Ok(run_capture_status(&["apk", "info", package], false)?.0 == 0),
        "brew" => Ok(run_capture_status(&["brew", "list", "--formula", package], false)?.0 == 0),
        "scoop" => Ok(run_capture_status(&["scoop", "list", package], false)?.0 == 0),
        other => Err(format!("is-installed is not supported for '{other}'")),
    }
}

fn file_query(manager: &str, target: &str) -> Result<i32, String> {
    let args: Vec<&str> = match manager {
        "pacman" => vec!["pacman", "-F", target],
        "yay" => vec!["yay", "-F", "--", target],
        "paru" => vec!["paru", "-F", "--", target],
        "flatpak" => return Err("file-query is not supported for Flatpak".to_string()),
        "apt" => vec!["apt-file", "search", target],
        "dnf" => vec!["dnf", "provides", target],
        "zypper" => vec!["zypper", "wp", target],
        "apk" => vec!["apk", "info", "--who-owns", target],
        "brew" => return Err("file-query is not supported for Homebrew".to_string()),
        "scoop" => return Err("file-query is not supported for Scoop".to_string()),
        other => return Err(format!("file-query is not supported for '{other}'")),
    };
    run_inherit(&args, false)
}

fn cache_dir(manager: &str) -> PathBuf {
    let base = env::var_os("XDG_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".cache")
        });
    base.join("pm").join(manager)
}

fn today_utc() -> String {
    // Avoid a chrono dependency: reuse the ISO date from `date -u +%F`.
    run_capture_status(&["date", "-u", "+%F"], false)
        .map(|(_, out)| out.trim().to_string())
        .unwrap_or_default()
}

fn write_last_fetch(manager: &str) {
    let dir = cache_dir(manager);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("last-fetch"), today_utc());
}

fn ensure_fresh_cache(manager: &str, no_confirm: bool) -> Result<i32, String> {
    let marker = cache_dir(manager).join("last-fetch");
    if let Ok(raw) = fs::read_to_string(&marker) {
        if raw.trim() == today_utc() {
            return Ok(0);
        }
    }
    let code = fetch(manager, no_confirm)?;
    if code == 0 {
        write_last_fetch(manager);
    }
    Ok(code)
}

fn interactive_select(manager: &str, source: &str) -> Result<Vec<String>, String> {
    let entries = list_entries(manager, source)?;
    let colors = build_colors(color_mode());
    let mut lines = format_entries(&entries, source, &colors);
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    if !io::stdin().is_terminal() {
        let mut filters = Vec::new();
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        for line in raw.lines() {
            let pattern = line.split('#').next().unwrap_or("").trim();
            if !pattern.is_empty() {
                filters.push(pattern.to_string());
            }
        }
        if filters.is_empty() {
            return Err("empty stdin filter".to_string());
        }
        lines.retain(|line| {
            let stripped = strip_ansi(line);
            filters.iter().any(|pattern| {
                stripped == pattern.as_str()
                    || stripped
                        .strip_prefix(pattern.as_str())
                        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
            })
        });
        if lines.is_empty() {
            return Ok(Vec::new());
        }
    }
    if executable_in_path("fzf").is_none() {
        return Err("fzf is not available, run 'pm install fzf' first".to_string());
    }
    let exe = env::current_exe().map_err(|err| format!("could not locate self: {err}"))?;
    let preview = format!(
        "PM={manager} PM_COLOR={} {} pm --pm {manager} info {{1}}",
        if color_mode() { "always" } else { "never" },
        exe.to_string_lossy()
    );
    let mut child = Command::new("fzf")
        .args([
            "--exit-0",
            "--multi",
            "--no-sort",
            "--ansi",
            "--layout=reverse",
            "--exact",
            "--cycle",
            "--preview",
            &preview,
        ])
        .env("PM", manager)
        .env("PM_COLOR", if color_mode() { "always" } else { "never" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not start fzf: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(lines.join("\n").as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|err| format!("could not wait for fzf: {err}"))?;
    if output.status.code() == Some(2) {
        return Ok(Vec::new());
    }
    if output.status.code() != Some(0) {
        return Err("fzf exited with an unexpected status".to_string());
    }
    let selected = String::from_utf8_lossy(&output.stdout);
    Ok(selected
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| strip_ansi(line).split_whitespace().next().map(String::from))
        .collect())
}

fn strip_ansi(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && value[i..].starts_with(ANSI_RE) {
            i += 2;
            while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else {
            let ch = value[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn list_and_print(manager: &str, source: &str) -> Result<i32, String> {
    let entries = list_entries(manager, source)?;
    let colors = build_colors(color_mode());
    let lines = format_entries(&entries, source, &colors);
    write_stdout_text(&lines.join("\n"))?;
    if !lines.is_empty() {
        write_stdout_text("\n")?;
    }
    Ok(0)
}

fn search_and_print(manager: &str, source: &str) -> Result<i32, String> {
    let packages = interactive_select(manager, source)?;
    write_stdout_text(&packages.join("\n"))?;
    if !packages.is_empty() {
        write_stdout_text("\n")?;
    }
    Ok(0)
}

pub(crate) fn pm_main(args: &[String]) -> i32 {
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("pm: error: {message}");
            return 2;
        }
    };
    if parsed.help {
        usage();
        return 0;
    }
    if parsed.available {
        let managers = list_available_managers();
        let text = if managers.is_empty() {
            String::new()
        } else {
            format!("{}\n", managers.join("\n"))
        };
        return match write_stdout_text(&text) {
            Ok(()) => 0,
            Err(message) => die(&message),
        };
    }
    let Some(action) = parsed.action.as_deref() else {
        eprintln!("pm: error: the following arguments are required: action");
        return 2;
    };
    let normalized = match action {
        "install" | "i" => "install",
        "remove" | "r" => "remove",
        "upgrade" | "u" => "upgrade",
        "fetch" | "f" | "sync" => "fetch",
        "info" | "n" => "info",
        "list" | "l" => "list",
        "list-installed" | "li" => "list-installed",
        "list-all" | "la" => "list-all",
        "search" | "s" => "search",
        "search-installed" | "si" => "search-installed",
        "search-all" | "sa" => "search-all",
        "which" | "w" => "which",
        "query" | "pq" => "query",
        "file-query" | "fq" => "file-query",
        "count-updates" | "cu" => "count-updates",
        "list-updates" | "lu" => "list-updates",
        other => {
            eprintln!("pm: invalid <command> argument '{other}'");
            return 2;
        }
    };
    let manager = match determine_pm(parsed.force_pm.as_deref()) {
        Ok(manager) => manager,
        Err(message) => return die(&message),
    };
    let no_confirm = parsed.no_confirm;
    let colors = build_colors(color_mode());
    let rest = &parsed.rest;

    let result: Result<i32, String> = match normalized {
        "install" => {
            if rest.is_empty() {
                let code = ensure_fresh_cache(&manager, no_confirm);
                match code {
                    Ok(0) => match interactive_select(&manager, "all") {
                        Ok(packages) if packages.is_empty() => Ok(0),
                        Ok(packages) => install(&manager, &packages, no_confirm),
                        Err(message) => Err(message),
                    },
                    Ok(code) => Ok(code),
                    Err(message) => Err(message),
                }
            } else {
                install(&manager, rest, no_confirm)
            }
        }
        "remove" => {
            if rest.is_empty() {
                match interactive_select(&manager, "installed") {
                    Ok(packages) if packages.is_empty() => Ok(0),
                    Ok(packages) => remove(&manager, &packages, no_confirm),
                    Err(message) => Err(message),
                }
            } else {
                remove(&manager, rest, no_confirm)
            }
        }
        "upgrade" => match fetch(&manager, no_confirm) {
            Ok(0) => {
                write_last_fetch(&manager);
                upgrade(&manager, no_confirm)
            }
            other => other,
        },
        "fetch" => match fetch(&manager, no_confirm) {
            Ok(0) => {
                write_last_fetch(&manager);
                Ok(0)
            }
            other => other,
        },
        "info" => match rest.first() {
            Some(package) => info(&manager, package, &colors),
            None => Err("expected <pkg> argument".to_string()),
        },
        "list" => match rest.first().map(String::as_str) {
            Some("all") => list_and_print(&manager, "all"),
            Some("installed") => list_and_print(&manager, "installed"),
            _ => Err("expected <all|installed> argument".to_string()),
        },
        "list-installed" => list_and_print(&manager, "installed"),
        "list-all" => list_and_print(&manager, "all"),
        "search" => match rest.first().map(String::as_str) {
            Some("all") => search_and_print(&manager, "all"),
            Some("installed") => search_and_print(&manager, "installed"),
            _ => Err("expected <all|installed> argument".to_string()),
        },
        "search-installed" => search_and_print(&manager, "installed"),
        "search-all" => search_and_print(&manager, "all"),
        "which" => write_stdout_text(&format!("{manager}\n")).map(|_| 0),
        "query" => match rest.first() {
            Some(package) => match is_installed(&manager, package) {
                Ok(installed) => {
                    let message = if installed {
                        "Installed\n"
                    } else {
                        "Not installed\n"
                    };
                    write_stdout_text(message).map(|_| if installed { 0 } else { 1 })
                }
                Err(message) => Err(message),
            },
            None => Err("expected <pkg> argument".to_string()),
        },
        "file-query" => match rest.first() {
            Some(target) => file_query(&manager, target),
            None => Err("expected <file> argument".to_string()),
        },
        "count-updates" => {
            let timeout = env_timeout_ms(
                "HYDE_UPDATE_MANAGER_TIMEOUT_MS",
                crate::DEFAULT_MANAGER_TIMEOUT_MS,
            );
            match count_updates_for_manager(&manager, timeout) {
                Ok(count) => write_stdout_text(&format!("{}\n", count.max(0))).map(|_| 0),
                Err(message) => Err(format!("{manager}: {message}")),
            }
        }
        "list-updates" => {
            let Some(cmd) = command_for_list_updates(&manager) else {
                return die(&format!(
                    "list-updates is not supported for package manager '{manager}'"
                ));
            };
            run_inherit(&cmd, false)
        }
        _ => unreachable!(),
    };

    match result {
        Ok(code) => code,
        Err(message) => die(&message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_temp_dir_is_unique_and_owner_only() {
        let a = create_private_temp_dir("yay").expect("first temp dir");
        let b = create_private_temp_dir("yay").expect("second temp dir");
        assert_ne!(a, b);
        assert!(a.is_dir() && b.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&a).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        let _ = fs::remove_dir_all(&a);
        let _ = fs::remove_dir_all(&b);
    }
}
