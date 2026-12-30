//! What must not happen to the game's own files, across everything from the swap to the start.
use super::*;
use crate::{activation, catalog::Item, library::root::HOME, profile::Profile, testpe::dll};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    time::Instant,
};

const NAME: &str = library::NAMES[0];
const PROTECTED: u32 = 553850;
struct World {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    data: PathBuf,
    /// Two versions that are in the catalog.
    new: [Item; 2],
}
fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let data = base.join("data");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(base.join("home")).unwrap();
    HOME.set(Some(base.join("home")));
    let put = |v| catalog::put(&data, 0, &dll(NAME, [310, v, 0, 0], b""), "Test").unwrap();
    World {
        new: [put(1), put(2)],
        _tmp: tmp,
        base,
        data,
    }
}
fn version(root: &Path) -> String {
    catalog::read(&root.join(NAME)).unwrap().1.version
}
fn write(root: &Path, major: u16) {
    fs::create_dir_all(root).unwrap();
    fs::write(root.join(NAME), dll(NAME, [major, 7, 0, 0], b"")).unwrap()
}
#[track_caller]
fn fails<T>(result: Result<T>, reason: &str) -> String {
    let e = format!("{:#}", result.err().expect("Es gab keinen Fehler"));
    assert!(e.contains(reason), "{e}");
    e
}
impl World {
    /// A game folder with the version 3.7.
    fn game(&self, root: &str) -> PathBuf {
        let root = self.base.join(root);
        write(&root, 3);
        root
    }
    /// A Steam library that Steam knows, like the ones on other drives.
    fn library(&self, name: &str) -> PathBuf {
        let lib = self.base.join(name);
        fs::create_dir_all(lib.join("steamapps")).unwrap();
        let steam = self.base.join("home/.local/share/Steam/steamapps");
        fs::create_dir_all(&steam).unwrap();
        let file = steam.join("libraryfolders.vdf");
        let known = fs::read_to_string(&file).unwrap_or(r#""libraryfolders" { }"#.into());
        let n = known.matches("path").count();
        let new = format!(r#""{n}" {{ "path" "{}" }} }}"#, lib.display());
        fs::write(&file, known.strip_suffix('}').unwrap().to_owned() + &new).unwrap();
        lib.join("steamapps")
    }
    fn pin(&self, root: &Path, n: usize) -> Profile {
        let mut p = Profile::default();
        p.dlls.insert(root.join(NAME), self.new[n].sha.clone());
        p
    }
    fn activate(&self, root: &Path, name: &str, p: &Profile) -> Result<String> {
        let book = Book::open(&self.data, root)?;
        let known = book.profiles.get(name);
        activation::activate(&self.data, root, name, p, known, &Runner::default(), None)
    }
    /// Swaps in the version `n`.
    fn swap(&self, root: &Path, n: usize) {
        self.activate(root, &format!("Neu {n}"), &self.pin(root, n))
            .unwrap();
    }
    fn back(&self, root: &Path) -> Result<String> {
        self.activate(root, "Leer", &Profile::default())
    }
    fn start(&self, root: &Path) -> Result<Start> {
        let mut start = Start::default();
        let runner = |_: &Path| Runner::default();
        prepare(&self.data, &profile::id(root), &mut start, |_| true, runner)?;
        Ok(start)
    }
}
fn manifest(steamapps: &Path, id: u32, folder: &str, flags: u32, build: u32) {
    let text = format!(
        r#""AppState" {{ "appid" "{id}" "name" "{folder}" "installdir" "{folder}" "StateFlags" "{flags}" "buildid" "{build}" }}"#
    );
    fs::write(steamapps.join(format!("appmanifest_{id}.acf")), text).unwrap()
}

#[test]
fn steam_games_behind_links_are_recognised() {
    // The folder of all games is a link.
    let t = world();
    let apps = t.library("Lib");
    let root = t.game("Platte/Ablage/Demo");
    symlink(t.base.join("Platte/Ablage"), apps.join("common")).unwrap();
    // Only the game folder is a link.
    let other = t.library("Zwei");
    let single = t.game("SSD/Spiele/Einzeln/bin");
    let single = single.parent().unwrap();
    fs::create_dir(other.join("common")).unwrap();
    symlink(single, other.join("common/Einzeln")).unwrap();
    for (apps, root, folder) in [(&apps, root.as_path(), "Demo"), (&other, single, "Einzeln")] {
        let state = |id, flags| {
            let _ = fs::remove_file(apps.join("appmanifest_42.acf"));
            manifest(apps, id, folder, flags, 7);
            library::inventory(root)
        };
        let inv = state(42, 1026);
        assert_eq!((inv.update, inv.steam[&42]), (SteamUpdate::Running, 7));
        assert!(!inv.incomplete && inv.protected.is_empty() && inv.game_root == root);
        let games = library::discover(vec![]);
        assert!(games.iter().any(|g| g.root == root && g.steam.is_some()));
        let inv = state(PROTECTED, 4);
        assert_eq!(inv.protected, ["nProtect GameGuard"]);
        fs::remove_file(apps.join(format!("appmanifest_{PROTECTED}.acf"))).unwrap();
        // Certainly from Steam, but what it says about the game is unknown.
        let inv = library::inventory(root);
        assert!(inv.incomplete && inv.reasons()[0].contains("Steam führt dafür kein Spiel"));
    }
    // A program folder inside leads to the same answer.
    manifest(&other, PROTECTED, "Einzeln", 4, 7);
    let inv = library::inventory(&single.join("bin"));
    assert_eq!((inv.protected.len(), inv.game_root.as_path()), (1, single));
    manifest(&apps, 42, "Demo", 4, 7);
    let p = t.pin(&root, 0);
    t.activate(&root, "Neu", &p).unwrap();
    manifest(&apps, 42, "Demo", 1026, 7);
    fails(t.start(&root), "Steam ändert gerade");
    manifest(&apps, 42, "Demo", 4, 7);
    manifest(&apps, PROTECTED, "Demo", 4, 7);
    fails(t.start(&root), "Anti-Cheat");
    // Games next to Steam have nothing to do with it.
    let free = t.game("Spiele/Frei");
    let inv = library::inventory(&free);
    assert!(!inv.incomplete && inv.steam.is_empty());
}
#[test]
fn flatpak_steam_and_its_linked_games_are_recognised() {
    let t = world();
    let home = t.base.join("home");
    let apps = flatpak::private(&home).join(".local/share/Steam/steamapps");
    fs::create_dir_all(&apps).unwrap();
    let root = t.game("Platte/Demo");
    symlink(t.base.join("Platte"), apps.join("common")).unwrap();
    // Inside of the sandbox the library has the path of a Steam without one.
    let inside = home.join(".local/share/Steam");
    let list = format!(
        r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
        inside.display()
    );
    fs::write(apps.join("libraryfolders.vdf"), list).unwrap();
    manifest(&apps, PROTECTED, "Demo", 1026, 7);
    let inv = library::inventory(&root);
    assert_eq!(inv.protected, ["nProtect GameGuard"]);
    assert_eq!(inv.update, SteamUpdate::Running);
    let games = library::discover(vec![]);
    assert!(games.iter().any(|g| g.root == root && g.sandboxed()));
}
#[test]
#[ignore = "Measures the search for a manifest in large libraries"]
fn manifest_search_is_quick() {
    let t = world();
    for n in 0..6 {
        let apps = t.library(&format!("Lib {n}"));
        for g in 0..300 {
            fs::create_dir_all(apps.join(format!("common/Spiel {g}"))).unwrap();
            manifest(&apps, 1000 * n + g, &format!("Spiel {g}"), 4, 1);
        }
    }
    for root in [
        t.game("Spiele/Frei"),
        t.base.join("Lib 5/steamapps/common/Spiel 7"),
    ] {
        let start = Instant::now();
        for _ in 0..20 {
            library::update(&root);
        }
        println!("{}: {:?}", root.display(), start.elapsed() / 20);
    }
}
/// Gives a backup the name it would have had with a clock that is off by this many hours.
fn clock(dir: &Path, hours: i64) -> PathBuf {
    let time = chrono::Utc::now() + chrono::Duration::hours(hours);
    let to = dir.with_file_name(time.format("%Y-%m-%d_%H-%M-%S_%f").to_string());
    fs::rename(dir, &to).unwrap();
    to
}
fn journal(dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let file = dir.join("journal.json");
    let mut v: serde_json::Value = storage::load(&file).unwrap();
    edit(&mut v);
    storage::save(&file, &v).unwrap()
}
#[test]
fn swaps_keep_their_order_when_the_clock_is_set_back() {
    let t = world();
    let root = t.game("Spiele/Demo");
    t.swap(&root, 0);
    let first = clock(&swap::snapshots(&t.data)[0].0, 1);
    t.swap(&root, 1);
    let history = swap::snapshots(&t.data);
    assert_eq!(history[1].0, first);
    assert_eq!(swap::swapped(&history, &root), [root.join(NAME)]);
    fails(
        swap::restore(&t.data, &first),
        "später noch einmal gewechselt",
    );
    t.back(&root).unwrap();
    assert_eq!(version(&root), "3.7.0.0");
    // The same way back by hand, one backup after the other.
    t.swap(&root, 0);
    let first = clock(&swap::snapshots(&t.data)[0].0, 1);
    t.swap(&root, 1);
    let second = swap::snapshots(&t.data)[0].0.clone();
    swap::restore(&t.data, &second).unwrap();
    swap::restore(&t.data, &first).unwrap();
    assert_eq!(version(&root), "3.7.0.0");
}
#[test]
fn backups_of_older_versions_stay_in_order() {
    let t = world();
    let root = t.game("Spiele/Demo");
    let old = |hours| {
        let dir = clock(&swap::snapshots(&t.data)[0].0, hours);
        journal(&dir, |v| {
            let v = v.as_object_mut().unwrap();
            for key in ["order", "steam", "other"] {
                v.remove(key);
            }
        });
        dir
    };
    t.swap(&root, 0);
    let first = old(-3);
    t.swap(&root, 1);
    let second = old(-2);
    // This one lies between the others by its name.
    t.swap(&root, 0);
    let third = clock(&swap::snapshots(&t.data)[0].0, -5);
    let dirs: Vec<_> = swap::snapshots(&t.data)
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    assert_eq!(dirs, [third, second, first]);
    t.back(&root).unwrap();
    assert_eq!(version(&root), "3.7.0.0");
}
#[test]
fn an_unreadable_swapped_file_is_no_original() {
    let t = world();
    let root = t.game("Spiele/Demo/bin");
    t.swap(&root, 0);
    let p = t.pin(&root, 0);
    // The file itself, then the folder that it lies in.
    for path in [root.join(NAME), root.clone()] {
        let mode = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        mode(0);
        if fs::read_dir(&root).is_ok() && fs::read(root.join(NAME)).is_ok() {
            // Root reads everything.
            mode(0o755);
            return;
        }
        let game = root.parent().unwrap();
        for root in [&root, game] {
            let e = fails(t.back(root), "lässt sich aber nicht lesen");
            assert!(!e.contains("passen bereits"), "{e}");
        }
        let removed = activation::remove(&t.data, &root, "Neu 0", &p, None);
        fails(removed, "lässt sich aber nicht lesen");
        mode(0o755);
    }
    assert_eq!(Book::open(&t.data, &root).unwrap().selected, "Neu 0");
    t.back(&root).unwrap();
    assert_eq!(version(&root), "3.7.0.0");
}
#[test]
fn an_update_may_have_brought_the_swapped_version() {
    let t = world();
    let apps = t.library("Lib");
    let root = t.game("Lib/steamapps/common/Demo");
    manifest(&apps, 42, "Demo", 4, 100);
    let p = t.pin(&root, 0);
    t.swap(&root, 0);
    let dir = swap::snapshots(&t.data)[0].0.clone();
    // The update ships the version that was swapped in.
    manifest(&apps, 42, "Demo", 4, 200);
    let ask = "seit dem DLL-Wechsel aktualisiert";
    fails(t.back(&root), ask);
    fails(swap::restore(&t.data, &dir), ask);
    let e = fails(
        activation::remove(&t.data, &root, "Neu 0", &p, None),
        "Update",
    );
    assert_eq!(version(&root), "310.1.0.0");
    assert!(swap::backups(&t.data)[0].updated);
    // With a yes to exactly this question the original returns.
    let question = e.strip_prefix("Es wurde nichts geändert. ").unwrap();
    activation::remove(&t.data, &root, "Neu 0", &p, Some(question)).unwrap();
    assert_eq!(version(&root), "3.7.0.0");
    // Or the file counts as the game's own from now on.
    t.swap(&root, 0);
    let dir = swap::snapshots(&t.data)[0].0.clone();
    assert!(swap::accept(&t.data, &dir).is_err());
    manifest(&apps, 42, "Demo", 4, 300);
    let text = swap::accept(&t.data, &dir).unwrap();
    assert!(text.contains("gehört jetzt zum Spiel"), "{text}");
    t.swap(&root, 1);
    t.back(&root).unwrap();
    assert_eq!(version(&root), "310.1.0.0");
}
#[test]
fn no_question_without_an_update() {
    let t = world();
    let apps = t.library("Lib");
    let steam = t.game("Lib/steamapps/common/Demo");
    manifest(&apps, 42, "Demo", 4, 100);
    let free = t.game("Spiele/Frei");
    for root in [&steam, &free] {
        t.swap(root, 0);
        t.back(root).unwrap();
        assert_eq!(version(root), "3.7.0.0");
    }
    // A replaced file stays, so there is nothing to ask.
    t.swap(&steam, 0);
    manifest(&apps, 42, "Demo", 4, 200);
    write(&steam, 4);
    t.back(&steam).unwrap();
    assert_eq!(version(&steam), "4.7.0.0");
    // Older versions did not note the build.
    t.swap(&steam, 0);
    let dir = swap::snapshots(&t.data)[0].0.clone();
    journal(&dir, |v| {
        v.as_object_mut().unwrap().remove("steam");
    });
    manifest(&apps, 42, "Demo", 4, 300);
    swap::restore(&t.data, &dir).unwrap();
    assert_eq!(version(&steam), "4.7.0.0");
}
