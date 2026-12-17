//! One parseable line per core start: who raised it, from which session, when.

use crate::paths::Paths;
use serde_json::{Value, json};
use std::io::{Read, Seek, Write};
use std::path::Path;

const JOURNAL: &str = "core-starts.jsonl";
/// The bound that keeps every status read cheap and the history finite.
const MAX_JOURNAL_BYTES: u64 = 64 * 1024;
/// When the bound is hit, only the newest starts are kept.
const KEEP_JOURNAL_LINES: usize = 200;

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
    drop(file);
    trim_to_limit(&target)
}

/// The newest line that parses; a journal without one says nothing. Reads only the
/// bounded tail, so a status query never loads the whole history.
pub fn latest(paths: &Paths) -> Option<Value> {
    let mut file = std::fs::File::open(paths.state.join(JOURNAL)).ok()?;
    let size = file.metadata().ok()?.len();
    let from = size.saturating_sub(MAX_JOURNAL_BYTES);
    file.seek(std::io::SeekFrom::Start(from)).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    let text = String::from_utf8_lossy(&tail).into_owned();
    let mut lines: Vec<&str> = text.lines().collect();
    if from > 0 {
        lines.drain(..1); // the first line may be cut mid-line
    }
    lines.into_iter().rev().filter_map(|line| serde_json::from_str(line).ok()).next()
}

fn facts() -> Value {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default();
    let ppid = crate::platform::parent_pid();
    let session = crate::platform::login_session().map(|s| json!({"id": s.id, "user": s.user, "gui": s.gui}));
    #[cfg(target_os = "macos")]
    let via_launchd =
        std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(crate::platform::macos_launchd::SENTINEL));
    #[cfg(not(target_os = "macos"))]
    let via_launchd = false;
    let from_ssh = std::env::var_os("HC_STARTED_SSH").is_some() || std::env::var_os("SSH_CONNECTION").is_some();
    json!({"ts_ms": ts_ms, "pid": std::process::id(), "ppid": ppid, "via_launchd": via_launchd, "from_ssh": from_ssh, "session": session})
}

/// Rewrites the journal to its newest lines once it grows past the bound.
fn trim_to_limit(path: &Path) -> std::io::Result<()> {
    if std::fs::metadata(path)?.len() <= MAX_JOURNAL_BYTES {
        return Ok(());
    }
    let text = std::fs::read_to_string(path)?;
    let lines: Vec<&str> = text.lines().collect();
    let keep = &lines[lines.len().saturating_sub(KEEP_JOURNAL_LINES)..];
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, keep.join("\n") + "\n")?;
    std::fs::rename(&tmp, path)?;
    Ok(())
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

    #[test]
    fn the_journal_stays_bounded_as_starts_accumulate() {
        let paths = scratch();
        let line = |i: usize| format!("{{\"n\":{},\"pad\":\"{}\"}}\n", i, "p".repeat(280));
        std::fs::write(paths.state.join(JOURNAL), (0..600).map(line).collect::<String>()).unwrap();
        record(&paths).unwrap();
        let size = std::fs::metadata(paths.state.join(JOURNAL)).unwrap().len();
        assert!(size <= MAX_JOURNAL_BYTES + 512, "the journal must stay bounded, got {size} bytes");
        let newest = latest(&paths).expect("the recorded start stays readable after trimming");
        assert_eq!(newest["pid"].as_u64(), Some(std::process::id() as u64), "the newest line names this start");
    }

    #[test]
    fn latest_reads_the_tail_when_the_file_is_longer_than_the_bound() {
        let paths = scratch();
        let line = |i: usize| format!("{{\"n\":{},\"pad\":\"{}\"}}\n", i, "p".repeat(280));
        std::fs::write(paths.state.join(JOURNAL), (0..600).map(line).collect::<String>()).unwrap();
        assert_eq!(latest(&paths).and_then(|rec| rec.get("n").and_then(|n| n.as_u64())), Some(599));
    }
}
