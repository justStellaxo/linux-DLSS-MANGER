//! What the logs of a game run prove. Every run started with a profile gets a private folder with
//! a small record and the logs of the components that can write one.
//!
//! A missing entry is never read as "inactive" and a set variable is never read as "active".
use crate::{profile, storage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

mod compare;
mod logs;
#[cfg(test)]
mod tests;
pub use compare::{Check, State};
#[cfg(test)]
pub use logs::Fact;
pub use logs::{Confidence, Finding};

type Env = BTreeMap<String, String>;

/// Runs kept per game, the new one included.
const KEEP: usize = 5;
/// Bytes read from the start and from the end of a log. The middle of a larger one is skipped.
const HALF: u64 = 2 * 1024 * 1024;
const RECORD: &str = "run.json";
const PRESENT_LOG: &str = "nvpresent.log";

/// How much a run writes to its logs. Part of a profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Off,
    /// DXVK-NVAPI at `info`: a few lines at the start and when settings are asked for.
    #[default]
    Basic,
    /// Also NVIDIA's debug log for Smooth Motion.
    Detail,
}

/// What is known about a run before it starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub game: String,
    pub root: PathBuf,
    pub profile: String,
    pub started_ms: i64,
    pub level: Level,
    /// Variables of the profile, without anything inherited from the user's environment.
    pub requested: Env,
    /// Steam app id and program names, to find this run in logs that all games share.
    pub steam: Option<String>,
    pub programs: Vec<String>,
    /// Where the Vulkan layers of the third-party projects keep their own logs.
    pub state_home: Option<PathBuf>,
}

pub struct Request<'a> {
    pub data: &'a Path,
    pub root: &'a Path,
    pub game: &'a str,
    pub profile: &'a str,
    pub level: Level,
    pub requested: &'a Env,
    pub argv: &'a [OsString],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    Read,
    /// Too large, the middle was skipped.
    Partly,
    Missing,
    Empty,
    /// Last written before the run started.
    Older,
    Unreadable,
    /// There is a log, but no documented format to read it by.
    NotEvaluated,
}
#[derive(Clone, Debug)]
pub struct Source {
    pub name: &'static str,
    pub path: PathBuf,
    pub state: SourceState,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub record: Record,
    /// Position of this run, 0 is the newest one.
    pub index: usize,
    pub total: usize,
    pub checks: Vec<Check>,
    pub findings: Vec<Finding>,
    pub sources: Vec<Source>,
}

