//! One parseable line per core start: who raised it, from which session, when.

use crate::paths::Paths;
use serde_json::{Value, json};
use std::io::{Read, Write};

const JOURNAL: &str = "core-starts.jsonl";

/// Appends one line for this process's start. Best effort: the caller decides what a
/// failed record means; the core serves either way.
pub fn record(paths: &Paths) -> std::io::Result<()> {
    let target = paths.state.join(JOURNAL);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&target)?;
    let line = serde_json::to_string(&facts()).map_err(std::io::Error::other)?;
    writeln!(file, "{line}")?;
    Ok(())
}

/// The newest line that parses; a journal without one says nothing.
pub fn latest(paths: &Paths) -> Option<Value> {
    let mut text = String::new();
    std::fs::File::open(paths.state.join(JOURNAL)).ok()?.read_to_string(&mut text).ok()?;
    text.lines().rev().filter_map(|line| serde_json::from_str(line).ok()).next()
}

fn facts() -> Value {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default();
    let ppid = unsafe { libc::getppid() };
    let session = crate::platform::login_session().map(|s| json!({"id": s.id, "user": s.user, "gui": s.gui}));
    #[cfg(target_os = "macos")]
    let via_launchd =
        std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(crate::platform::macos_launchd::SENTINEL));
    #[cfg(not(target_os = "macos"))]
    let via_launchd = false;
    let from_ssh = std::env::var_os("HC_STARTED_SSH").is_some() || std::env::var_os("SSH_CONNECTION").is_some();
    json!({"ts_ms": ts_ms, "pid": std::process::id(), "ppid": ppid, "via_launchd": via_launchd, "from_ssh": from_ssh, "session": session})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;

    fn scratch() -> Paths {
        let dir = crate::test_tmp().join(format!("journal-{}", crate::platform::random_hex()));
        std::fs::create_dir_all(&dir).unwrap();
        Paths {
            state: dir.clone(),
            config: dir.join("config.toml"),
            socket: dir.join("core.sock"),
            holder_socket: dir.join("holder.sock"),
        }
    }

    #[test]
    fn latest_reads_the_newest_valid_line_and_survives_a_broken_tail() {
        let paths = scratch();
        std::fs::write(paths.state.join(JOURNAL), "{\"n\":1}\nnot-json\n{\"n\":3}\n").unwrap();
        assert_eq!(latest(&paths), Some(serde_json::json!({"n": 3})));
        std::fs::write(paths.state.join(JOURNAL), "garbage\n").unwrap();
        assert!(latest(&paths).is_none(), "a journal without a valid line says nothing");
    }

    #[test]
    fn a_recorded_start_is_one_parseable_line_naming_its_facts() {
        let paths = scratch();
        record(&paths).unwrap();
        let text = std::fs::read_to_string(paths.state.join(JOURNAL)).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 1, "one start leaves one line");
        let raw: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        for key in ["ts_ms", "pid", "ppid", "via_launchd", "from_ssh", "session"] {
            assert!(raw.get(key).is_some(), "the stage names this fact: {key}");
        }
        assert_eq!(raw["pid"].as_u64(), Some(std::process::id() as u64), "the line names the core it describes");
    }
}
