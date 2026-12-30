//! Where a scan reads from.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Arguments of the `nvidia-smi` calls whose output [`Sources`] expects.
pub const SMI_QUERY: &[&str] = &[
    "--query-gpu=index,pci.bus_id,name,driver_version,memory.total",
    "--format=csv,noheader,nounits",
];
pub const SMI_P2P_READ: &[&str] = &["topo", "-p2p", "r"];
pub const SMI_P2P_WRITE: &[&str] = &["topo", "-p2p", "w"];
/// Arguments of the `journalctl` call. Plain text output is understood as well.
pub const JOURNAL: &[&str] = &[
    "-k",
    "-b",
    "-o",
    "json",
    "--output-fields=MESSAGE",
    "--no-pager",
];

const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT: u64 = 1 << 20;
const MAX_LINE: u64 = 1 << 16;

/// Input of [`crate::scan`]. Point the roots at a fake tree for tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sources {
    /// Root of sysfs, normally `/sys`.
    pub sys: PathBuf,
    /// Root of procfs, normally `/proc`.
    pub proc: PathBuf,
    /// Root of everything else, normally `/`.
    pub root: PathBuf,
    /// Kernel log of this boot, JSON lines or plain text. `None` means it could
    /// not be obtained, an empty string that nothing was visible.
    pub kernel_log: Option<String>,
    /// Output of `nvidia-smi` with [`SMI_QUERY`].
    pub smi_query: Option<String>,
    /// Output of `nvidia-smi` with [`SMI_P2P_READ`].
    pub smi_p2p_read: Option<String>,
    /// Output of `nvidia-smi` with [`SMI_P2P_WRITE`].
    pub smi_p2p_write: Option<String>,
    /// Seconds since the Unix epoch.
    pub taken_at: u64,
}

impl Sources {
    /// A tree below `root` with `sys` and `proc` inside and no command output.
    pub fn below(root: &Path) -> Self {
        Self {
            sys: root.join("sys"),
            proc: root.join("proc"),
            root: root.to_owned(),
            kernel_log: None,
            smi_query: None,
            smi_p2p_read: None,
            smi_p2p_write: None,
            taken_at: 0,
        }
    }

    /// The running machine. Needs no privileges and no network. Calls
    /// `journalctl` and, if an NVIDIA module is loaded and no card sleeps,
    /// `nvidia-smi`. Can take several seconds, so keep it off a UI thread.
    pub fn live() -> Self {
        let mut sources = Self::below(Path::new("/"));
        sources.taken_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        sources.kernel_log = run("journalctl", JOURNAL, true);
        // nvidia-smi would load the module or wake a card that is powered down.
        let loaded = ["nvidia", "nvidia_rs"]
            .iter()
            .any(|m| sources.sys.join("module").join(m).is_dir());
        if loaded && !crate::scan::any_nvidia_card_asleep(&sources.sys) {
            sources.smi_query = run("nvidia-smi", SMI_QUERY, false);
            if sources
                .smi_query
                .as_ref()
                .is_some_and(|s| s.lines().count() > 1)
            {
                sources.smi_p2p_read = run("nvidia-smi", SMI_P2P_READ, false);
                sources.smi_p2p_write = run("nvidia-smi", SMI_P2P_WRITE, false);
            }
        }
        sources
    }
}

/// `None` if the program is missing, fails or does not finish in time. A
/// partial log would lack the decisive last lines, so it is dropped as well.
fn run(program: &str, args: &[&str], log: bool) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let text = if log { filter_log(out) } else { read_all(out) };
        let _ = send.send(text);
    });
    let deadline = Instant::now() + TIMEOUT;
    let text = receive.recv_timeout(TIMEOUT).ok().flatten();
    while Instant::now() < deadline {
        match child.try_wait() {
            // Without permission journalctl may exit with an error and print nothing.
            Ok(Some(status)) => return text.filter(|t| status.success() || (log && t.is_empty())),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    // No blocking wait: a process stuck in the driver cannot be killed.
    let _ = child.kill();
    let _ = child.try_wait();
    None
}

fn read_all(out: impl Read) -> Option<String> {
    let mut raw = Vec::new();
    out.take(MAX_OUTPUT).read_to_end(&mut raw).ok()?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

/// Keeps the first line as proof that the log is readable, and what matters here.
fn filter_log(out: impl Read) -> Option<String> {
    let mut reader = BufReader::new(out);
    let mut kept = String::new();
    let mut raw = Vec::new();
    loop {
        raw.clear();
        let read = reader
            .by_ref()
            .take(MAX_LINE)
            .read_until(b'\n', &mut raw)
            .ok()?;
        if read == 0 {
            return Some(kept);
        }
        let line = String::from_utf8_lossy(&raw);
        if kept.is_empty()
            || ["_unlock: ", "PM: suspend", "PM: hibernat"]
                .iter()
                .any(|w| line.contains(w))
        {
            kept.push_str(line.trim_end());
            kept.push('\n');
        }
        if kept.len() as u64 > 16 * MAX_OUTPUT {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_first_and_relevant_log_lines() {
        let log =
            "first\nnoise\npci 0000:01:00.0: gpu_unlock: unlocked\nPM: suspend entry (deep)\n";
        assert_eq!(
            filter_log(log.as_bytes()).unwrap(),
            log.replace("noise\n", "")
        );
        assert_eq!(filter_log(&b""[..]).unwrap(), "");
    }

    #[test]
    fn commands_are_bounded() {
        assert_eq!(run("printf", &["a"], false).as_deref(), Some("a"));
        assert_eq!(run("false", &[], false), None);
        assert_eq!(run("/nonexistent/program", &[], false), None);
        let start = Instant::now();
        assert_eq!(run("sleep", &["60"], false), None);
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}
