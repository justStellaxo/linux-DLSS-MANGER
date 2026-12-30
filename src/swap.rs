use crate::{
    catalog::{self, Item, hash},
    confirm,
    library::{self, Family, SteamUpdate, component, entries, family},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

mod cleanup;
mod damaged;
mod moved;
pub mod rules;
pub use cleanup::{Backup, backups, remove};
pub use damaged::{Damaged, damaged, damaged_for, release};
pub use moved::{Moved, Place, Search, decline, elsewhere, moved, place, transfer, transferable};

/// Backups are being written, no game file has been touched yet.
const PREPARING: &str = "Vorbereitung";
const SWITCHING: &str = "Wechsel läuft";
const RESTORING: &str = "Wiederherstellung läuft";
const APPLIED: &str = "Angewendet";
const RESTORED: &str = "Wiederhergestellt";
const CLOSED: &str = "Abgeschlossen";
/// Followed by the files.
pub const UPDATED: &str = "Steam hat das Spiel seit dem DLL-Wechsel aktualisiert. Vielleicht gehört die jetzige Datei schon zum Update, dann wäre das gesicherte Original zu alt. Am sichersten zuerst in Steam die Spieldateien auf Fehler überprüfen lassen. Bleibt diese Frage danach, gehört die Datei zum Spiel. Betroffen:";

/// An empty checksum means that there is no file. Only native libraries are added or removed.
#[derive(Clone, Debug)]
pub struct Change {
    pub path: PathBuf,
    pub before: Item,
    pub after: Item,
}
#[derive(Clone, Serialize, Deserialize)]
struct Row {
    relative: PathBuf,
    /// Checksums. Empty if there was or will be no file.
    old: String,
    new: String,
    /// No longer ours: replaced by a game update, missing, or given up by the user.
    #[serde(default)]
    closed: bool,
    /// Part of a series of swaps that is over. See `settle`.
    #[serde(default)]
    settled: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub game: PathBuf,
    pub state: String,
    rows: Vec<Row>,
    /// What the last restore or close left as it was.
    #[serde(default)]
    pub note: String,
    /// The user has removed the copies. The journal still tells which file is the original.
    #[serde(default)]
    pub removed: bool,
    /// Grows with every swap, because the clock may be set back in between. Older versions wrote
    /// none, their swaps came before and follow the time in the folder name.
    #[serde(default)]
    order: u64,
    /// Steam's numbers of the game and the builds that this swap has found.
    #[serde(default)]
    steam: Builds,
    /// Folders with other games, although files there look like ours. See `moved`.
    #[serde(default)]
    other: Vec<PathBuf>,
}
/// See `library::Inventory::steam`.
type Builds = BTreeMap<u32, u64>;
impl Snapshot {
    pub fn files(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.relative.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Interrupted. The game may hold a mix of old and new files.
    pub fn open(&self) -> bool {
        self.state.contains("läuft")
    }
    /// The swap still counts, so its backup is needed to get back.
    pub fn live(&self) -> bool {
        self.open() || self.live_rows().next().is_some()
    }
    pub fn status(&self) -> &str {
        if self.state == APPLIED && !self.live() {
            "Durch spätere Wechsel erledigt"
        } else {
            &self.state
        }
    }
    /// Concerns this game. A program folder and the game folder above it are the same game.
    pub fn concerns(&self, game: &Path) -> bool {
        self.game.starts_with(game) || game.starts_with(&self.game)
    }
    /// Steam has installed another build since. Without numbers nothing points to that.
    fn updated(&self, now: &Builds) -> bool {
        self.steam
            .iter()
            .any(|(app, build)| *build > 0 && now.get(app).is_some_and(|n| *n > 0 && n != build))
    }
    fn counts(&self) -> bool {
        self.open() || self.state == APPLIED
    }
    fn live_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows
            .iter()
            .filter(|r| self.counts() && !r.closed && !r.settled)
    }
    /// Checksums of all files before the swap.
    pub fn before(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|r| r.old.as_str())
    }
    /// Checksums before and after the swap, for files that still depend on it.
    pub fn needed(&self) -> impl Iterator<Item = (&str, &str)> {
        let rows = self.rows.iter();
        rows.filter(|r| self.open() || self.live_rows().any(|l| l.relative == r.relative))
            .map(|r| (r.old.as_str(), r.new.as_str()))
    }
}
pub type History = Vec<(PathBuf, Snapshot)>;
/// The time in the name of a backup folder.
fn time(dir: &Path) -> Option<chrono::DateTime<chrono::Local>> {
    let name = dir.file_name()?.to_str()?;
    let utc = chrono::NaiveDateTime::parse_from_str(name, "%Y-%m-%d_%H-%M-%S_%f").ok()?;
    Some(utc.and_utc().into())
}
pub fn folders(data: &Path) -> Vec<PathBuf> {
    entries(&data.join("backups")).collect()
}
/// Local time of a backup, as exact as needed to tell it from the others. Other folder names
/// stay as they are.
pub fn title(dir: &Path, all: &[PathBuf]) -> String {
    let own = |f: &str| time(dir).map(|t| t.format(f).to_string());
    [
        "%d.%m.%Y %H:%M",
        "%d.%m.%Y %H:%M:%S",
        "%d.%m.%Y %H:%M:%S%.9f",
    ]
    .iter()
    .filter_map(|f| Some((f, own(f)?)))
    .find(|(f, text)| {
        let others = all.iter().filter(|d| d.file_name() != dir.file_name());
        let mut times = others.filter_map(|d| time(d));
        !times.any(|t| t.format(f).to_string() == *text)
    })
    .map_or_else(
        || dir.file_name().unwrap_or_default().to_string_lossy().into(),
        |(_, text)| text,
    )
}
/// Newest first.
pub fn snapshots(data: &Path) -> History {
    let mut list: Vec<_> = entries(&data.join("backups"))
        .filter_map(|dir| {
            let s: Snapshot = storage::load(&dir.join("journal.json")).ok()?;
            Some((dir, s))
        })
        .collect();
    list.sort_by(|a, b| (b.1.order, &b.0).cmp(&(a.1.order, &a.0)));
    settle(&mut list);
    list
}
/// Marks swaps whose file has since returned to its original or was replaced by an update that
/// a later swap started from. They say nothing about later files: a game update may well ship a version that was swapped in before.
///
/// This is derived on every read, so there is no step that an interruption could skip. Saving
/// a journal for another reason stores the mark, because then its state no longer tells.
fn settle(history: &mut History) {
    struct Series {
        original: String,
        current: String,
        rows: Vec<(usize, usize)>,
    }
    let mut series: BTreeMap<PathBuf, Series> = BTreeMap::new();
    let mut done = Vec::new();
    for (i, (_, s)) in history.iter().enumerate().rev() {
        for (n, row) in s.rows.iter().enumerate() {
            if row.closed || !(s.counts() || row.settled) {
                continue;
            }
            let path = s.game.join(&row.relative);
            let mut now = match series.remove(&path) {
                Some(known) if known.current == row.old => known,
                other => {
                    // This swap found another file, so an update had already ended the series.
                    done.extend(other.into_iter().flat_map(|c| c.rows));
                    Series {
                        original: row.old.clone(),
                        current: String::new(),
                        rows: vec![],
                    }
                }
            };
            now.current = row.new.clone();
            now.rows.push((i, n));
            if now.current == now.original && !s.open() {
                done.append(&mut now.rows)
            } else {
                series.insert(path, now);
            }
        }
    }
    for (i, n) in done {
        history[i].1.rows[n].settled = true
    }
}
/// Follows our own swaps back to the version the game had before them.
pub fn original(history: &History, path: &Path, current: &str) -> String {
    let mut series: Option<(&str, &str)> = None;
    for (_, s) in history.iter().rev() {
        for row in s.live_rows() {
            // An interrupted swap may not have reached this file.
            if s.game.join(&row.relative) != path || s.open() && row.old == current {
                continue;
            }
            let first = match series {
                Some((first, last)) if last == row.old => first,
                _ => &row.old,
            };
            series = Some((first, &row.new))
        }
    }
    match series {
        Some((first, last)) if last == current => first.into(),
        _ => current.into(),
    }
}
/// The game was updated after one of the swaps that lead from this file back to its original.
pub fn updated(history: &History, path: &Path, now: &Builds) -> bool {
    history
        .iter()
        .any(|(_, s)| s.updated(now) && s.live_rows().any(|r| s.game.join(&r.relative) == path))
}
/// Files with a swap that still counts, whatever they hold by now.
pub fn touched(history: &History, game: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = history
        .iter()
        .flat_map(|(_, s)| s.live_rows().map(|r| s.game.join(&r.relative)))
        .filter(|p| p.starts_with(game))
        .collect();
    paths.sort();
    paths.dedup();
    paths
}
/// Swapped files that cannot be read. Nobody can say that they are the originals.
pub fn unreadable(history: &History, game: &Path) -> Vec<PathBuf> {
    let mut paths = touched(history, game);
    paths.retain(|p| match p.symlink_metadata() {
        Ok(m) => m.is_file() && fs::File::open(p).is_err(),
        Err(e) => !matches!(e.raw_os_error(), Some(2 | 20)),
    });
    paths
}
/// Files that currently hold a version put there by the manager.
pub fn swapped(history: &History, game: &Path) -> Vec<PathBuf> {
    let mut paths = touched(history, game);
    paths.retain(|p| digest(p).is_ok_and(|sha| original(history, p, &sha) != sha));
    paths
}
fn digest(p: &Path) -> Result<String> {
    Ok(hash(&catalog::limited(fs::File::open(p)?)?))
}
fn native(p: &Path) -> bool {
    component(p).is_some_and(|k| family(k) == Family::Native)
}
/// Another library of the same kind in the same folder, not counting our own ones.
fn neighbour(history: &History, p: &Path) -> Option<PathBuf> {
    entries(p.parent()?).find(|other| {
        other != p
            && component(other) == component(p)
            && other.symlink_metadata().is_ok_and(|m| m.is_file())
            && digest(other).is_ok_and(|sha| !original(history, other, &sha).is_empty())
    })
}
/// The place for a library that does not exist yet, or no longer.
fn validate_free(game: &Path, p: &Path) -> Result<()> {
    let dir = p.parent().context("Ordner fehlt")?;
    ensure!(
        game.is_absolute()
            && game.parent().is_some()
            && dir.starts_with(game)
            && dir.canonicalize()? == dir
            && native(p),
        "Unsicheres DLL-Ziel"
    );
    ensure!(
        matches!(p.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "{} ist bereits vorhanden",
        p.display()
    );
    Ok(())
}
fn validate(game: &Path, p: &Path) -> Result<()> {
    ensure!(
        game.is_absolute()
            && game.parent().is_some()
            && p.starts_with(game)
            && p.canonicalize()? == p
            && component(p).is_some(),
        "Unsicheres DLL-Ziel"
    );
    let m = p.symlink_metadata()?;
    ensure!(
        m.is_file() && m.nlink() == 1 && !m.permissions().readonly(),
        "{} ist schreibgeschützt oder mehrfach verknüpft",
        p.display()
    );
    Ok(())
}

fn lock_file(data: &Path) -> Result<fs::File> {
    Ok(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("operation.lock"))?)
}
/// Held while files, journals or the active profile change.
pub type Guard = storage::Lock;
pub fn lock(data: &Path) -> Result<Guard> {
    let f = lock_file(data)?;
    f.try_lock()
        .context("Eine andere Änderung oder ein Spielstart läuft gerade. Kurz warten.")?;
    Ok(storage::Lock(f))
}
/// For the profile launcher. Waits briefly for a running swap; released by `exec`.
pub fn start_lock(data: &Path, wait: Duration) -> Result<Option<Guard>> {
    let Ok(f) = lock_file(data) else {
        return Ok(None);
    };
    let start = Instant::now();
    while let Err(e) = f.try_lock_shared() {
        match e {
            // Without lock support a swap could not have started either.
            fs::TryLockError::Error(_) => return Ok(None),
            fs::TryLockError::WouldBlock if start.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(100))
            }
            fs::TryLockError::WouldBlock => {
                bail!("Der DLSS Manager wechselt gerade DLLs. Danach erneut starten.")
            }
        }
    }
    Ok(Some(storage::Lock(f)))
}
/// A child of this process before its `exec`. It still holds copies of our own open files.
fn starting(proc: &Path) -> bool {
    let parent = || {
        let stat = fs::read_to_string(proc.join("stat")).ok()?;
        // "12 (name) S 11 ...", the name may contain anything.
        let (_, rest) = stat.rsplit_once(')')?;
        rest.split_whitespace().nth(1)?.parse::<u32>().ok()
    };
    parent() == Some(std::process::id())
        && fs::read_link(proc.join("exe"))
            .is_ok_and(|exe| fs::read_link("/proc/self/exe").is_ok_and(|own| own == exe))
}
fn uses(proc: &Path, game: &Path) -> bool {
    let inside = |link: PathBuf| fs::read_link(link).is_ok_and(|p| p.starts_with(game));
    inside(proc.join("cwd")) || inside(proc.join("exe")) || entries(&proc.join("fd")).any(inside)
}
/// Gives a starting child time to reach its `exec`, then it counts by what it really holds.
fn in_use(proc: &Path, game: &Path) -> bool {
    let start = Instant::now();
    loop {
        // Asked before `uses`, otherwise an `exec` in between could be missed.
        let wait = starting(proc) && start.elapsed() < Duration::from_secs(1);
        if !uses(proc, game) {
            return false;
        }
        if !wait {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1))
    }
}
/// Fails while the game or another program uses files in the game folder.
fn idle(data: &Path, game: &Path) -> Result<()> {
    ensure!(
        game.canonicalize()? == game && !data.canonicalize()?.starts_with(game),
        "Ungültiger Spielordner"
    );
    ensure!(
        !crate::runtime::active(game),
        "Das Spiel läuft noch. Spiel beenden und erneut versuchen."
    );
    for proc in entries(Path::new("/proc")) {
        if !proc
            .file_name()
            .unwrap_or_default()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        if in_use(&proc, game) {
            let name = fs::read_to_string(proc.join("comm")).unwrap_or_default();
            bail!(
                "Der Spielordner wird verwendet ({}). Spiel und offene Dateien schließen.",
                name.trim()
            )
        }
    }
    Ok(())
}