/// Creates the folder of a run and returns the variables that send the logs there.
///
/// Returns nothing if the profile requests nothing or does not want logs. Variables that the user
/// has set are left alone. `inherited` looks up the environment of the launcher.
#[allow(dead_code)] // Until the launcher and the game page call it.
pub fn begin(
    request: &Request,
    inherited: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Option<Env>> {
    if request.level == Level::Off || request.requested.is_empty() {
        return Ok(None);
    }
    // The path must be the same inside Steam's container, where links to other places may be missing.
    let data = request.data.canonicalize()?;
    let folder = data.join("evidence").join(profile::id(request.root));
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    ensure!(
        is_real_dir(&data.join("evidence")) && is_real_dir(&folder),
        "Der Ordner für Laufprotokolle ist eine Verknüpfung"
    );
    let started_ms = chrono::Local::now().timestamp_millis();
    let dir = new_dir(&folder, started_ms)?;
    let env = variables(request, &dir, inherited)?;
    let text = |key: &str| inherited(key).and_then(|v| v.into_string().ok());
    let absolute = |key: &str| {
        inherited(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let record = Record {
        game: request.game.into(),
        root: request.root.into(),
        profile: request.profile.into(),
        started_ms,
        level: request.level,
        requested: request.requested.clone(),
        // The layers name a game by the same two variables, 0 stands for "not from Steam".
        steam: ["SteamAppId", "SteamGameId"]
            .iter()
            .filter_map(|k| text(k))
            .map(|v| v.trim().to_owned())
            .find(|v| v.parse::<u64>().is_ok_and(|n| n != 0)),
        programs: programs(request.argv),
        state_home: absolute("XDG_STATE_HOME")
            .or_else(|| absolute("HOME").map(|h| h.join(".local/state"))),
    };
    storage::save(&dir.join(RECORD), &record)?;
    // Old logs only cost space. A failure here must not keep the game from starting.
    for old in run_dirs(&folder)?.into_iter().skip(KEEP) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(Some(env))
}

fn new_dir(folder: &Path, started_ms: i64) -> Result<PathBuf> {
    for n in 0..100 {
        let dir = folder.join(format!("{started_ms:013}-{}-{n:02}", std::process::id()));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("Kein freier Ordner für das Laufprotokoll")
}

fn variables(
    request: &Request,
    dir: &Path,
    inherited: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Env> {
    let path = dir
        .to_str()
        .context("Der Pfad für Laufprotokolle enthält ungültige Zeichen")?;
    // DXVK-NVAPI is a Windows library, but a Unix path works: Wine's `RtlGetFullPathName_UEx` treats
    // a leading "/" as one and finds the drive for it (ValveSoftware/wine, dlls/ntdll/path.c,
    // proton_10.0 b8fdff8e and proton_11.0 957ac7cf).
    let mut wanted = vec![
        ("DXVK_NVAPI_LOG_LEVEL", "info".to_owned()),
        ("DXVK_NVAPI_LOG_PATH", path.to_owned()),
    ];
    if smooth_motion(request.requested) {
        // The Smooth Motion layer is a Linux library and takes the path of a file.
        wanted.push(("NVPRESENT_LOG_FILE", format!("{path}/{PRESENT_LOG}")));
        if request.level == Level::Detail {
            wanted.push(("NVPRESENT_LOG_LEVEL", "4".into()));
        }
    }
    let mut env = Env::new();
    for (key, value) in wanted {
        if inherited(key).is_none_or(|v| v.is_empty()) && !request.requested.contains_key(key) {
            env.insert(key.into(), value);
        }
    }
    let home = inherited("HOME").map(PathBuf::from);
    if !shared_with_container(dir, home.as_deref()) && !path.contains(':') {
        const SHARE: &str = "PRESSURE_VESSEL_FILESYSTEMS_RW";
        let old = inherited(SHARE).and_then(|v| v.into_string().ok());
        let old = old.filter(|v| !v.is_empty());
        env.insert(
            SHARE.into(),
            old.map_or(path.into(), |v| format!("{v}:{path}")),
        );
    }
    Ok(env)
}
fn smooth_motion(requested: &Env) -> bool {
    requested.contains_key("NVPRESENT_ENABLE_SMOOTH_MOTION")
}
/// Folders that Steam's container shows to a game without being asked, from "Sharing directories with
/// the container" in ValveSoftware/steam-runtime, doc/steamlinuxruntime-known-issues.md.
fn shared_with_container(dir: &Path, home: Option<&Path>) -> bool {
    ["/home", "/media", "/mnt", "/opt", "/run/media", "/srv"]
        .iter()
        .map(Path::new)
        .chain(home.filter(|h| h.parent().is_some()))
        .any(|shared| dir.starts_with(shared))
}
/// Names a layer may log for this game: every `.exe` in the command, else the program itself.
fn programs(argv: &[OsString]) -> Vec<String> {
    let name = |arg: &OsStr| {
        let arg = arg.to_string_lossy();
        arg.rsplit(['/', '\\']).next().unwrap_or(&arg).to_owned()
    };
    let exe: Vec<_> = argv
        .iter()
        .map(|a| name(a))
        .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .collect();
    if exe.is_empty() {
        argv.first().map(|a| name(a)).into_iter().collect()
    } else {
        exe
    }
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}
/// Folders of runs, newest first. Links and foreign names are skipped.
fn run_dirs(folder: &Path) -> Result<Vec<PathBuf>> {
    let list = match fs::read_dir(folder) {
        Ok(list) => list,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e).context("Der Ordner mit den Laufprotokollen ist nicht lesbar"),
    };
    let mut dirs: Vec<_> = list
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let mut parts = name.to_str().unwrap_or_default().split('-');
            let number = |p: Option<&str>| {
                p.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            };
            number(parts.next())
                && number(parts.next())
                && number(parts.next())
                && parts.next().is_none()
        })
        .map(|e| e.path())
        .filter(|p| is_real_dir(p))
        .collect();
    dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    Ok(dirs)
}

/// Opens a regular file and refuses a link in its place.
fn open_plain(path: &Path) -> std::io::Result<fs::File> {
    const O_NONBLOCK: i32 = 0o4000;
    const O_NOFOLLOW: i32 = if cfg!(any(target_arch = "aarch64", target_arch = "arm")) {
        0o100000
    } else {
        0o400000
    };
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK | O_NOFOLLOW)
        .open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(std::io::Error::other("Keine reguläre Datei"))
    }
}

/// Complete lines of a log. Two parts if the middle of a large file was skipped.
struct Text {
    parts: Vec<String>,
}
fn read_log(path: &Path, since: i64) -> Result<Text, SourceState> {
    let mut file = open_plain(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => SourceState::Missing,
        _ => SourceState::Unreadable,
    })?;
    let meta = file.metadata().map_err(|_| SourceState::Unreadable)?;
    if meta.len() == 0 {
        return Err(SourceState::Empty);
    }
    if meta.mtime() < since {
        return Err(SourceState::Older);
    }
    let mut part = |start: Option<u64>| -> std::io::Result<String> {
        let mut bytes = Vec::new();
        if let Some(start) = start {
            file.seek(SeekFrom::Start(start))?;
        }
        let limit = if start.is_none() && meta.len() <= 2 * HALF {
            2 * HALF
        } else {
            HALF
        };
        (&mut file).take(limit).read_to_end(&mut bytes)?;
        // The last line may still be growing, and a part that starts in the middle starts in a line.
        let end = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |n| n + 1);
        let begin = match start {
            Some(_) => bytes
                .iter()
                .position(|b| *b == b'\n')
                .map_or(end, |n| n + 1),
            None => 0,
        };
        Ok(String::from_utf8_lossy(&bytes[begin.min(end)..end]).into_owned())
    };
    let parts = part(None).and_then(|head| {
        Ok(if meta.len() > 2 * HALF {
            vec![head, part(Some(meta.len() - HALF))?]
        } else {
            vec![head]
        })
    });
    Ok(Text {
        parts: parts.map_err(|_| SourceState::Unreadable)?,
    })
}

