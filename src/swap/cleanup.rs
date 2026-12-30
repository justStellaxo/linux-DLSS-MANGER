//! Removes the copies of backups that no way back needs any more.
//!
//! The journal always stays. Which file counts as the original follows from the whole series of
//! swaps, so a missing journal would turn an old version into an "original". It takes a few
//! kilobytes at most, the copies take up to 60 MB each.
use super::*;
use crate::{catalog::usage, wording};
use std::cell::RefCell;

pub struct Backup {
    pub dir: PathBuf,
    /// See `title`.
    pub title: String,
    pub snapshot: Snapshot,
    /// Size of the copies.
    pub bytes: u64,
    /// The game folder is not there.
    pub gone: bool,
    /// The game was updated and still holds our version. See `UPDATED`.
    pub updated: bool,
    /// Where the game probably is now.
    pub moved: Option<PathBuf>,
    /// Why the copies have to stay.
    pub keep: Option<String>,
}
/// Copies of game files, also half written ones. Everything else in the folder stays.
fn copies(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().as_encoded_bytes();
            name.ends_with(b".bak") || name.starts_with(b".tmp")
        })
        .collect()
}
/// The game folder is missing or empty and may lie on a drive that is not mounted. A missing
/// folder next to others was deleted.
fn maybe_unmounted(game: &Path) -> bool {
    let filled = |p: &Path| entries(p).next().is_some();
    let missing =
        matches!(game.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let deleted = missing
        && game
            .parent()
            .is_some_and(|p| filled(p) || p.is_dir() && p.ends_with("steamapps/common"));
    !filled(game) && !deleted
}
/// What the check of one backup needs to know about the rest.
struct Known<'a> {
    data: &'a Path,
    history: &'a History,
    damaged: Vec<Damaged>,
    pins: usage::Uses,
    /// Answers of `last_copy`, because it reads large files.
    checked: RefCell<BTreeMap<String, bool>>,
    search: &'a Search<'a>,
}
impl Known<'_> {
    /// Another swap needs this content for its way back and has no intact copy of its own.
    fn last_copy(&self, sha: &str) -> bool {
        if let Some(answer) = self.checked.borrow().get(sha) {
            return *answer;
        }
        let answer = self.history.iter().any(|(dir, s)| {
            let mut rows = s.rows.iter().enumerate();
            rows.any(|(n, r)| {
                let live = s.open() || s.live_rows().any(|l| l.relative == r.relative);
                live && r.old == sha
                    && !digest(&dir.join(format!("{n}.bak"))).is_ok_and(|found| found == sha)
            })
        });
        self.checked.borrow_mut().insert(sha.into(), answer);
        answer
    }
    /// A later swap that still counts started from the version of this row.
    fn continued(&self, game: &Path, row: &Row) -> bool {
        let path = game.join(&row.relative);
        self.history.iter().any(|(_, s)| {
            s.live_rows()
                .any(|r| r.old == row.new && s.game.join(&r.relative) == path)
        })
    }
    fn keep(&self, dir: &Path, s: &Snapshot) -> Option<String> {
        if s.open() {
            return Some("Der Vorgang ist unterbrochen. Zuerst wiederherstellen oder den aktuellen Stand übernehmen.".into());
        }
        if s.live() {
            return Some(
                "Dieser Wechsel gilt noch. Nur mit der Sicherung lässt er sich zurücknehmen."
                    .into(),
            );
        }
        if copies(dir).is_empty() {
            return None;
        }
        if let Some(root) = self.search.of(s) {
            return Some(elsewhere(root));
        }
        // A swap that cannot be read may have continued one of these.
        let unread = |d: &Damaged| !d.released && d.game.as_ref().is_none_or(|g| s.concerns(g));
        if self.damaged.iter().any(unread) {
            return Some("Ein anderes Protokoll ist nicht lesbar und könnte zu diesem Spiel gehören. Zuerst den Eintrag ganz oben klären.".into());
        }
        if maybe_unmounted(&s.game) {
            return Some("Der Spielordner fehlt oder ist leer, vielleicht ist ein Laufwerk nicht eingehängt. Ohne ihn lässt sich nicht prüfen, ob die Sicherung noch gebraucht wird.".into());
        }
        for row in s.rows.iter().filter(|r| !r.old.is_empty()) {
            let name = row.relative.display();
            // Closed without a look at the file, for example while its drive was missing.
            if row.closed && !row.new.is_empty() {
                match found(&s.game, row) {
                    Ok(_) if self.continued(&s.game, row) => {
                        return Some(format!(
                            "Ein späterer Wechsel baut auf der Version aus diesem auf: {name}. Die Datei davor gibt es vielleicht nur noch hier."
                        ));
                    }
                    Ok(Found::Old | Found::Foreign(_)) => {}
                    Ok(Found::New) => {
                        return Some(format!(
                            "Im Spiel liegt noch die Version aus diesem Wechsel: {name}. Die Datei davor gibt es vielleicht nur noch hier."
                        ));
                    }
                    Ok(Found::Unreadable(why)) => return Some(format!("{name} {why}.")),
                    Err(e) => return Some(format!("{name} ließ sich nicht prüfen ({e:#}).")),
                }
            }
            if self.last_copy(&row.old) {
                return Some(format!(
                    "Eine andere Sicherung mit derselben Datei ist beschädigt. Eine brauchbare Kopie von {name} liegt vielleicht nur noch hier."
                ));
            }
            if catalog::stored(self.data, &row.old).is_some() {
                continue;
            }
            if let Some(u) = self.pins.of(&row.old).next() {
                return Some(format!(
                    "{} verlangt diese Version von {name}, und im Katalog fehlt sie.",
                    u.what
                ));
            }
            if let Some(why) = &self.pins.doubt {
                return Some(format!(
                    "{why}. Vielleicht verlangt ein Profil diese Version von {name}, und im Katalog fehlt sie."
                ));
            }
        }
        None
    }
}
/// All readable backups, newest first, without those that were removed. Compares files, so it
/// belongs into a worker thread.
pub fn backups(data: &Path) -> Vec<Backup> {
    let history = snapshots(data);
    let all = folders(data);
    let search = Search::new(data, &history);
    let known = Known {
        search: &search,
        data,
        history: &history,
        damaged: damaged(data),
        pins: usage::pins(data),
        checked: Default::default(),
    };
    history
        .iter()
        .map(|(dir, s)| Backup {
            title: title(dir, &all),
            keep: known.keep(dir, s),
            gone: !s.game.is_dir(),
            updated: !doubtful(s).is_empty(),
            moved: search.of(s).map(Path::to_owned),
            bytes: copies(dir)
                .iter()
                .filter_map(|p| Some(p.symlink_metadata().ok()?.len()))
                .sum(),
            snapshot: s.clone(),
            dir: dir.clone(),
        })
        .filter(|b| !b.snapshot.removed || b.bytes > 0 || b.keep.is_some())
        .collect()
}
/// Removes the copies of these backups, unless they are needed by now.
pub fn remove(data: &Path, dirs: &[PathBuf]) -> Result<String> {
    let _guard = lock(data)?;
    let (mut count, mut bytes, mut kept) = (0, 0, Vec::new());
    for b in backups(data).into_iter().filter(|b| dirs.contains(&b.dir)) {
        if let Some(why) = b.keep {
            kept.push(format!("Sicherung „{}“ bleibt. {why}", b.title));
            continue;
        }
        load(data, &b.dir)?;
        let mut s = b.snapshot;
        s.removed = true;
        let journal = b.dir.join("journal.json");
        // Includes the marks of `settle`, so later changes cannot revive this swap.
        let marked = storage::save(&journal, &s);
        for copy in copies(&b.dir) {
            #[cfg(test)]
            hooks::write()?;
            fs::remove_file(&copy)
                .with_context(|| format!("{} ließ sich nicht löschen", copy.display()))?
        }
        if marked.is_err() {
            // The disk may have been full until now.
            storage::save(&journal, &s)?
        }
        count += 1;
        bytes += b.bytes;
    }
    let mut text = match count {
        0 => "Keine Sicherung entfernt.".into(),
        1 => format!("1 Sicherung entfernt, {} frei.", wording::bytes(bytes)),
        n => format!("{n} Sicherungen entfernt, {} frei.", wording::bytes(bytes)),
    };
    for line in kept {
        text += &format!("\n{line}")
    }
    Ok(text)
}