fn free(path: &Path) -> Result<u64> {
    #[cfg(test)]
    if let Some(bytes) = hooks::FREE.get() {
        return Ok(bytes);
    }
    let s = rustix::fs::statvfs(path)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}
/// Checks all needs together, because game and data folder often share a disk.
fn ensure_space(needs: &[(&Path, u64)]) -> Result<()> {
    let mut disks: BTreeMap<u64, (&Path, u64)> = BTreeMap::new();
    for (path, bytes) in needs {
        disks.entry(path.metadata()?.dev()).or_insert((path, 0)).1 += bytes;
    }
    for (path, bytes) in disks.into_values() {
        let available = free(path)?;
        let mib = |n: u64| n.div_ceil(1 << 20);
        ensure!(
            available >= bytes,
            "Zu wenig freier Speicher bei {}: {} MiB nötig, {} MiB frei. Es wurde nichts geändert.",
            path.display(),
            mib(bytes),
            available >> 20
        );
    }
    Ok(())
}
/// Every replacement needs room for one temporary copy plus lasting growth.
fn replace_need(sizes: impl Iterator<Item = (u64, u64)>) -> u64 {
    let (temporary, growth) = sizes.fold((0, 0), |(t, g), (from, to)| {
        (to.max(from).max(t), g + to.saturating_sub(from))
    });
    temporary + growth
}

fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    #[cfg(test)]
    hooks::write()?;
    let dir = path.parent().context("Ordner fehlt")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    if path.exists() {
        tmp.as_file()
            .set_permissions(path.metadata()?.permissions())?
    } else if native(path) {
        // NVIDIA's instructions for replacing these libraries ask for an executable file.
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?
    }
    tmp.as_file().sync_all()?;
    if native(path) && !path.exists() {
        tmp.persist_noclobber(path)?;
    } else {
        tmp.persist(path)?;
    }
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
/// Writes the new content, or removes the file if there is none.
fn set(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
    if let Some(b) = bytes {
        return atomic(path, b);
    }
    #[cfg(test)]
    hooks::write()?;
    fs::remove_file(path)?;
    fs::File::open(path.parent().context("Ordner fehlt")?)?.sync_all()?;
    Ok(())
}
fn check(game: &Path, p: &Path, sha: &str) -> Result<()> {
    if sha.is_empty() {
        return validate_free(game, p);
    }
    validate(game, p)?;
    ensure!(
        digest(p)? == sha,
        "{} hat sich geändert. Vorgang abgebrochen.",
        p.display()
    );
    Ok(())
}
fn verified(path: &Path, kind: usize, sha: &str) -> Result<Vec<u8>> {
    let b = catalog::limited(fs::File::open(path)?)?;
    ensure!(hash(&b) == sha, "Prüfsumme stimmt nicht");
    catalog::inspect(kind, &b)?;
    Ok(b)
}
/// Verified content of a version from the catalog or, if missing there, from any backup.
fn content(data: &Path, history: &History, kind: usize, sha: &str) -> Result<Vec<u8>> {
    let stored = data.join("catalog").join(sha).join(library::NAMES[kind]);
    if let Ok(b) = verified(&stored, kind, sha) {
        return Ok(b);
    }
    for (dir, s) in history {
        for (n, _) in s.rows.iter().enumerate().filter(|(_, r)| r.old == sha) {
            if let Ok(b) = verified(&dir.join(format!("{n}.bak")), kind, sha) {
                return Ok(b);
            }
        }
    }
    bail!(
        "Die Version {} fehlt oder ist beschädigt. Im Katalog neu laden oder die Spieldateien im Launcher prüfen lassen.",
        &sha[..sha.len().min(8)]
    )
}
fn target(game: &Path, row: &Row) -> Result<PathBuf> {
    ensure!(
        row.relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
            && component(&row.relative).is_some()
            && (native(&row.relative) || !row.old.is_empty() && !row.new.is_empty()),
        "Ungültiger Sicherungspfad"
    );
    Ok(game.join(&row.relative))
}
enum Found {
    Old,
    New,
    Unreadable(String),
    Foreign(&'static str),
}
fn found(game: &Path, row: &Row) -> Result<Found> {
    let p = target(game, row)?;
    let meta = match p.symlink_metadata() {
        Err(e) if matches!(e.raw_os_error(), Some(2 | 20)) => {
            return Ok(if row.old.is_empty() {
                Found::Old
            } else if row.new.is_empty() && p.parent().is_some_and(Path::is_dir) {
                Found::New
            } else {
                Found::Foreign("fehlt im Spielordner")
            });
        }
        m => m?,
    };
    if !meta.is_file() {
        return Ok(Found::Foreign("ist keine normale Datei"));
    }
    let sha = match digest(&p) {
        Ok(sha) => sha,
        Err(e) => return Ok(Found::Unreadable(format!("ist nicht lesbar ({e})"))),
    };
    Ok(if sha == row.old {
        Found::Old
    } else if sha == row.new {
        Found::New
    } else {
        Found::Foreign("wurde durch ein Spielupdate oder ein anderes Programm geändert")
    })
}
/// Steam may start an update at any time, so this is asked again before every file.
fn steam_idle(game: &Path) -> Result<()> {
    let update = library::update(game);
    ensure!(
        update != SteamUpdate::Running,
        "{}",
        update.reason().unwrap_or_default()
    );
    Ok(())
}
/// Resets every file that still holds our version. Returns how many and what stays as it is.
fn restore_inner(data: &Path, dir: &Path, s: &mut Snapshot) -> Result<(usize, Vec<String>)> {
    let history = snapshots(data);
    let (mut todo, mut foreign, mut kept) = (vec![], vec![], vec![]);
    for (n, row) in s
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.closed && !r.settled)
    {
        match found(&s.game, row)? {
            Found::Old => {}
            Found::Unreadable(why) => bail!("{} {why}", row.relative.display()),
            Found::Foreign(why) => {
                kept.push(format!("{} {why}", row.relative.display()));
                foreign.push(n);
            }
            Found::New => {
                let p = target(&s.game, row)?;
                if row.old.is_empty() {
                    validate(&s.game, &p)?;
                    if neighbour(&history, &p).is_none() {
                        kept.push(format!(
                            "{} ist inzwischen die einzige Bibliothek dieser Art und bleibt",
                            row.relative.display()
                        ));
                        foreign.push(n);
                    } else {
                        todo.push((p, None, row.clone()));
                    }
                    continue;
                }
                check(&s.game, &p, &row.new)?;
                let kind = component(&p).unwrap();
                let bytes = verified(&dir.join(format!("{n}.bak")), kind, &row.old)
                    .or_else(|_| content(data, &history, kind, &row.old))
                    .with_context(|| format!("Sicherung für {} unbrauchbar", p.display()))?;
                todo.push((p, Some(bytes), row.clone()));
            }
        }
    }
    if !todo.is_empty() {
        // An update that only waits is fine: these are the files Steam expects.
        steam_idle(&s.game)?;
        let sizes = todo
            .iter()
            .map(|(p, b, row)| {
                let now = match row.new.is_empty() {
                    true => 0,
                    false => p.metadata()?.len(),
                };
                Ok((now, b.as_ref().map_or(0, |b| b.len() as u64)))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure_space(&[(&s.game, replace_need(sizes.into_iter()))])?;
    }
    let journal = dir.join("journal.json");
    s.state = RESTORING.into();
    storage::save(&journal, s)?;
    for (p, bytes, row) in &todo {
        steam_idle(&s.game)?;
        check(&s.game, p, &row.new)?;
        set(p, bytes.as_deref())?;
        check(&s.game, p, &row.old)?;
    }
    for n in foreign {
        s.rows[n].closed = true
    }
    s.note = kept.join("\n");
    s.state = RESTORED.into();
    storage::save(&journal, s)?;
    Ok((todo.len(), kept))
}
fn load(data: &Path, dir: &Path) -> Result<Snapshot> {
    ensure!(
        dir.canonicalize()?.parent() == Some(data.join("backups").canonicalize()?.as_path()),
        "Ungültige Sicherung"
    );
    storage::load(&dir.join("journal.json"))
}
/// Like `load`, with the marks that follow from all journals together.
fn load_settled(data: &Path, dir: &Path) -> Result<Snapshot> {
    load(data, dir)?;
    snapshots(data)
        .into_iter()
        .find(|(d, _)| d.file_name() == dir.file_name())
        .map(|(_, s)| s)
        .context("Sicherung nicht gefunden")
}
/// Files of this swap that still hold our version although Steam has updated the game since.
fn doubtful(s: &Snapshot) -> Vec<String> {
    if !s.live() || !s.updated(&library::installed(&s.game).unwrap_or_default().builds) {
        return vec![];
    }
    s.live_rows()
        .filter(|r| matches!(found(&s.game, r), Ok(Found::New)))
        .map(|r| r.relative.display().to_string())
        .collect()
}
#[cfg(test)]
pub fn restore(data: &Path, dir: &Path) -> Result<String> {
    restore_as(data, dir, false)
}
/// Takes a swap back. `agreed`: the user wants the backup back even if the file may belong to an update by now.
pub fn restore_as(data: &Path, dir: &Path, agreed: bool) -> Result<String> {
    let _guard = lock(data)?;
    let mut s = load_settled(data, dir)?;
    ensure!(s.live(), "Diese Sicherung ist bereits abgeschlossen");
    let history = snapshots(data);
    Search::new(data, &history).refuse(&s)?;
    ensure!(
        s.game.is_dir(),
        "Der Spielordner {} ist nicht erreichbar. Laufwerk einhängen. Wurde das Spiel verschoben, es unter „Spiele“ am neuen Ort öffnen. Ist es deinstalliert, „Aktuellen Stand übernehmen“ wählen.",
        s.game.display()
    );
    idle(data, &s.game)?;
    let mut newer = history
        .iter()
        .take_while(|(d, _)| d.file_name() != dir.file_name());
    if let Some((newer, _)) = newer.find(|(_, other)| {
        other.live_rows().any(|r| {
            let path = other.game.join(&r.relative);
            s.live_rows().any(|own| s.game.join(&own.relative) == path)
        })
    }) {
        bail!(
            "Diese Dateien wurden später noch einmal gewechselt. Zuerst die neuere Sicherung „{}“ wiederherstellen.",
            title(newer, &folders(data))
        )
    }
    let doubtful = doubtful(&s);
    ensure!(
        agreed || doubtful.is_empty(),
        "Es wurde nichts geändert. {UPDATED} {}",
        doubtful.join(", ")
    );
    let (count, kept) = restore_inner(data, dir, &mut s)?;
    let mut text = match count {
        0 => "Keine Datei musste zurückgesetzt werden.".into(),
        1 => "1 Datei zurückgesetzt.".into(),
        n => format!("{n} Dateien zurückgesetzt."),
    };
    if !kept.is_empty() {
        text += &format!(" Unverändert gelassen:\n{}", kept.join("\n"));
    }
    Ok(text)
}
/// Ends an interrupted operation, or one whose game is gone or updated, without touching a game
/// file.
pub fn accept(data: &Path, dir: &Path) -> Result<String> {
    let _guard = lock(data)?;
    let mut s = load_settled(data, dir)?;
    let gone = !s.game.is_dir();
    // The user says that the file came with the update, so it is the game's own from now on.
    let own = !s.open() && !doubtful(&s).is_empty();
    ensure!(
        s.open() || s.live() && gone || own,
        "Dieser Vorgang ist nicht offen"
    );
    Search::new(data, &snapshots(data)).refuse(&s)?;
    let mut kept = Vec::new();
    for n in 0..s.rows.len() {
        if s.rows[n].closed || s.rows[n].settled {
            continue;
        }
        let state = match found(&s.game, &s.rows[n])? {
            Found::Old => {
                s.rows[n].closed = true;
                "hat den Stand vor dem Wechsel".into()
            }
            Found::Unreadable(why) => why,
            Found::New if own => {
                s.rows[n].closed = true;
                s.rows[n].settled = true;
                "gehört jetzt zum Spiel".into()
            }
            // Stays restorable like after a completed swap.
            Found::New => "hat die gewechselte Version".into(),
            Found::Foreign(why) => {
                s.rows[n].closed = true;
                why.into()
            }
        };
        kept.push(format!("{} {state}", s.rows[n].relative.display()));
    }
    s.state = if s.rows.iter().any(|r| !r.closed && !r.settled) {
        APPLIED
    } else {
        CLOSED
    }
    .into();
    s.note = kept.join("\n");
    storage::save(&dir.join("journal.json"), &s)?;
    Ok(format!(
        "Vorgang abgeschlossen, keine Datei geändert.\n{}",
        s.note
    ))
}
/// Takes back a swap that has just been applied under the same guard.
pub fn undo(_guard: &Guard, data: &Path, dir: &Path) -> Result<()> {
    // Read without marks: a swap back to the original has to be undone as well.
    let mut s = load(data, dir)?;
    restore_inner(data, dir, &mut s).map(|_| ())
}
/// Why the files would not fit together after the changes.
fn combination(
    data: &Path,
    history: &History,
    inv: &library::Inventory,
    changes: &[Change],
) -> Result<Option<String>> {
    let grouped = |p: &Path| component(p).is_some_and(|k| family(k) != Family::Dlss);
    if !changes.iter().any(|c| grouped(&c.path)) {
        return Ok(None);
    }
    let mut files = Vec::new();
    for path in inv.dlls.iter().filter(|p| grouped(p)) {
        let (_, item) = catalog::read(path).with_context(|| path.display().to_string())?;
        files.push((path.clone(), item));
    }
    let catalog = catalog::items(data);
    let version = |kind: usize, sha: &str| {
        let known = files.iter().map(|(_, i)| i).chain(&catalog);
        known
            .filter(|i| i.kind == kind && i.sha == sha)
            .map(|i| i.version.clone())
            .next()
            .or_else(|| catalog::inspect(kind, &content(data, history, kind, sha).ok()?).ok())
    };
    let planned = rules::planned(
        history,
        files.iter().map(|(p, i)| (p.as_path(), i)),
        changes,
    );
    Ok(rules::problem(&planned, &inv.extras, &version))
}
/// `None` if there is no file.
type Content = Option<Vec<u8>>;
/// Backs up and replaces the files. Returns the backup folder.
pub fn apply(_guard: &Guard, data: &Path, game: &Path, changes: &[Change]) -> Result<PathBuf> {
    idle(data, game)?;
    let history = snapshots(data);
    let inv = confirm::inventory(data, game);
    // Going back to the game's own files stays possible, like `restore`.
    let back = changes
        .iter()
        .all(|c| original(&history, &c.path, &c.before.sha) == c.after.sha);
    ensure!(
        back || !inv.incomplete && inv.protected.is_empty(),
        "{}\n{}",
        confirm::short(&inv.reasons()),
        inv.advice().unwrap_or_default()
    );
    ensure!(
        !inv.update.blocks(),
        "{}",
        inv.update.reason().unwrap_or_default()
    );
    if let Some(m) = inv.moved.iter().find(|m| !m.held.is_empty()) {
        bail!(m.block())
    }
    ensure!(!changes.is_empty(), "Keine Änderungen");
    ensure!(
        !history.iter().any(|(_, s)| s.concerns(game) && s.open()),
        "Ein früherer Wechsel wurde unterbrochen. Unter „Sicherungen“ wiederherstellen oder abschließen."
    );
    if let Some(d) = damaged_for(data, game) {
        bail!(d.block())
    }
    if let Some(why) = combination(data, &history, &inv, changes)? {
        bail!(why)
    }
    let mut rows = Vec::new();
    let mut payloads: Vec<(Content, Content)> = Vec::new();
    let mut total_bytes = 0;
    let size = |b: &Content| b.as_ref().map_or(0, |b| b.len() as u64);
    for change in changes {
        let p = &change.path;
        let (now, after) = (&change.before.sha, &change.after.sha);
        ensure!(
            component(p) == Some(change.after.kind) && change.before.kind == change.after.kind,
            "DLL-Typ oder Pfad stimmt nicht"
        );
        ensure!(
            !rows.iter().any(|r: &Row| game.join(&r.relative) == *p),
            "Doppeltes Ziel"
        );
        ensure!(now != after, "Geänderte oder identische DLL. Neu prüfen.");
        let old = if now.is_empty() {
            validate_free(game, p)?;
            None
        } else {
            validate(game, p)?;
            ensure!(inv.dlls.contains(p), "DLL-Typ oder Pfad stimmt nicht");
            let (old, before) = catalog::read(p)?;
            ensure!(
                before.sha == *now,
                "Geänderte oder identische DLL. Neu prüfen."
            );
            Some(old)
        };
        let new = if after.is_empty() {
            ensure!(native(p), "DLL-Typ oder Pfad stimmt nicht");
            None
        } else {
            let new = content(data, &history, change.after.kind, after)?;
            // The game's own file may always return.
            if original(&history, p, now) != *after {
                catalog::ensure_usable(data, change.after.kind, after, &new)?
            }
            Some(new)
        };
        total_bytes += size(&old) + size(&new);
        ensure!(
            total_bytes <= 1 << 30,
            "Mehr als 1 GiB. Den Wechsel auf mehrere Gruppen aufteilen."
        );
        rows.push(Row {
            relative: p.strip_prefix(game)?.into(),
            old: now.clone(),
            new: after.clone(),
            closed: false,
            settled: false,
        });
        payloads.push((old, new));
    }
    // Backup, possible catalog copy, and some room for journals.
    let copies = payloads.iter().map(|(old, _)| 2 * size(old)).sum::<u64>() + (1 << 20);
    let game_need = replace_need(payloads.iter().map(|(old, new)| (size(old), size(new))));
    ensure_space(&[(data, copies), (game, game_need)])?;

    let dir = data.join("backups").join(
        chrono::Utc::now()
            .format("%Y-%m-%d_%H-%M-%S_%f")
            .to_string(),
    );
    let journal = dir.join("journal.json");
    let mut s = Snapshot {
        game: game.into(),
        state: PREPARING.into(),
        rows,
        order: history.iter().map(|(_, s)| s.order).max().unwrap_or(0) + 1,
        steam: inv.steam.clone(),
        ..Default::default()
    };
    let prepared = (|| -> Result<()> {
        storage::save(&journal, &s)?;
        for (i, (old, _)) in payloads.iter().enumerate() {
            let Some(old) = old else { continue };
            let backup = dir.join(format!("{i}.bak"));
            atomic(&backup, old)?;
            ensure!(
                digest(&backup)? == s.rows[i].old,
                "Sicherung konnte nicht verifiziert werden"
            );
            let before = &changes[i].before;
            if !before.path(data).exists() && catalog::storable(before.kind, old) {
                catalog::store(data, before.kind, old, "Spielinstallation")?;
            }
        }
        s.state = SWITCHING.into();
        storage::save(&journal, &s)
    })();
    if let Err(e) = prepared {
        // Only copies made a moment ago; the game still has every original.
        let _ = fs::remove_dir_all(&dir);
        return Err(e.context("Sicherung fehlgeschlagen, das Spiel ist unverändert"));
    }
    let result = (|| -> Result<()> {
        for (row, (_, new)) in s.rows.iter().zip(&payloads) {
            let path = game.join(&row.relative);
            steam_idle(game)?;
            check(game, &path, &row.old)?;
            set(&path, new.as_deref())?;
            check(game, &path, &row.new)?;
        }
        s.state = APPLIED.into();
        storage::save(&journal, &s)
    })();
    if let Err(e) = result {
        restore_inner(data, &dir, &mut s).with_context(|| {
            format!("Wechsel fehlgeschlagen ({e:#}). Unter „Sicherungen“ wiederherstellen")
        })?;
        bail!("Wechsel fehlgeschlagen und zurückgenommen · {e:#}")
    }
    Ok(dir)
}

#[cfg(test)]
pub(crate) mod hooks {
    use std::cell::Cell;
    thread_local! {
        pub static FREE: Cell<Option<u64>> = const { Cell::new(None) };
        /// Writes that still succeed before the disk counts as full.
        pub static WRITES: Cell<Option<usize>> = const { Cell::new(None) };
    }
    pub fn write() -> std::io::Result<()> {
        match WRITES.get() {
            Some(0) => Err(std::io::ErrorKind::StorageFull.into()),
            Some(n) => {
                WRITES.set(Some(n - 1));
                Ok(())
            }
            None => Ok(()),
        }
    }
}
#[cfg(test)]
mod tests;
