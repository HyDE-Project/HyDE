use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "hyde-system-update-test-{label}-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_fake_command(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();
}

fn run_with_path(
    args: &[&str],
    path: &Path,
    runtime: &Path,
    extra_env: &[(&str, &str)],
) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hyde-system-update"));
    cmd.args(args)
        .env("PATH", path)
        .env("XDG_RUNTIME_DIR", runtime);
    for (key, value) in extra_env {
        cmd.env(key, value);
    }
    cmd.output().unwrap()
}

#[test]
fn status_outputs_waybar_json_and_writes_cache() {
    let root = temp_dir("status");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    write_fake_command(
        &bin,
        "pacman",
        "case \"$1\" in -Qu) printf 'linux 6.1 -> 6.2\\nvim 1 -> 2\\n' ;; *) exit 2 ;; esac",
    );
    write_fake_command(
        &bin,
        "yay",
        "case \"$1\" in -Qua) exit 1 ;; *) exit 2 ;; esac",
    );
    write_fake_command(
        &bin,
        "flatpak",
        "printf 'Application\\tVersion\\norg.foo.Bar\\t2.0\\n'",
    );

    let output = run_with_path(&["status"], &bin, &runtime, &[]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\u{f0baf} 3\", \"tooltip\": \"Updates 3\\npacman: 2\\nyay: 0\\nflatpak: 1\", \"class\": \"updates\"}\n"
    );
    assert!(output.stderr.is_empty());

    let cached = fs::read_to_string(runtime.join("hyde/update_info.json")).unwrap();
    assert!(
        cached.starts_with(
            "{\"managers\": [{\"name\": \"pacman\", \"count\": 2}, {\"name\": \"yay\", \"count\": 0}, {\"name\": \"flatpak\", \"count\": 1}], \"updated_at\": "
        ),
        "cache: {cached}"
    );

    // Also tolerate the descriptive interval form some callers use.
    let interval = run_with_path(&["every", "86400s"], &bin, &runtime, &[]);
    assert!(interval.status.success());
    assert_eq!(interval.stdout, output.stdout);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pm_available_and_count_updates_work() {
    let root = temp_dir("pm");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    write_fake_command(&bin, "pacman", "printf 'a 1 -> 2\\nb 1 -> 2\\n'");
    write_fake_command(&bin, "flatpak", "printf ''");

    let available = run_with_path(&["pm", "--available"], &bin, &runtime, &[]);
    assert!(available.status.success());
    assert_eq!(
        String::from_utf8_lossy(&available.stdout),
        "pacman\nflatpak\n"
    );

    let count = run_with_path(
        &["pm", "--pm", "pacman", "count-updates"],
        &bin,
        &runtime,
        &[],
    );
    assert!(count.status.success());
    assert_eq!(String::from_utf8_lossy(&count.stdout), "2\n");

    let unsupported = run_with_path(&["pm", "not-a-command"], &bin, &runtime, &[]);
    assert_eq!(unsupported.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("invalid <command>"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pm_mutating_actions_ask_for_password_and_forward_args() {
    let root = temp_dir("pm-mutate");
    let bin = root.join("bin");
    let runtime = root.join("run");
    let log = root.join("log");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    let sudo_log = log.clone();
    write_fake_command(
        &bin,
        "sudo",
        &format!(
            "printf 'password: ' >&2\n\
             read -r pass\n\
             if [ \"$pass\" != \"secret\" ]; then echo 'bad password' >&2; exit 1; fi\n\
             printf 'sudo:%s\\n' \"$*\" >> '{}'",
            sudo_log.display()
        ),
    );
    write_fake_command(
        &bin,
        "pacman",
        &format!("printf 'pacman:%s\\n' \"$*\" >> '{}'", sudo_log.display()),
    );
    write_fake_command(
        &bin,
        "yay",
        &format!("printf 'yay:%s\\n' \"$*\" >> '{}'", sudo_log.display()),
    );
    write_fake_command(
        &bin,
        "flatpak",
        &format!("printf 'flatpak:%s\\n' \"$*\" >> '{}'", sudo_log.display()),
    );

    let run_mutating = |args: &[&str], input: &[u8]| {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new(env!("CARGO_BIN_EXE_hyde-system-update"))
            .args(args)
            .env("PATH", &bin)
            .env("XDG_RUNTIME_DIR", &runtime)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    };

    for (args, input) in [
        (
            vec!["pm", "--pm", "pacman", "install", "foo", "--no-confirm"],
            "secret\n",
        ),
        (
            vec!["pm", "--pm", "pacman", "upgrade", "--no-confirm"],
            "secret\nsecret\n",
        ),
        (
            vec!["pm", "--pm", "pacman", "fetch", "--no-confirm"],
            "secret\n",
        ),
    ] {
        let output = run_mutating(&args, input.as_bytes());
        assert!(
            output.status.success(),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("password:"),
            "sudo prompt was not shown for {args:?}"
        );
    }
    for args in [
        vec!["pm", "--pm", "yay", "upgrade", "--no-confirm"],
        vec![
            "pm",
            "--pm",
            "flatpak",
            "install",
            "org.foo.Bar",
            "--no-confirm",
        ],
    ] {
        let output = run_with_path(&args, &bin, &runtime, &[]);
        assert!(
            output.status.success(),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let logged = fs::read_to_string(&log).unwrap();
    assert!(
        logged.contains("sudo:pacman -S --needed --noconfirm foo"),
        "{logged}"
    );
    assert!(logged.contains("sudo:pacman -Syu --noconfirm"), "{logged}");
    assert!(logged.contains("sudo:pacman -Sy --noconfirm"), "{logged}");
    assert!(logged.contains("yay:-Sy --noconfirm"), "{logged}");
    assert!(logged.contains("yay:-Su --noconfirm"), "{logged}");
    assert!(
        logged.contains("flatpak:install -y org.foo.Bar"),
        "{logged}"
    );

    // Wrong password must fail instead of silently upgrading.
    let bad = {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new(env!("CARGO_BIN_EXE_hyde-system-update"))
            .args(["pm", "--pm", "pacman", "upgrade"])
            .env("PATH", &bin)
            .env("XDG_RUNTIME_DIR", &runtime)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"wrong\n").unwrap();
        child.wait_with_output().unwrap()
    };
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("bad password"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pm_detection_order_and_query_exit_codes_match_pm_sh() {
    let root = temp_dir("pm-query");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    write_fake_command(
        &bin,
        "pacman",
        "case \"$1\" in -Q) [ \"$2\" = \"installed-pkg\" ] && exit 0 || exit 1 ;; *) exit 2 ;; esac",
    );
    write_fake_command(&bin, "yay", "exit 0");
    write_fake_command(&bin, "flatpak", "exit 0");

    // Old pm.sh selected AUR helpers before pacman.
    let which = run_with_path(&["pm", "which"], &bin, &runtime, &[]);
    assert!(which.status.success());
    assert_eq!(String::from_utf8_lossy(&which.stdout), "yay\n");

    let installed = run_with_path(
        &["pm", "--pm", "pacman", "pq", "installed-pkg"],
        &bin,
        &runtime,
        &[],
    );
    assert!(installed.status.success());
    assert_eq!(String::from_utf8_lossy(&installed.stdout), "Installed\n");

    let missing = run_with_path(
        &["pm", "--pm", "pacman", "pq", "missing-pkg"],
        &bin,
        &runtime,
        &[],
    );
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&missing.stdout), "Not installed\n");

    // "help" after an action is a package name, not the help subcommand.
    let install_help = {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new(env!("CARGO_BIN_EXE_hyde-system-update"))
            .args(["pm", "--pm", "yay", "install", "help", "--no-confirm"])
            .env("PATH", &bin)
            .env("XDG_RUNTIME_DIR", &runtime)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"").unwrap();
        child.wait_with_output().unwrap()
    };
    // Fake yay exits 0 and prints nothing; help output would include "Usage:".
    assert!(install_help.status.success());
    assert!(!String::from_utf8_lossy(&install_help.stdout).contains("Usage:"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pm_preserves_locale_for_interactive_commands_and_uses_c_for_captured() {
    let root = temp_dir("pm-locale");
    let bin = root.join("bin");
    let runtime = root.join("run");
    let log = root.join("log");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    let sudo_log = log.clone();
    write_fake_command(
        &bin,
        "sudo",
        &format!(
            "printf 'sudo:%s|%s|%s\\n' \"$LANG\" \"$LC_ALL\" \"$*\" >> '{}'",
            sudo_log.display()
        ),
    );
    let pacman_log = log.clone();
    write_fake_command(
        &bin,
        "pacman",
        &format!(
            "printf 'pacman:%s|%s|%s\\n' \"$LANG\" \"$LC_ALL\" \"$*\" >> '{}'\n\
             case \"$1\" in -Qu) printf 'a 1 -> 2\\nb 1 -> 2\\n' ;; esac",
            pacman_log.display()
        ),
    );
    let apt_log = log.clone();
    write_fake_command(
        &bin,
        "apt",
        &format!(
            "printf 'apt:%s|%s|%s\\n' \"$LANG\" \"$LC_ALL\" \"$*\" >> '{}'",
            apt_log.display()
        ),
    );
    let apk_log = log.clone();
    write_fake_command(
        &bin,
        "apk",
        &format!(
            "printf 'apk:%s|%s|%s\\n' \"$LANG\" \"$LC_ALL\" \"$*\" >> '{}'",
            apk_log.display()
        ),
    );

    let locale = [("LANG", "fr_FR.UTF-8"), ("LC_ALL", "fr_FR.UTF-8")];
    let install = run_with_path(
        &["pm", "--pm", "pacman", "install", "foo"],
        &bin,
        &runtime,
        &locale,
    );
    assert!(install.status.success());

    let count = run_with_path(
        &["pm", "--pm", "pacman", "count-updates"],
        &bin,
        &runtime,
        &locale,
    );
    assert!(count.status.success());
    assert_eq!(String::from_utf8_lossy(&count.stdout), "2\n");

    // `sync` is an alias for fetch; apt/apk refresh commands must not receive
    // confirmation flags from --no-confirm.
    let apt_sync = run_with_path(
        &["pm", "--pm", "apt", "sync", "--no-confirm"],
        &bin,
        &runtime,
        &locale,
    );
    assert!(apt_sync.status.success());
    let apk_sync = run_with_path(
        &["pm", "--pm", "apk", "sync", "--no-confirm"],
        &bin,
        &runtime,
        &locale,
    );
    assert!(apk_sync.status.success());

    let logged = fs::read_to_string(&log).unwrap();
    assert!(
        logged.contains("sudo:fr_FR.UTF-8|fr_FR.UTF-8|pacman -S --needed foo"),
        "{logged}"
    );
    assert!(logged.contains("pacman:C|C|-Qu"), "{logged}");
    assert!(
        logged.contains("sudo:fr_FR.UTF-8|fr_FR.UTF-8|apt update"),
        "{logged}"
    );
    assert!(
        logged.contains("sudo:fr_FR.UTF-8|fr_FR.UTF-8|apk update"),
        "{logged}"
    );

    let help = run_with_path(&["pm", "h"], &bin, &runtime, &[]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage:"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn count_updates_validates_manager_exit_statuses() {
    let root = temp_dir("count-status");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    write_fake_command(
        &bin,
        "apt",
        "printf 'Listing...\\npkg/stable 1 amd64 [upgradable]\\n'\n\
         printf 'E: Malformed entry\\n' >&2\n\
         exit 100",
    );
    write_fake_command(
        &bin,
        "dnf",
        "printf 'pkg.x86_64 1-1 -> 2-1 updates\\n'\nexit 100",
    );
    write_fake_command(&bin, "pacman", "exit 1");

    // APT exit 100 means the query failed, so pm count-updates must fail
    // instead of reporting a successful zero count.
    let apt = run_with_path(&["pm", "--pm", "apt", "count-updates"], &bin, &runtime, &[]);
    assert_eq!(apt.status.code(), Some(1));
    assert!(apt.stdout.is_empty());
    let apt_err = String::from_utf8_lossy(&apt.stderr);
    assert!(apt_err.contains("exit status 100"), "{apt_err}");
    assert!(apt_err.contains("Malformed entry"), "{apt_err}");

    // DNF check-update exits 100 when updates are available; that is valid.
    let dnf = run_with_path(&["pm", "--pm", "dnf", "count-updates"], &bin, &runtime, &[]);
    assert!(
        dnf.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dnf.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&dnf.stdout), "1\n");

    // pacman exits 1 when there are no updates; that is also valid.
    let pacman = run_with_path(
        &["pm", "--pm", "pacman", "count-updates"],
        &bin,
        &runtime,
        &[],
    );
    assert!(
        pacman.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&pacman.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&pacman.stdout), "0\n");

    // The Waybar status mode stays graceful and reports the failed manager as 0.
    let status = run_with_path(&[], &bin, &runtime, &[]);
    assert!(status.status.success());
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        "{\"text\": \"\u{f0baf} 1\", \"tooltip\": \"Updates 1\\napt: 0\\ndnf: 1\\npacman: 0\", \"class\": \"updates\"}\n"
    );
    assert!(
        String::from_utf8_lossy(&status.stderr).contains("apt: query failed with exit status 100")
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_counts_and_missing_managers_are_graceful() {
    let root = temp_dir("empty");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    let output = run_with_path(&[], &bin, &runtime, &[]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\", \"tooltip\": \"No supported package managers found\", \"class\": \"up-to-date\"}\n"
    );

    // Malformed/empty output is zero updates, not a crash.
    write_fake_command(&bin, "pacman", "printf '\\n\\n'");
    let output = run_with_path(&[], &bin, &runtime, &[]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\", \"tooltip\": \"\u{f058} Packages are up to date\", \"class\": \"up-to-date\"}\n"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn hung_manager_is_bounded_by_timeout() {
    let root = temp_dir("timeout");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    write_fake_command(&bin, "pacman", "exec /bin/sleep 5");
    write_fake_command(
        &bin,
        "flatpak",
        "printf 'Application\\tVersion\\norg.foo.Bar\\t2.0\\n'",
    );

    let start = Instant::now();
    let output = run_with_path(
        &[],
        &bin,
        &runtime,
        &[
            ("HYDE_UPDATE_MANAGER_TIMEOUT_MS", "150"),
            ("HYDE_UPDATE_TOTAL_TIMEOUT_MS", "1000"),
        ],
    );
    let elapsed = start.elapsed();

    assert!(output.status.success());
    assert!(elapsed.as_secs_f64() < 1.5, "took {elapsed:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\u{f0baf} 1\", \"tooltip\": \"Updates 1\\npacman: 0\\nflatpak: 1\", \"class\": \"updates\"}\n"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("pacman: timed out"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn timeout_kills_process_group_descendants_without_exec() {
    let root = temp_dir("timeout-group");
    let bin = root.join("bin");
    let runtime = root.join("run");
    let pid_file = root.join("descendant.pid");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    // The manager script does not exec sleep: its child shell records its pid
    // and execs sleep, leaving a descendant in the manager's process group
    // that inherits the pipes.
    write_fake_command(
        &bin,
        "pacman",
        &format!(
            "/bin/sh -c 'echo $$ > \"{}\"; exec /bin/sleep 5'",
            pid_file.display()
        ),
    );
    write_fake_command(
        &bin,
        "flatpak",
        "printf 'Application\\tVersion\\norg.foo.Bar\\t2.0\\n'",
    );

    let start = Instant::now();
    let output = run_with_path(
        &[],
        &bin,
        &runtime,
        &[
            ("HYDE_UPDATE_MANAGER_TIMEOUT_MS", "120"),
            ("HYDE_UPDATE_TOTAL_TIMEOUT_MS", "1000"),
        ],
    );
    let elapsed = start.elapsed();

    assert!(output.status.success());
    assert!(elapsed.as_secs_f64() < 0.5, "took {elapsed:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\u{f0baf} 1\", \"tooltip\": \"Updates 1\\npacman: 0\\nflatpak: 1\", \"class\": \"updates\"}\n"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("pacman: timed out"));

    let pid = fs::read_to_string(&pid_file)
        .expect("descendant should record its pid")
        .trim()
        .parse::<u32>()
        .expect("descendant pid should be numeric");
    let mut exited = false;
    for _ in 0..100 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next());
        if stat.is_empty() || matches!(state, Some("Z") | Some("X")) {
            exited = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !exited {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
    assert!(exited, "descendant process {pid} survived timeout");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn child_with_lingering_stdout_holder_is_reported_as_failure() {
    let root = temp_dir("timeout-lingering-stdout");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    // The manager exits successfully after printing its result, but leaves a
    // background helper holding stdout open past the bounded drain window.
    write_fake_command(
        &bin,
        "pacman",
        "printf 'pkg 1 -> 2\\n'; /bin/sleep 0.4 & exit 0",
    );

    let count = run_with_path(
        &["pm", "--pm", "pacman", "count-updates"],
        &bin,
        &runtime,
        &[],
    );
    assert_eq!(count.status.code(), Some(1));
    assert!(count.stdout.is_empty());
    let err = String::from_utf8_lossy(&count.stderr);
    assert!(err.contains("did not close its output streams"), "{err}");

    let status = run_with_path(&[], &bin, &runtime, &[]);
    assert!(status.status.success());
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        "{\"text\": \"\", \"tooltip\": \"\u{f058} Packages are up to date\", \"class\": \"up-to-date\"}\n"
    );
    let status_err = String::from_utf8_lossy(&status.stderr);
    assert!(
        status_err.contains("pacman: pacman did not close its output streams"),
        "{status_err}"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn escaped_pipe_holder_does_not_block_past_timeout() {
    let root = temp_dir("timeout-pipe");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();

    // The setsid descendant escapes the manager's process group but keeps the
    // stdout/stderr pipes open; the reader drain must still be bounded.
    write_fake_command(
        &bin,
        "pacman",
        "/usr/bin/setsid /bin/sh -c '/bin/sleep 0.8' &\nexec /bin/sleep 0.8",
    );

    let start = Instant::now();
    let output = run_with_path(
        &[],
        &bin,
        &runtime,
        &[
            ("HYDE_UPDATE_MANAGER_TIMEOUT_MS", "120"),
            ("HYDE_UPDATE_TOTAL_TIMEOUT_MS", "1000"),
        ],
    );
    let elapsed = start.elapsed();

    assert!(output.status.success());
    assert!(elapsed.as_secs_f64() < 0.5, "took {elapsed:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\", \"tooltip\": \"\u{f058} Packages are up to date\", \"class\": \"up-to-date\"}\n"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("pacman: timed out"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn status_serves_stale_cache_and_revalidates_in_background() {
    let root = temp_dir("swr");
    let bin = root.join("bin");
    let runtime = root.join("run");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(runtime.join("hyde")).unwrap();

    // Local DB says 1 update; the fresh sync (checkupdates) finds 2, one of
    // them published after the last sync.
    write_fake_command(&bin, "pacman", "printf 'linux 6.1 -> 6.2\n'");
    write_fake_command(
        &bin,
        "checkupdates",
        "printf 'linux 6.1 -> 6.2\nvim 1 -> 2\n'",
    );
    // Stale cache from long ago with a different count.
    fs::write(
        runtime.join("hyde/update_info.json"),
        "{\"managers\": [{\"name\": \"pacman\", \"count\": 5}], \"updated_at\": 1}",
    )
    .unwrap();

    let output = run_with_path(&["status"], &bin, &runtime, &[]);
    assert!(output.status.success());
    // The stale value is printed immediately, without waiting for the sync.
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"text\": \"\u{f0baf} 5\", \"tooltip\": \"Updates 5\\npacman: 5\", \"class\": \"updates\"}\n"
    );

    // The detached background refresh rewrites the cache with fresh counts.
    let cache_path = runtime.join("hyde/update_info.json");
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let cached = fs::read_to_string(&cache_path).unwrap();
        // The cache is written before the refresh signals Waybar and
        // drops its lock, so wait for both before asserting.
        if cached.contains("\"count\": 2") && !runtime.join("hyde/update_refresh.lock").exists() {
            break;
        }
        assert!(Instant::now() < deadline, "cache never refreshed: {cached}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Lock is released after the refresh.
    assert!(!runtime.join("hyde/update_refresh.lock").exists());

    fs::remove_dir_all(root).unwrap();
}
