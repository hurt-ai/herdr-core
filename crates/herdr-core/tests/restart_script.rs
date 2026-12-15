#![cfg(unix)]
//! `scripts/restart-core.sh` runs `<config>/herdr-core/after-restart` after the restart it asked for succeeded,
//! and never lets that file change the answer of the restart.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder with a fake core executable that records its arguments and exits with `code`, and a config folder.
struct Run {
    root: PathBuf,
}

impl Run {
    fn new(code: i32) -> Run {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "hc-restart-script-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("config/herdr-core")).unwrap();
        let exe = root.join("core");
        fs::write(&exe, format!("#!/bin/sh\necho \"$@\" > \"{}/args\"\nexit {code}\n", root.display())).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        Run { root }
    }

    fn hook(&self, body: &str) {
        let hook = self.root.join("config/herdr-core/after-restart");
        fs::write(&hook, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The script's exit code and what it printed on stderr.
    fn restart(&self, extra: &[&str]) -> (i32, String) {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/restart-core.sh");
        let done = Command::new("sh")
            .arg(script)
            .arg(self.root.join("core"))
            .args(extra)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("HOME", &self.root)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        (done.status.code().unwrap(), String::from_utf8_lossy(&done.stderr).into_owned())
    }

    fn ran(&self) -> bool {
        self.root.join("hook-ran").exists()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_hook_runs_after_a_restart_that_succeeded() {
    let run = Run::new(0);
    run.hook(&format!("touch \"{}/hook-ran\"", run.root.display()));
    let (code, _) = run.restart(&["--fresh"]);
    assert_eq!(code, 0);
    assert!(run.ran(), "the hook did not run");
    assert_eq!(fs::read_to_string(run.root.join("args")).unwrap().trim(), "server restart --fresh");
}

#[test]
fn the_hook_does_not_run_after_a_restart_that_failed_and_its_code_is_kept() {
    let run = Run::new(3);
    run.hook(&format!("touch \"{}/hook-ran\"", run.root.display()));
    let (code, _) = run.restart(&[]);
    assert_eq!(code, 3);
    assert!(!run.ran(), "the hook ran after a failed restart");
}

#[test]
fn a_hook_that_fails_does_not_change_the_answer_of_the_restart_but_says_so() {
    let run = Run::new(0);
    run.hook("exit 7");
    let (code, said) = run.restart(&[]);
    assert_eq!(code, 0, "a failing hook must not fail the restart");
    assert!(said.contains("after-restart") && said.contains('7'), "stderr: {said}");
}

#[test]
fn with_no_hook_the_restart_is_as_it_was() {
    let run = Run::new(0);
    let (code, said) = run.restart(&[]);
    assert_eq!((code, said.as_str()), (0, ""));
}

#[test]
fn a_hook_that_is_not_executable_is_left_alone() {
    let run = Run::new(0);
    let hook = run.root.join("config/herdr-core/after-restart");
    fs::write(&hook, format!("#!/bin/sh\ntouch \"{}/hook-ran\"\n", run.root.display())).unwrap();
    let (code, _) = run.restart(&[]);
    assert_eq!(code, 0);
    assert!(!run.ran());
}
