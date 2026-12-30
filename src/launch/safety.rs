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
            let e = fails(t.back(root), "ist getauscht, lässt sich aber nicht lesen");
            assert!(!e.contains("passen bereits"), "{e}");
        }
        let removed = activation::remove(&t.data, &root, "Neu 0", &p, None);
        fails(removed, "ist getauscht, lässt sich aber nicht lesen");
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
impl World {
    /// Moves a folder like Steam or a file manager would.
    fn shift(&self, from: &Path, to: &str) -> PathBuf {
        let to = self.base.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(from, &to).unwrap();
        to
    }
    /// The folders that the user has added in the app.
    fn add(&self, roots: &[&Path]) {
        storage::save(&self.data.join("folders.json"), &roots).unwrap()
    }
    fn newest(&self) -> PathBuf {
        swap::snapshots(&self.data)[0].0.clone()
    }
    fn moved(&self, root: &Path) -> Vec<swap::Moved> {
        confirm::inventory(&self.data, root).moved
    }
    fn original(&self) -> Item {
        let all = catalog::items(&self.data).into_iter();
        let mut old = all.filter(|i| i.version == "3.7.0.0");
        old.next().expect("Das Original fehlt im Katalog")
    }
    /// Neither the backup nor the copy in the catalog may go.
    #[track_caller]
    fn keeps_the_original(&self, dir: &Path) {
        swap::remove(&self.data, &[dir.to_owned()]).unwrap();
        assert!(dir.join("0.bak").exists());
        catalog::usage::remove(&self.data, &[self.original().sha]).unwrap();
        self.original();
    }
}
const FOREIGN: &str = "die kein Original ist";

