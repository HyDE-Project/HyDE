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
    assert_eq!(
        cached,
        "{\"managers\": [{\"name\": \"pacman\", \"count\": 2}, {\"name\": \"yay\", \"count\": 0}, {\"name\": \"flatpak\", \"count\": 1}]}"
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

    let unsupported = run_with_path(&["pm", "upgrade"], &bin, &runtime, &[]);
    assert_eq!(unsupported.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("read-only"));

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