/// Reads one run of a game, 0 is the newest. `None` if there is no such run.
#[allow(dead_code)] // Until the launcher and the game page call it.
pub fn report(data: &Path, root: &Path, index: usize) -> Result<Option<Report>> {
    let base = data.join("evidence");
    let folder = base.join(profile::id(root));
    if [&base, &folder]
        .iter()
        .any(|p| fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
    {
        anyhow::bail!("Der Ordner für Laufprotokolle ist eine Verknüpfung oder Datei");
    }
    let dirs = run_dirs(&folder)?;
    let Some(dir) = dirs.get(index) else {
        return Ok(None);
    };
    let record = record(dir)?;
    ensure!(
        record.root == root,
        "Das Laufprotokoll gehört zu einem anderen Spiel"
    );
    // A later run of the same game ends the time in which shared logs can belong to this one.
    let until = index
        .checked_sub(1)
        .and_then(|n| self::record(&dirs[n]).ok())
        .map(|r| r.started_ms.div_euclid(1000));
    let mut report = evaluate(dir, record, until);
    report.index = index;
    report.total = dirs.len();
    Ok(Some(report))
}
fn record(dir: &Path) -> Result<Record> {
    const LIMIT: u64 = 256 * 1024;
    let read = || -> Result<Record> {
        let mut bytes = Vec::new();
        open_plain(&dir.join(RECORD))?
            .take(LIMIT)
            .read_to_end(&mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    read().context("Die Angaben zu diesem Lauf sind nicht lesbar")
}

fn evaluate(dir: &Path, record: Record, until: Option<i64>) -> Report {
    let since = record.started_ms.div_euclid(1000);
    let mut findings = Vec::new();
    let mut sources = Vec::new();
    // 32-bit games load nvapi.dll, so usually only one of the two exists.
    let mut nvapi = Vec::new();
    for name in ["nvapi64.log", "nvapi.log"] {
        let path = dir.join(name);
        let state = read_log(&path, since).map_or_else(
            |state| state,
            |text| {
                findings.extend(logs::nvapi(&text.parts, &path, since));
                read_state(&text)
            },
        );
        nvapi.push(Source {
            name: "DXVK-NVAPI",
            path,
            state,
        });
    }
    if nvapi.iter().any(|s| s.state != SourceState::Missing) {
        nvapi.retain(|s| s.state != SourceState::Missing);
    } else {
        nvapi.truncate(1);
    }
    sources.extend(nvapi);
    if smooth_motion(&record.requested) {
        let path = dir.join(PRESENT_LOG);
        // NVIDIA documents the variable, but no line of the log.
        let state =
            read_log(&path, since).map_or_else(|state| state, |_| SourceState::NotEvaluated);
        sources.push(Source {
            name: "NVIDIA Smooth Motion",
            path,
            state,
        });
    }
    let window = logs::Window {
        since,
        until,
        steam: record.steam.as_deref(),
        programs: &record.programs,
    };
    for layer in [&logs::VFG, &logs::HDR] {
        if !compare::wants(&record.requested, layer.switch) {
            continue;
        }
        let Some(state_home) = &record.state_home else {
            continue;
        };
        let path = state_home.join(layer.name).join("layer.log");
        // The layer sets a full log aside when the next program starts, even if a game still writes to it.
        let old = path.with_extension("log.1");
        let mut parts = Vec::new();
        for (path, kept) in [(old, true), (path, false)] {
            let state = read_log(&path, since).map_or_else(
                |state| state,
                |text| {
                    let state = read_state(&text);
                    parts.extend(text.parts.into_iter().map(|t| (t, path.clone())));
                    state
                },
            );
            if !kept || matches!(state, SourceState::Read | SourceState::Partly) {
                sources.push(Source {
                    name: layer.name,
                    path,
                    state,
                });
            }
        }
        for (text, path) in &parts {
            findings.extend(logs::layer(text, path, layer, &window));
        }
    }
    Report {
        checks: compare::compare(&record.requested, &findings),
        record,
        findings,
        sources,
        ..Default::default()
    }
}
fn read_state(text: &Text) -> SourceState {
    match text.parts.len() {
        1 => SourceState::Read,
        _ => SourceState::Partly,
    }
}
