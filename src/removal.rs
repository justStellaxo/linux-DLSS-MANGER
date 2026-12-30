//! What has to be settled before the program or its data can go. Read-only.
use crate::{
    book::{self, Book},
    library::{self, Game},
    profile, storage, swap,
};
use anyhow::{Context, Result, bail};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// A game with files that only the backups can turn back.
#[derive(Debug, Default, PartialEq)]
pub struct Swapped {
    pub game: PathBuf,
    /// Relative to the game folder.
    pub files: BTreeSet<PathBuf>,
    pub interrupted: bool,
}

fn missing(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound
}
/// Like `library::entries`, but a folder that cannot be read is an error.
fn listed(dir: &Path) -> Result<Vec<PathBuf>> {
    let list = match fs::read_dir(dir) {
        Err(e) if missing(&e) => return Ok(vec![]),
        list => list.with_context(|| format!("{} ist nicht lesbar", dir.display()))?,
    };
    list.map(|e| Ok(e?.path())).collect()
}
/// Fails rather than overlooking a backup: the answer decides whether backups may be deleted.
pub fn swapped(data: &Path) -> Result<Vec<Swapped>> {
    let lock = match fs::File::open(data.join("operation.lock")) {
        Err(e) if missing(&e) => None,
        file => Some(file.context("operation.lock ist nicht lesbar")?),
    };
    if let Some(Err(fs::TryLockError::WouldBlock)) = lock.as_ref().map(fs::File::try_lock_shared) {
        bail!("Der DLSS Manager wechselt gerade DLLs. Danach erneut versuchen.")
    }
    let history = swap::snapshots(data);
    for dir in listed(&data.join("backups"))? {
        if !dir.is_dir() || history.iter().any(|(known, _)| *known == dir) {
            continue;
        }
        // The journal is written before the first backup, so without both nothing had happened.
        let harmless = !dir.join("journal.json").try_exists()?
            && !listed(&dir)?
                .iter()
                .any(|p| p.extension().is_some_and(|e| e == "bak"));
        if !harmless {
            bail!(
                "Das Protokoll der Sicherung {} ist nicht lesbar. Ob Spieldateien getauscht sind, ist damit unklar.",
                dir.display()
            )
        }
    }
    let mut games: BTreeMap<PathBuf, Swapped> = BTreeMap::new();
    for entry in history {
        let s = &entry.1;
        if !s.live() {
            continue;
        }
        let game = s.game.clone();
        let (open, all) = (s.open(), s.files());
        let held = swap::swapped(&vec![entry], &game);
        let found = games.entry(game.clone()).or_insert_with(|| Swapped {
            game: game.clone(),
            ..Default::default()
        });
        found.interrupted |= open;
        if open || held.is_empty() {
            // Unknown files, for example on a drive that is not mounted.
            found.files.extend(all.lines().map(PathBuf::from))
        } else {
            found.files.extend(
                held.iter()
                    .filter_map(|p| p.strip_prefix(&game).ok().map(PathBuf::from)),
            )
        }
    }
    Ok(games.into_values().collect())
}

/// Where the profile launcher is or may be entered.
#[derive(Debug, Default, PartialEq)]
pub struct Starters {
    /// Games whose launch options in Steam contain it.
    pub steam: BTreeSet<String>,
    /// Other games with saved profiles.
    pub profiles: BTreeSet<String>,
    /// Files of Steam or of this program that could not be read.
    pub unreadable: Vec<PathBuf>,
    pub steam_found: bool,
}

