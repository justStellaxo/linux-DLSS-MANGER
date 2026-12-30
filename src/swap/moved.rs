//! Finds the swaps of a game again after its folder was moved.
//!
//! A backup names the game by its folder. After a move nothing at the new place points to it, and
//! our version there would pass for the original. So a file counts as ours if a swap whose own
//! files are gone has put the same content into the same relative place.
use super::*;

/// Swaps from another folder that probably belong to the game in this one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    /// Where the swaps were made. Their files are gone there.
    pub from: PathBuf,
    /// The same folder at its new place.
    pub to: PathBuf,
    /// Files that still hold a version from these swaps. Without any, only the number in Steam
    /// matches.
    pub held: Vec<PathBuf>,
}
impl Moved {
    pub fn block(&self) -> String {
        let files = self
            .held
            .iter()
            .filter_map(|p| p.strip_prefix(&self.to).ok());
        let files: Vec<_> = files.map(|p| p.display().to_string()).collect();
        format!(
            "Hier liegt eine getauschte Datei, die kein Original ist: {}. Getauscht wurde sie im Ordner {}, das Spiel wurde also vermutlich verschoben. Zuerst unter „Spiele“ die Frage dazu beantworten.",
            files.join(", "),
            self.from.display()
        )
    }
}
/// Rows whose version may still be in the game: neither taken back nor known to be the game's own.
/// Closed ones count too, they may have been given up because the folder was gone.
fn placed(s: &Snapshot) -> impl Iterator<Item = &Row> {
    let counts = s.counts();
    s.rows
        .iter()
        .filter(move |r| !r.settled && !r.new.is_empty() && (r.closed || counts))
}
impl Moved {
    /// Another folder of the same game, from versions that took the program folder for the game.
    pub fn related(&self, from: &Path) -> bool {
        self.from.starts_with(from) || from.starts_with(&self.from)
    }
}
fn missing(p: &Path) -> bool {
    matches!(p.symlink_metadata(), Err(e) if matches!(e.raw_os_error(), Some(2 | 20)))
}
/// None of the files that this swap has written is there any more.
fn left(s: &Snapshot) -> bool {
    placed(s).next().is_some() && placed(s).all(|r| missing(&s.game.join(&r.relative)))
}
fn plain(p: PathBuf) -> PathBuf {
    p.components().collect()
}
/// `from` below `root`, if the game folder has kept its inner structure.
fn below(from: &Path, root: &Path) -> PathBuf {
    let game = from
        .ancestors()
        .find(|a| a.parent().is_some_and(|p| p.ends_with("steamapps/common")));
    let inner = game.and_then(|a| from.strip_prefix(a).ok());
    plain(root.join(inner.unwrap_or(Path::new(""))))
}
/// What the game in `root` may have brought along. With `offer` also games that Steam lists under
/// the same number without any file of ours.
fn find(history: &History, root: &Path, offer: bool) -> Vec<Moved> {
    let mut old: Vec<_> = history
        .iter()
        .filter(|(_, s)| !s.concerns(root) && left(s))
        .map(|(_, s)| &s.game)
        .collect();
    old.sort();
    old.dedup();
    let mut here = None;
    let mut digests = BTreeMap::new();
    let mut current = |p: PathBuf| -> Option<String> {
        let read = |p: &PathBuf| {
            let sha = p.symlink_metadata().ok()?.is_file().then(|| digest(p).ok());
            // Swaps made at the new place started from what was brought along.
            Some(original(history, p, &sha??))
        };
        let read = |p: &PathBuf| read(p);
        digests.entry(p).or_insert_with_key(read).clone()
    };
    let mut out = Vec::new();
    for from in old {
        let group: Vec<_> = history
            .iter()
            .map(|(_, s)| s)
            .filter(|s| s.game == *from && placed(s).next().is_some())
            .collect();
        let near = |o: &PathBuf| o.starts_with(root) || root.starts_with(o);
        if !group.iter().all(|s| left(s)) || group.iter().any(|s| s.other.iter().any(near)) {
            continue;
        }
        // Either side may name a program folder inside of the game.
        let inner = from
            .ancestors()
            .take(5)
            .filter_map(|a| from.strip_prefix(a).ok());
        let places = inner.map(|t| plain(root.join(t)));
        let places = places.chain(root.ancestors().skip(1).take(4).map(Path::to_owned));
        let mut best = Moved::default();
        for to in places {
            let rows = group.iter().flat_map(|s| placed(s));
            let mut held: Vec<_> = rows
                .map(|r| (to.join(&r.relative), &r.new))
                .filter(|(p, _)| p.starts_with(root))
                .filter(|(p, new)| current(p.clone()).as_ref() == Some(new))
                .map(|(p, _)| p)
                .collect();
            held.sort();
            held.dedup();
            if held.len() > best.held.len() {
                let from = from.clone();
                best = Moved { from, to, held }
            }
        }
        let apps = || group.iter().flat_map(|s| s.steam.keys());
        if best.held.is_empty() && !(offer && apps().next().is_some()) {
            continue;
        }
        let here = here.get_or_insert_with(|| library::installed(root).unwrap_or_default().builds);
        let same = apps().any(|app| here.contains_key(app));
        if !same && (best.held.is_empty() || apps().next().is_some() && !here.is_empty()) {
            continue;
        }
        if best.held.is_empty() {
            if !group.iter().any(|s| s.live()) {
                continue;
            }
            best.to = below(from, root);
            best.from = from.clone();
        }
        out.push(best)
    }
    out
}
pub fn moved(data: &Path, root: &Path) -> Vec<Moved> {
    find(&snapshots(data), root, true)
}
fn games(data: &Path) -> Vec<library::Game> {
    let manual = storage::load_or_default(&data.join("folders.json")).unwrap_or_default();
    library::discover(manual)
}
/// Folders of all games that the app knows.
fn known(data: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = games(data).into_iter().map(|g| g.root).collect();
    all.extend(crate::book::roots(data));
    all.sort();
    all.dedup();
    all
}
/// Where the games of swaps without files are now. Looks for the known games only once, and only if
/// some swap has lost its files.
pub struct Search<'a> {
    data: &'a Path,
    history: &'a History,
    found: std::cell::OnceCell<Vec<(PathBuf, Moved)>>,
}
impl<'a> Search<'a> {
    pub fn new(data: &'a Path, history: &'a History) -> Self {
        Self {
            data,
            history,
            found: Default::default(),
        }
    }
    /// A folder with files that this swap has written.
    pub fn of(&self, s: &Snapshot) -> Option<&Path> {
        if !left(s) {
            return None;
        }
        let all = self.found.get_or_init(|| {
            let known = known(self.data).into_iter();
            known
                .flat_map(|root| {
                    let list = find(self.history, &root, false).into_iter();
                    list.map(move |m| (root.clone(), m))
                })
                .collect()
        });
        let mut same = all.iter().filter(|(_, m)| m.from == s.game);
        same.next().map(|(root, _)| root.as_path())
    }
    /// Refuses to give up a swap whose game is only somewhere else.
    pub fn refuse(&self, s: &Snapshot) -> Result<()> {
        if let Some(root) = self.of(s) {
            bail!("{} Es wurde nichts geändert.", elsewhere(root))
        }
        Ok(())
    }
}
pub fn elsewhere(root: &Path) -> String {
    format!(
        "Das Spiel wurde offenbar nach {} verschoben, dort liegen noch getauschte Dateien. Es unter „Spiele“ öffnen und die Wechsel dorthin übertragen.",
        root.display()
    )
}
/// What the launcher can know about a game whose folder is gone.
pub enum Place {
    /// There are files of ours in this folder.
    Held(PathBuf),
    /// Steam has the game here, with files of its own.
    Clean(PathBuf),
    Unknown,
}
pub fn place(data: &Path, history: &History, root: &Path) -> Place {
    let swaps = history.iter().map(|(_, s)| s);
    let swaps: Vec<_> = swaps.filter(|s| s.live() && s.concerns(root)).collect();
    let search = Search::new(data, history);
    if let Some(at) = swaps.iter().find_map(|s| search.of(s)) {
        return Place::Held(at.into());
    }
    let same = |g: &library::Game| {
        let app = g.steam.unwrap_or_default();
        swaps.iter().any(|s| s.steam.contains_key(&app)) && g.root.is_dir()
    };
    let found = games(data).into_iter().find(same);
    found.map_or(Place::Unknown, |g| Place::Clean(g.root))
}
/// Fails unless the swaps can go to the new place without leaving anything unclear behind.
pub fn transferable(data: &Path, root: &Path, m: &Moved) -> Result<()> {
    if let Some(d) = damaged_for(data, &m.from) {
        bail!(d.block())
    }
    let history = snapshots(data);
    for other in known(data) {
        if other.starts_with(root) || root.starts_with(&other) {
            continue;
        }
        let list = find(&history, &other, false);
        ensure!(
            !list.iter().any(|o| o.related(&m.from)),
            "Auch in {} liegen Dateien aus diesen Wechseln. Eine Sicherung kann nur zu einem der beiden Ordner gehören. Zuerst das andere Spiel öffnen und dort „Nein, anderes Spiel“ wählen oder diesen Ordner entfernen. Es wurde nichts geändert.",
            other.display()
        )
    }
    Ok(())
}
/// Points the journals to the new folder, the newest first. After an interruption the earlier ones
/// still tell on their own whether their last version was an original, so the rest is found again.
pub fn transfer(_guard: &Guard, data: &Path, m: &Moved) -> Result<()> {
    let mut history = snapshots(data);
    // Swaps that were given up while the game was away count again if they lead to its files.
    let mut current = BTreeMap::new();
    for p in &m.held {
        current.insert(p.clone(), original(&history, p, &digest(p)?));
    }
    let own = |s: &Snapshot| s.game == m.from;
    for (_, s) in history.iter_mut().filter(|(_, s)| own(s)) {
        let counts = s.counts();
        let mut revived = Vec::new();
        for (n, row) in s.rows.iter().enumerate() {
            let now = current.get_mut(&m.to.join(&row.relative));
            if let Some(now) = now.filter(|now| **now == row.new)
                && !row.settled
                && (row.closed || counts)
            {
                *now = row.old.clone();
                revived.push(n)
            }
        }
        if counts || revived.is_empty() {
            revived.iter().for_each(|n| s.rows[*n].closed = false);
            continue;
        }
        for (n, row) in s.rows.iter_mut().enumerate() {
            // The others were taken back.
            row.closed = !revived.contains(&n);
            row.settled |= row.closed
        }
        s.state = APPLIED.into();
        s.note.clear()
    }
    for (dir, s) in history.iter_mut().filter(|(_, s)| own(s)) {
        #[cfg(test)]
        hooks::write()?;
        s.game = m.to.clone();
        storage::save(&dir.join("journal.json"), s)?
    }
    Ok(())
}
/// The user says that the game in `root` is not the one of these swaps.
pub fn decline(data: &Path, root: &Path, from: &Path) -> Result<String> {
    let _guard = lock(data)?;
    for (dir, mut s) in snapshots(data) {
        if s.concerns(from) && !s.other.iter().any(|o| o == root) {
            s.other.push(root.into());
            storage::save(&dir.join("journal.json"), &s)?
        }
    }
    Ok("Gemerkt. Die Dateien in diesem Ordner gelten als Originale dieses Spiels.".into())
}