#[test]
fn a_moved_game_is_no_original_and_gets_its_swaps_back() {
    let t = world();
    let (a, b) = (t.library("A"), t.library("B"));
    let old = t.game("A/steamapps/common/Demo");
    manifest(&a, 42, "Demo", 4, 100);
    t.swap(&old, 0);
    let dir = t.newest();
    let new = t.shift(&old, "B/steamapps/common/Demo");
    fs::remove_file(a.join("appmanifest_42.acf")).unwrap();
    manifest(&b, 42, "Demo", 4, 100);

    // Nothing takes the swapped file for the original, and nothing gives the backup up.
    let e = fails(t.back(&new), FOREIGN);
    assert!(!e.contains("passen bereits"), "{e}");
    let p = Profile::default();
    Book::set_active(&t.data, &new, "Leer", &p).unwrap();
    Book::save(&t.data, &new, "Leer", &p, None).unwrap();
    fails(activation::remove(&t.data, &new, "Leer", &p, None), FOREIGN);
    let place = new.display().to_string();
    fails(swap::restore(&t.data, &dir), &place);
    fails(swap::accept(&t.data, &dir), &place);
    assert_eq!(swap::backups(&t.data)[0].moved.as_ref(), Some(&new));
    t.keeps_the_original(&dir);
    // The uninstaller names the folder that the user can find.
    assert_eq!(crate::removal::swapped(&t.data).unwrap()[0].game, new);
    fs::remove_file(crate::book::file(&t.data, &new)).unwrap();

    let moved = t.moved(&new);
    assert_eq!((&moved[0].from, moved[0].held.len()), (&old, 1));
    activation::transfer(&t.data, &new, &old).unwrap();
    assert!(t.moved(&new).is_empty());
    let book = Book::open(&t.data, &new).unwrap();
    assert_eq!(
        (book.selected.as_str(), book.active),
        ("Neu 0", Some(t.pin(&new, 0)))
    );
    assert_eq!(book.profiles["Neu 0"], t.pin(&new, 0));
    // The entry in Steam still names the old folder.
    for root in [&old, &new] {
        let start = t.start(root).unwrap();
        assert_eq!((start.game, start.profile), (new.clone(), "Neu 0".into()));
    }
    t.back(&new).unwrap();
    assert_eq!(version(&new), "3.7.0.0");
    swap::remove(&t.data, &[dir]).unwrap();
}
#[test]
fn a_move_is_noticed_even_after_the_swap_was_given_up() {
    let t = world();
    let old = t.game("Spiele/Demo/bin");
    t.game("Spiele/Anderes");
    t.swap(&old, 0);
    t.swap(&old, 1);
    let game = t.shift(old.parent().unwrap(), "Platte/Umbenannt");
    // The app does not know the new place yet, and the user takes the game for deleted.
    for (dir, _) in swap::snapshots(&t.data) {
        swap::accept(&t.data, &dir).unwrap();
    }
    // Both the program folder and the whole game lead to it.
    for root in [&game, &game.join("bin")] {
        fails(t.back(root), FOREIGN);
        t.add(&[root]);
        t.keeps_the_original(&swap::snapshots(&t.data)[1].0);
    }
    activation::transfer(&t.data, &game, &old).unwrap();
    t.back(&game).unwrap();
    assert_eq!(version(&game.join("bin")), "3.7.0.0");
    // And back to the first place.
    t.swap(&game.join("bin"), 0);
    let bin = t.shift(&game, "Spiele/Demo").join("bin");
    assert_eq!(bin, old);
    fails(t.back(&old), FOREIGN);
    activation::transfer(&t.data, &old, &game.join("bin")).unwrap();
    t.start(&old).unwrap();
    t.back(&old).unwrap();
    assert_eq!(version(&old), "3.7.0.0");
}
#[test]
fn a_deleted_game_can_be_cleaned_up() {
    let t = world();
    let root = t.game("Spiele/Demo");
    let other = t.game("Spiele/Anderes");
    t.add(&[&other]);
    t.swap(&root, 0);
    let dir = t.newest();
    fs::remove_dir_all(&root).unwrap();
    assert!(t.moved(&other).is_empty());
    let b = &swap::backups(&t.data)[0];
    assert!(b.gone && b.moved.is_none());
    swap::accept(&t.data, &dir).unwrap();
    let text = swap::remove(&t.data, std::slice::from_ref(&dir)).unwrap();
    assert!(text.contains("1 Sicherung entfernt"), "{text}");
    assert!(!dir.join("0.bak").exists());
    catalog::usage::remove(&t.data, &[t.original().sha]).unwrap();
    let left = catalog::items(&t.data);
    assert!(left.iter().all(|i| i.version != "3.7.0.0"));
}
#[test]
fn the_same_file_in_another_game_is_only_asked_about_when_unclear() {
    let t = world();
    let apps = t.library("Lib");
    let (first, second) = (
        t.game("Lib/steamapps/common/Eins"),
        t.game("Lib/steamapps/common/Zwei"),
    );
    manifest(&apps, 1, "Eins", 4, 1);
    manifest(&apps, 2, "Zwei", 4, 1);
    let free = t.game("Spiele/Frei");
    t.add(&[&free]);
    t.swap(&first, 0);
    let dir = t.newest();
    // The others bring the same version along.
    for root in [&second, &free] {
        fs::copy(first.join(NAME), root.join(NAME)).unwrap();
        t.back(root).unwrap();
    }
    fs::remove_dir_all(&first).unwrap();
    // Steam says that this is another game.
    t.back(&second).unwrap();
    // Here nobody can know.
    fails(t.back(&free), FOREIGN);
    fails(swap::accept(&t.data, &dir), "Frei");
    swap::decline(&t.data, &free, &first).unwrap();
    t.back(&free).unwrap();
    assert_eq!(version(&free), "310.1.0.0");
    swap::accept(&t.data, &dir).unwrap();
    swap::remove(&t.data, std::slice::from_ref(&dir)).unwrap();
    assert!(!dir.join("0.bak").exists());
}
#[test]
fn two_places_for_one_moved_game_need_a_decision() {
    let t = world();
    let old = t.game("Spiele/Demo");
    t.swap(&old, 0);
    let new = t.shift(&old, "Platte/Demo");
    let copy = t.game("Kopie/Demo");
    fs::copy(new.join(NAME), copy.join(NAME)).unwrap();
    t.add(&[&new, &copy]);
    for (root, other) in [(&new, &copy), (&copy, &new)] {
        fails(t.back(root), FOREIGN);
        let e = activation::transfer(&t.data, root, &old);
        fails(e, &format!("Auch in {}", other.display()));
        assert_eq!(swap::snapshots(&t.data)[0].1.game, old);
    }
    swap::decline(&t.data, &copy, &old).unwrap();
    activation::transfer(&t.data, &new, &old).unwrap();
    t.back(&new).unwrap();
    assert_eq!(version(&new), "3.7.0.0");
}
#[test]
fn moved_and_then_updated_keeps_the_new_files() {
    let t = world();
    let (a, b) = (t.library("A"), t.library("B"));
    let old = t.game("A/steamapps/common/Demo");
    manifest(&a, 42, "Demo", 4, 100);
    t.swap(&old, 0);
    let new = t.shift(&old, "B/steamapps/common/Demo");
    fs::remove_file(a.join("appmanifest_42.acf")).unwrap();
    manifest(&b, 42, "Demo", 4, 200);
    write(&new, 4);
    // Nothing of ours is left, so nothing is blocked. The profiles can still come along.
    t.back(&new).unwrap();
    let moved = t.moved(&new);
    assert!(moved[0].held.is_empty() && moved[0].from == old);
    activation::transfer(&t.data, &new, &old).unwrap();
    let book = Book::open(&t.data, &new).unwrap();
    assert!(book.is_active("Leer") && book.profiles.contains_key("Neu 0"));
    t.back(&new).unwrap();
    assert_eq!(version(&new), "4.7.0.0");
    // The update may as well have brought the swapped version.
    let dir = t.newest();
    fs::write(new.join(NAME), dll(NAME, [310, 1, 0, 0], b"")).unwrap();
    fails(swap::restore(&t.data, &dir), "aktualisiert");
}
#[test]
fn an_interrupted_transfer_can_be_repeated() {
    for writes in 0..5 {
        let t = world();
        let old = t.game("Spiele/Demo");
        t.swap(&old, 0);
        t.swap(&old, 1);
        t.back(&old).unwrap();
        t.swap(&old, 0);
        t.swap(&old, 1);
        let new = t.shift(&old, "Platte/Demo");
        swap::hooks::WRITES.set(Some(writes));
        let result = activation::transfer(&t.data, &new, &old);
        swap::hooks::WRITES.set(None);
        fails(result, "noch einmal versuchen");
        // Either the rest is found again, or what is there leads to the original on its own.
        let open = !t.moved(&new).is_empty();
        assert!(open || writes >= 2);
        if open {
            fails(t.back(&new), FOREIGN);
            activation::transfer(&t.data, &new, &old).unwrap();
        }
        assert!(t.moved(&new).is_empty());
        let book = Book::open(&t.data, &new).unwrap();
        assert_eq!((book.profiles.len(), book.is_active("Neu 1")), (4, true));
        t.back(&new).unwrap();
        assert_eq!(version(&new), "3.7.0.0");
    }
}
#[test]
fn swaps_made_after_the_move_lead_back_to_the_first_original() {
    let t = world();
    let old = t.game("Spiele/Demo");
    t.swap(&old, 0);
    let first = t.newest();
    let new = t.shift(&old, "Platte/Demo");
    // Older versions took the file for the original and allowed another swap.
    swap::decline(&t.data, &new, &old).unwrap();
    t.swap(&new, 1);
    journal(&first, |v| {
        v.as_object_mut().unwrap().remove("other");
    });
    fails(t.back(&new), FOREIGN);
    activation::transfer(&t.data, &new, &old).unwrap();
    t.back(&new).unwrap();
    assert_eq!(version(&new), "3.7.0.0");
}
impl World {
    /// The profile file is gone, or no profile is active any more.
    fn without_profile(&self, root: &Path, file: bool) {
        if file {
            crate::book::set_aside(&self.data, root).unwrap();
            return;
        }
        let book = Book::open(&self.data, root).unwrap();
        let p = &book.profiles[&book.selected];
        Book::remove(&self.data, root, &book.selected, p).unwrap();
    }
}
#[test]
fn a_start_without_a_profile_checks_swapped_files() {
    for file in [true, false] {
        let t = world();
        let apps = t.library("Lib");
        let root = t.game("Lib/steamapps/common/Demo");
        manifest(&apps, 42, "Demo", 4, 1);
        t.swap(&root, 0);
        t.without_profile(&root, file);
        let notes = t.start(&root).unwrap().notes;
        assert!(notes[0].contains("ohne Profil"), "{notes:?}");
        assert!(notes[1].contains("noch getauschte DLLs"), "{notes:?}");
        manifest(&apps, 42, "Demo", 1026, 1);
        fails(t.start(&root), "Steam ändert gerade");
        manifest(&apps, 42, "Demo", 4, 1);
        let guard = root.join("BEService.exe");
        fs::write(&guard, "").unwrap();
        fails(t.start(&root), "Anti-Cheat");
        fs::remove_file(&guard).unwrap();
        fs::remove_file(apps.join("appmanifest_42.acf")).unwrap();
        fails(t.start(&root), "nicht vollständig prüfen");
        manifest(&apps, 42, "Demo", 4, 1);
        let mode = |mode| {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(root.join(NAME), mode).unwrap()
        };
        mode(0);
        if fs::read(root.join(NAME)).is_err() {
            fails(t.start(&root), "lässt sich nicht lesen");
        }
        mode(0o644);
        // With its own files the game starts whatever else is there, like without this app.
        swap::restore(&t.data, &t.newest()).unwrap();
        fs::write(&guard, "").unwrap();
        manifest(&apps, 42, "Demo", 1026, 1);
        assert_eq!(t.start(&root).unwrap().notes.len(), 1);
    }
}
#[test]
fn a_start_with_the_old_folder_looks_for_the_swapped_files() {
    for file in [true, false] {
        let t = world();
        let (a, b) = (t.library("A"), t.library("B"));
        let old = t.game("A/steamapps/common/Demo");
        manifest(&a, 42, "Demo", 4, 1);
        t.swap(&old, 0);
        t.without_profile(&old, file);
        let new = t.shift(&old, "B/steamapps/common/Demo");
        fs::remove_file(a.join("appmanifest_42.acf")).unwrap();
        // Nobody knows where the game is.
        fails(t.start(&old), "fehlt oder wurde verschoben");
        manifest(&b, 42, "Demo", 4, 1);
        fails(t.start(&old), &new.display().to_string());
        // Started from the new folder, anti-cheat stops it as well.
        Book::save(&t.data, &new, "Neu", &Profile::default(), None).unwrap();
        t.start(&new).unwrap();
        fs::write(new.join("BEService.exe"), "").unwrap();
        fails(t.start(&new), "Anti-Cheat");
        // Steam has put its own files there.
        write(&new, 3);
        let notes = t.start(&old).unwrap().notes;
        assert!(notes[1].contains("eigene DLLs"), "{notes:?}");
    }
}