const STEAM: [&str; 5] = [
    ".local/share/Steam",
    ".steam/steam",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ".snap/steam/common/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];

fn content(path: &Path) -> Result<Option<Vec<u8>>> {
    const MAX: u64 = 64 << 20;
    let file = match library::open_regular(path) {
        Err(e) if missing(&e) => return Ok(None),
        file => file?,
    };
    let mut data = Vec::new();
    file.take(MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX {
        bail!("zu groß")
    }
    Ok(Some(data))
}
/// The profile key in launch options such as `'/…/dlss-manager' --run KEY %command%`.
fn key(options: &str) -> Option<&str> {
    let (_, rest) = options.split_once("--run ")?;
    let key = rest.split_whitespace().next()?;
    (key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())).then_some(key)
}
/// Launch options per app from `localconfig.vdf`, `None` if the file is damaged.
fn launch_options(text: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut key: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => path.push(key.take()?),
            '}' => {
                path.pop()?;
                key = None
            }
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            '"' => {
                let mut token = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => token.push(chars.next()?),
                        c => token.push(c),
                    }
                }
                let Some(name) = key.take() else {
                    key = Some(token);
                    continue;
                };
                if name.eq_ignore_ascii_case("LaunchOptions")
                    && let [.., apps, id] = path.as_slice()
                    && apps.eq_ignore_ascii_case("apps")
                {
                    out.push((id.clone(), token))
                }
            }
            _ => {}
        }
    }
    (path.is_empty() && text.contains('{')).then_some(out)
}
/// Name and launch options of the games that were added by hand, from `shortcuts.vdf`.
fn shortcut_options(data: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut name = String::new();
    // Text values are stored as 0x01, key, 0x00, value, 0x00.
    let mut parts = data.split(|b| *b == 0).peekable();
    while let Some(part) = parts.next() {
        let is = |key: &[u8]| {
            part.len() > key.len()
                && part[part.len() - key.len() - 1] == 1
                && part[part.len() - key.len()..].eq_ignore_ascii_case(key)
        };
        let value = |v: Option<&&[u8]>| String::from_utf8_lossy(v.unwrap_or(&&b""[..])).into();
        if is(b"appname") {
            name = value(parts.peek())
        } else if is(b"launchoptions") {
            out.push((name.clone(), value(parts.peek())))
        }
    }
    out
}
pub fn starters(data: &Path, home: &Path, games: &[Game]) -> Starters {
    let mut found = Starters::default();
    let mut books: BTreeMap<String, PathBuf> = BTreeMap::new();
    for path in library::entries(&data.join("profiles")) {
        // Copies such as `….alpha1.json` are not in use.
        if !path
            .file_name()
            .and_then(|n| n.to_str()?.strip_suffix(".json"))
            .is_some_and(|n| n.len() == 64)
        {
            continue;
        }
        match Book::read(&path) {
            Ok(b) if path == book::file(data, &b.root) => {
                books.insert(profile::id(&b.root), b.root);
            }
            Ok(_) => {}
            Err(_) => found.unreadable.push(path),
        }
    }
    let folder = |root: &Path| {
        games.iter().find(|g| g.root == root).map_or_else(
            || {
                root.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |g| g.name.clone(),
        )
    };
    let mut used = BTreeSet::new();
    let mut add = |options: &str, name: Option<String>, fallback: String| {
        if let Some(key) = key(options) {
            let key = key.to_ascii_lowercase();
            let name = name.or_else(|| books.get(&key).map(|r| folder(r)));
            used.insert(key);
            found.steam.insert(name.unwrap_or(fallback));
        }
    };
    let mut seen = BTreeSet::new();
    for steam in STEAM {
        let Ok(users) = home.join(steam).join("userdata").canonicalize() else {
            continue;
        };
        if !seen.insert(users.clone()) {
            continue;
        }
        for user in library::entries(&users) {
            let path = user.join("config/localconfig.vdf");
            match content(&path).map(|c| {
                c.map(|c| launch_options(&String::from_utf8_lossy(&c)).context("beschädigt"))
            }) {
                Ok(None) => {}
                Ok(Some(Ok(list))) => {
                    found.steam_found = true;
                    for (id, options) in list {
                        let name = games
                            .iter()
                            .find(|g| g.steam.is_some_and(|n| n.to_string() == id))
                            .map(|g| g.name.clone());
                        add(&options, name, format!("Steam-Spiel {id}"))
                    }
                }
                _ => found.unreadable.push(path),
            }
            let path = user.join("config/shortcuts.vdf");
            match content(&path) {
                Ok(None) => {}
                Ok(Some(c)) => {
                    for (name, options) in shortcut_options(&c) {
                        let name = (!name.trim().is_empty()).then_some(name);
                        add(&options, name, "Hinzugefügtes Spiel ohne Namen".into())
                    }
                }
                Err(_) => found.unreadable.push(path),
            }
        }
    }
    found.profiles = books
        .iter()
        .filter(|(key, _)| !used.contains(*key))
        .map(|(_, root)| format!("{} · {}", folder(root), root.display()))
        .collect();
    found
}
/// For the command line. The folder list of the user belongs to the known games.
pub fn find_starters(data: &Path) -> Result<Starters> {
    let base = directories::BaseDirs::new().context("Kein Benutzerverzeichnis verfügbar")?;
    let manual = storage::load(&data.join("folders.json")).unwrap_or_default();
    Ok(starters(data, base.home_dir(), &library::discover(manual)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog, library::NAMES, profile::Profile, swap::Change, testpe::dll};

    fn write(path: PathBuf, text: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    struct Setup {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        game: PathBuf,
    }
    impl Setup {
        /// Two swaps of the same file, so only the newest backup has the installed version.
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let base = tmp.path().canonicalize().unwrap();
            let t = Self {
                data: base.join("data"),
                game: base.join("Mein Spiel"),
                _tmp: tmp,
            };
            fs::create_dir_all(&t.data).unwrap();
            let path = t.game.join("bin").join(NAMES[0]);
            write(path.clone(), dll(NAMES[0], [3, 7, 0, 0], b""));
            for version in [1, 2] {
                let bytes = dll(NAMES[0], [310, version, 0, 0], b"");
                let change = Change {
                    path: path.clone(),
                    before: catalog::read(&path).unwrap().1,
                    after: catalog::put(&t.data, 0, &bytes, "Test").unwrap(),
                };
                let guard = swap::lock(&t.data).unwrap();
                swap::apply(&guard, &t.data, &t.game, &[change]).unwrap();
            }
            t
        }
        fn expected(&self, interrupted: bool) -> Vec<Swapped> {
            vec![Swapped {
                game: self.game.clone(),
                files: [Path::new("bin").join(NAMES[0])].into(),
                interrupted,
            }]
        }
        fn journal(&self, newest: usize) -> PathBuf {
            swap::snapshots(&self.data)[newest].0.join("journal.json")
        }
    }
    #[test]
    fn swaps_count_until_they_are_taken_back() {
        let t = Setup::new();
        assert_eq!(swapped(&t.data).unwrap(), t.expected(false));
        // An unmounted drive does not make the backups dispensable.
        let away = t.game.with_extension("weg");
        fs::rename(&t.game, &away).unwrap();
        assert_eq!(swapped(&t.data).unwrap(), t.expected(false));
        fs::rename(&away, &t.game).unwrap();
        let guard = swap::lock(&t.data).unwrap();
        assert!(swapped(&t.data).is_err());
        drop(guard);
        for _ in 0..2 {
            let live = swap::snapshots(&t.data)
                .into_iter()
                .find(|(_, s)| s.live())
                .unwrap();
            swap::restore(&t.data, &live.0).unwrap();
        }
        assert!(swapped(&t.data).unwrap().is_empty());
        assert!(swapped(&t.data.join("fehlt")).unwrap().is_empty());
        assert!(!t.data.join("fehlt").exists());
    }
    #[test]
    fn interrupted_and_damaged_journals_are_never_overlooked() {
        let t = Setup::new();
        let journal = t.journal(0);
        let text = fs::read_to_string(&journal).unwrap();
        fs::write(&journal, text.replace("Angewendet", "Wechsel läuft")).unwrap();
        assert_eq!(swapped(&t.data).unwrap(), t.expected(true));
        fs::write(&journal, "{").unwrap();
        assert!(swapped(&t.data).is_err());
        fs::remove_file(&journal).unwrap();
        assert!(swapped(&t.data).is_err());
        fs::remove_file(journal.with_file_name("0.bak")).unwrap();
        assert_eq!(swapped(&t.data).unwrap(), t.expected(false));
    }
    #[test]
    fn starters_are_found_in_steam_and_other_profiles_are_named() {
        let t = tempfile::tempdir().unwrap();
        let (data, home) = (t.path().join("data"), t.path().join("home"));
        let roots = ["Eins", "Zwei", "Drei", "Vier"].map(|n| t.path().join(n));
        for root in &roots {
            Book::save(&data, root, "Demo", &Profile::default(), None).unwrap();
        }
        let options =
            |root: &Path| format!("'/x y/dlss-manager' --run {} %command%", profile::id(root));
        let config = home.join(".local/share/Steam/userdata/7/config");
        let text = format!(
            r#""UserLocalConfigStore" {{ "apps" {{ "1" {{ "LaunchOptions" "falsch" }} }}
            "Software" {{ "Valve" {{ "Steam" {{ "Apps" {{
              "42" {{ "LastPlayed" "1" "LaunchOptions" "A=\"b\" {}" }}
              "43" {{ "LaunchOptions" "{}" }}
              "44" {{ "LaunchOptions" "mangohud %command%" }} }} }} }} }} }}"#,
            options(&roots[0]),
            options(&roots[1]),
        );
        write(config.join("localconfig.vdf"), &text);
        let mut shortcuts = b"\0shortcuts\0\x000\0\x02appid\0\x01\x02\x03\x04\x01AppName\0Drittes Spiel\0\x01Exe\0/x\0\x01LaunchOptions\0".to_vec();
        shortcuts.extend(options(&roots[2]).bytes());
        shortcuts.extend(b"\0\x02IsHidden\0\0\0\0\0\x08\x08\x08");
        write(config.join("shortcuts.vdf"), &shortcuts);
        fs::create_dir_all(home.join(".steam")).unwrap();
        std::os::unix::fs::symlink(home.join(".local/share/Steam"), home.join(".steam/steam"))
            .unwrap();
        let games = [Game {
            name: "Erstes Spiel".into(),
            steam: Some(42),
            ..Default::default()
        }];
        let found = starters(&data, &home, &games);
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(
            found.steam,
            names(&["Drittes Spiel", "Erstes Spiel", "Zwei"])
        );
        assert_eq!(
            found.profiles,
            names(&[&format!("Vier · {}", roots[3].display())])
        );
        assert!(found.steam_found && found.unreadable.is_empty());

        // A damaged file is reported and the profiles still name every game.
        write(config.join("localconfig.vdf"), &text[..text.len() / 2]);
        fs::remove_file(config.join("shortcuts.vdf")).unwrap();
        let found = starters(&data, &home, &games);
        assert_eq!((found.unreadable.len(), found.profiles.len()), (1, 4));
        for n in 0..text.len() {
            if text.is_char_boundary(n) {
                launch_options(&text[..n]);
            }
        }
        for n in 0..shortcuts.len() {
            shortcut_options(&shortcuts[..n]);
        }
    }
}
