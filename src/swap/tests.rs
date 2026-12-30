use super::*;
use crate::testpe::dll;

struct Setup {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    game: PathBuf,
    changes: Vec<Change>,
}
fn fg(tail: &[u8]) -> Vec<u8> {
    dll(library::NAMES[2], [310, 9, 16, 0], tail)
}
fn setup() -> Setup {
    setup_in("game")
}
/// Two copies of the FG library, both to be replaced.
fn setup_in(game: &str) -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let (data, game) = (tmp.path().join("data"), tmp.path().join(game));
    fs::create_dir_all(&data).unwrap();
    let after = catalog::put(&data, 2, &fg(b"new"), "Test").unwrap();
    let changes = ["a", "b"]
        .map(|d| {
            let path = game.join(d).join(library::NAMES[2]);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, fg(b"")).unwrap();
            Change {
                before: catalog::read(&path).unwrap().1,
                after: after.clone(),
                path,
            }
        })
        .into();
    Setup {
        _tmp: tmp,
        data,
        game,
        changes,
    }
}
impl Setup {
    fn apply(&self, changes: &[Change]) -> Result<PathBuf> {
        apply(&lock(&self.data).unwrap(), &self.data, &self.game, changes)
    }
    fn holds(&self, n: usize, sha: &str) -> bool {
        check(&self.game, &self.changes[n].path, sha).is_ok()
    }
    /// Swaps the given files back to the version of the game.
    fn back(&self, changes: &[Change]) -> PathBuf {
        let back: Vec<_> = changes
            .iter()
            .map(|c| Change {
                path: c.path.clone(),
                before: c.after.clone(),
                after: c.before.clone(),
            })
            .collect();
        self.apply(&back).unwrap()
    }
    fn original(&self, n: usize) -> String {
        let path = &self.changes[n].path;
        original(&snapshots(&self.data), path, &digest(path).unwrap())
    }
    fn swapped(&self) -> Vec<PathBuf> {
        swapped(&snapshots(&self.data), &self.game)
    }
    fn originals(&self) -> bool {
        (0..2).all(|n| self.holds(n, &self.changes[n].before.sha))
    }
    fn state(&self, dir: &Path) -> Snapshot {
        load(&self.data, dir).unwrap()
    }
    /// The state after a crash between the first and the second file.
    fn interrupt(&self) -> PathBuf {
        let dir = self.apply(&self.changes).unwrap();
        fs::write(&self.changes[1].path, fg(b"")).unwrap();
        let mut s = self.state(&dir);
        s.state = SWITCHING.into();
        storage::save(&dir.join("journal.json"), &s).unwrap();
        dir
    }
}
fn reset_hooks() {
    hooks::FREE.set(None);
    hooks::WRITES.set(None);
}

#[test]
fn synthetic_library_is_accepted() {
    let names = library::NAMES;
    for (kind, name) in names.iter().enumerate() {
        let native = family(kind) == Family::Native;
        let b = match native {
            true => crate::elf::library(&format!("{name}.310.9.16"), true, b""),
            false => dll(name, [310, 9, 16, 1], b"tail"),
        };
        let version = if native { "310.9.16" } else { "310.9.16.1" };
        assert_eq!(catalog::inspect(kind, &b).unwrap(), version);
        for other in (0..names.len() + 1).filter(|k| *k != kind) {
            assert!(catalog::inspect(other, &b).is_err());
        }
    }
}
#[test]
fn apply_and_restore() {
    let t = setup();
    let dir = t.apply(&t.changes).unwrap();
    assert!((0..2).all(|n| t.holds(n, &t.changes[n].after.sha)));
    assert_eq!(t.state(&dir).state, APPLIED);
    assert_eq!(swapped(&snapshots(&t.data), &t.game).len(), 2);
    // The original is now in the catalog as well.
    assert_eq!(catalog::items(&t.data).len(), 2);
    restore(&t.data, &dir).unwrap();
    assert!(t.originals());
    assert_eq!(t.state(&dir).state, RESTORED);
    assert!(restore(&t.data, &dir).is_err());
    assert!(swapped(&snapshots(&t.data), &t.game).is_empty());
}
#[test]
fn refuses_wrong_changed_or_protected_targets() {
    let t = setup();
    let mut wrong = t.changes[0].clone();
    wrong.after.kind = 0;
    assert!(t.apply(&[wrong]).is_err());
    let mut gone = t.changes[0].clone();
    gone.after.sha.clear();
    assert!(t.apply(&[gone]).is_err());
    let twice = [t.changes[0].clone(), t.changes[0].clone()];
    assert!(t.apply(&twice).is_err());
    fs::create_dir(t.game.join("BattlEye")).unwrap();
    assert!(t.apply(&t.changes).is_err());
    fs::remove_dir(t.game.join("BattlEye")).unwrap();
    fs::write(&t.changes[0].path, fg(b"update")).unwrap();
    assert!(t.apply(&t.changes).is_err());
    let stored = t.changes[1].after.path(&t.data);
    fs::write(stored, b"damaged").unwrap();
    assert!(t.apply(&t.changes[1..]).is_err());
    assert!(t.holds(1, &t.changes[1].before.sha));
    assert!(snapshots(&t.data).is_empty());
}
#[test]
fn interrupted_swap_is_resumed() {
    let t = setup();
    let dir = t.interrupt();
    let e = t.apply(&t.changes[1..]).unwrap_err().to_string();
    assert!(e.contains("Sicherungen"), "{e}");
    restore(&t.data, &dir).unwrap();
    assert!(t.originals());
}
#[test]
fn interrupted_swap_and_game_update_leave_a_way_out() {
    let t = setup();
    let dir = t.apply(&t.changes).unwrap();
    let mut s = t.state(&dir);
    s.state = SWITCHING.into();
    storage::save(&dir.join("journal.json"), &s).unwrap();
    fs::write(&t.changes[0].path, fg(b"store-update")).unwrap();
    let text = restore(&t.data, &dir).unwrap();
    assert!(text.contains("a/nvngx_dlssg.dll"), "{text}");
    assert!(text.contains("Spielupdate"), "{text}");
    assert!(t.holds(0, &hash(&fg(b"store-update"))));
    assert!(t.holds(1, &t.changes[1].before.sha));
    let s = t.state(&dir);
    assert!(!s.open() && s.note.contains("a/nvngx_dlssg.dll"));
    // The next swap works again and treats the update as the new original.
    let mut next = t.changes[0].clone();
    next.before = catalog::read(&next.path).unwrap().1;
    let update = next.before.sha.clone();
    t.apply(&[next]).unwrap();
    let history = snapshots(&t.data);
    let now = &t.changes[0].after.sha;
    assert_eq!(original(&history, &t.changes[0].path, now), update);
}
#[test]
fn missing_file_does_not_stop_the_rest() {
    let t = setup();
    let dir = t.apply(&t.changes).unwrap();
    fs::remove_file(&t.changes[0].path).unwrap();
    let text = restore(&t.data, &dir).unwrap();
    assert!(text.contains("fehlt im Spielordner"), "{text}");
    assert!(!t.changes[0].path.exists());
    assert!(t.holds(1, &t.changes[1].before.sha));
}
#[test]
fn accepting_the_current_state_keeps_the_way_back() {
    let t = setup();
    let dir = t.interrupt();
    accept(&t.data, &dir).unwrap();
    assert!(t.holds(0, &t.changes[0].after.sha));
    assert!(t.holds(1, &t.changes[1].before.sha));
    let s = t.state(&dir);
    assert_eq!(s.state, APPLIED);
    assert!(accept(&t.data, &dir).is_err());
    restore(&t.data, &dir).unwrap();
    assert!(t.originals());
}
#[test]
fn removed_game_can_be_closed() {
    let t = setup();
    let dir = t.interrupt();
    fs::remove_dir_all(&t.game).unwrap();
    let e = restore(&t.data, &dir).unwrap_err().to_string();
    assert!(e.contains("nicht erreichbar"), "{e}");
    assert!(t.state(&dir).open());
    accept(&t.data, &dir).unwrap();
    assert_eq!(t.state(&dir).state, CLOSED);
    assert!(dir.join("0.bak").is_file());
}
#[test]
fn newer_backup_comes_first() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let third = catalog::put(&t.data, 2, &fg(b"third"), "Test").unwrap();
    let change = Change {
        path: t.changes[0].path.clone(),
        before: t.changes[0].after.clone(),
        after: third.clone(),
    };
    let second = t.apply(&[change]).unwrap();
    assert_eq!(
        original(&snapshots(&t.data), &t.changes[0].path, &third.sha),
        t.changes[0].before.sha
    );
    let e = restore(&t.data, &first).unwrap_err().to_string();
    assert!(e.contains("neuere Sicherung"), "{e}");
    assert!(!e.contains("Spielupdate"), "{e}");
    assert!(t.holds(0, &third.sha));
    restore(&t.data, &second).unwrap();
    restore(&t.data, &first).unwrap();
    assert!(t.originals());
}
#[test]
fn originals_return_from_backup_even_with_protection_markers() {
    let t = setup();
    t.apply(&t.changes).unwrap();
    // The catalog copy is gone, only the backup still has the original.
    let stored = t.changes[0].before.path(&t.data);
    fs::remove_dir_all(stored.parent().unwrap()).unwrap();
    fs::create_dir(t.game.join("EasyAntiCheat")).unwrap();
    t.back(&t.changes);
    assert!(t.originals());
    assert!(swapped(&snapshots(&t.data), &t.game).is_empty());
    assert!(t.apply(&t.changes).is_err());
}
#[test]
fn damaged_backup_falls_back_to_the_catalog() {
    let t = setup();
    let dir = t.apply(&t.changes).unwrap();
    fs::write(dir.join("0.bak"), b"damaged").unwrap();
    restore(&t.data, &dir).unwrap();
    assert!(t.originals());
    let dir = t.apply(&t.changes).unwrap();
    for b in snapshots(&t.data) {
        fs::write(b.0.join("0.bak"), b"damaged").unwrap();
        fs::write(b.0.join("1.bak"), b"damaged").unwrap();
    }
    fs::write(t.changes[0].before.path(&t.data), b"damaged").unwrap();
    let e = restore(&t.data, &dir).unwrap_err().to_string();
    assert!(e.contains("unbrauchbar"), "{e}");
    assert_eq!(t.state(&dir).state, APPLIED);
    assert!(t.holds(0, &t.changes[0].after.sha));
}
#[test]
fn update_with_a_formerly_swapped_version_is_the_new_original() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let second = t.back(&t.changes[..1]);
    assert!(t.swapped().is_empty());
    // The game now ships exactly the version that was swapped in before.
    let shipped = &t.changes[0].after.sha;
    fs::write(&t.changes[0].path, fg(b"new")).unwrap();
    assert_eq!(t.original(0), *shipped);
    assert!(t.swapped().is_empty());
    for dir in [&second, &first] {
        let e = restore(&t.data, dir).unwrap_err().to_string();
        assert!(e.contains("abgeschlossen"), "{e}");
    }
    assert!(t.holds(0, shipped));
    let list = snapshots(&t.data);
    assert!(list.iter().all(|(_, s)| !s.live() && s.status() != APPLIED));
    // Later swaps start from the new original.
    let third = catalog::put(&t.data, 2, &fg(b"third"), "Test").unwrap();
    let change = Change {
        path: t.changes[0].path.clone(),
        before: t.changes[0].after.clone(),
        after: third,
    };
    let dir = t.apply(&[change]).unwrap();
    assert_eq!(t.original(0), *shipped);
    restore(&t.data, &dir).unwrap();
    assert!(t.holds(0, shipped));
}
#[test]
fn swap_after_an_update_ends_the_older_series() {
    let t = setup();
    t.apply(&t.changes[..1]).unwrap();
    let path = &t.changes[0].path;
    fs::write(path, fg(b"update")).unwrap();
    let third = catalog::put(&t.data, 2, &fg(b"third"), "Test").unwrap();
    let change = Change {
        path: path.clone(),
        before: catalog::read(path).unwrap().1,
        after: third,
    };
    t.apply(std::slice::from_ref(&change)).unwrap();
    assert_eq!(t.original(0), change.before.sha);
    t.back(&[change]);
    fs::write(path, fg(b"new")).unwrap();
    assert_eq!(t.original(0), t.changes[0].after.sha);
    assert!(t.swapped().is_empty());
}
#[test]
fn only_the_returned_file_is_settled() {
    let t = setup();
    let first = t.apply(&t.changes).unwrap();
    t.back(&t.changes[..1]);
    let shipped = &t.changes[0].after.sha;
    fs::write(&t.changes[0].path, fg(b"new")).unwrap();
    assert_eq!(t.original(0), *shipped);
    assert_eq!(t.original(1), t.changes[1].before.sha);
    assert_eq!(t.swapped(), [t.changes[1].path.clone()]);
    // The newer backup only holds the settled file and does not stand in the way.
    restore(&t.data, &first).unwrap();
    assert!(t.holds(0, shipped));
    assert!(t.holds(1, &t.changes[1].before.sha));
    // The restored journal still tells that the first file is done.
    assert_eq!(t.original(0), *shipped);
    assert!(t.swapped().is_empty());
}
#[test]
fn interrupted_return_to_the_original() {
    for keep in [true, false] {
        let t = setup();
        t.apply(&t.changes[..1]).unwrap();
        let dir = t.back(&t.changes[..1]);
        // Stopped after the file was replaced, before the journal said so.
        let mut s = t.state(&dir);
        s.state = SWITCHING.into();
        storage::save(&dir.join("journal.json"), &s).unwrap();
        assert!(snapshots(&t.data).iter().all(|(_, s)| s.live()));
        if keep {
            accept(&t.data, &dir).unwrap();
            fs::write(&t.changes[0].path, fg(b"new")).unwrap();
            assert_eq!(t.original(0), t.changes[0].after.sha);
            assert!(t.swapped().is_empty());
        } else {
            restore(&t.data, &dir).unwrap();
            assert!(t.holds(0, &t.changes[0].after.sha));
            assert_eq!(t.original(0), t.changes[0].before.sha);
            assert_eq!(t.swapped().len(), 1);
        }
    }
}
#[test]
fn undoing_a_return_brings_the_swap_back() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let dir = t.back(&t.changes[..1]);
    undo(&lock(&t.data).unwrap(), &t.data, &dir).unwrap();
    assert!(t.holds(0, &t.changes[0].after.sha));
    assert_eq!(t.original(0), t.changes[0].before.sha);
    restore(&t.data, &first).unwrap();
    assert!(t.originals());
}
#[test]
fn journals_of_the_program_folder_count_for_the_game_folder() {
    let mut t = setup();
    let dir = t.interrupt();
    let mut s = t.state(&dir);
    // Written by a version that took "a" for the game.
    s.game = t.game.join("a");
    s.rows.truncate(1);
    s.rows[0].relative = library::NAMES[2].into();
    storage::save(&dir.join("journal.json"), &s).unwrap();
    assert!(t.apply(&t.changes[1..]).is_err());
    s.state = APPLIED.into();
    storage::save(&dir.join("journal.json"), &s).unwrap();
    assert_eq!(t.original(0), t.changes[0].before.sha);
    assert_eq!(t.swapped(), [t.changes[0].path.clone()]);
    t.back(&t.changes[..1]);
    assert!(t.originals() && t.swapped().is_empty());
    t.game = t.game.join("b");
    assert!(t.swapped().is_empty());
}
#[test]
fn steam_update_blocks_swaps_and_running_ones_block_restores() {
    let t = setup_in("steamapps/common/Demo");
    let flags = |n: u32| {
        let text =
            format!(r#""AppState" {{ "appid" "42" "installdir" "Demo" "StateFlags" "{n}" }}"#);
        fs::write(t.game.join("../../appmanifest_42.acf"), text).unwrap()
    };
    for (n, word) in [(4 | 2, "vorgemerkt"), (4 | 256, "gerade")] {
        flags(n);
        let e = t.apply(&t.changes).unwrap_err().to_string();
        assert!(e.contains(word), "{e}");
        assert!(t.originals() && snapshots(&t.data).is_empty());
    }
    flags(4);
    let dir = t.apply(&t.changes).unwrap();
    flags(4 | 256);
    let e = restore(&t.data, &dir).unwrap_err().to_string();
    assert!(e.contains("gerade"), "{e}");
    assert!(t.holds(0, &t.changes[0].after.sha));
    assert_eq!(t.state(&dir).state, APPLIED);
    flags(4 | 2);
    restore(&t.data, &dir).unwrap();
    assert!(t.originals());
}
#[test]
fn full_disk_is_noticed_before_anything_is_written() {
    let t = setup();
    hooks::FREE.set(Some(1000));
    let e = t.apply(&t.changes).unwrap_err().to_string();
    reset_hooks();
    assert!(e.contains("Zu wenig freier Speicher"), "{e}");
    assert!(t.originals());
    assert!(!t.data.join("backups").exists());
}
#[test]
fn full_disk_during_backup_or_swap() {
    // Two backups, then two game files. Fail at each of these writes.
    for writes in 0..4 {
        let t = setup();
        hooks::WRITES.set(Some(writes));
        let result = t.apply(&t.changes);
        reset_hooks();
        let e = format!("{:#}", result.unwrap_err());
        let list = snapshots(&t.data);
        if writes < 2 {
            assert!(e.contains("unverändert"), "{e}");
            assert!(list.is_empty());
        } else if writes == 2 {
            // Nothing replaced yet, so there is nothing to write back.
            assert_eq!(list[0].1.state, RESTORED);
        } else {
            // Taking back the first file fails as well. The journal stays open.
            assert!(list[0].1.open(), "{}", list[0].1.state);
            assert!(t.holds(0, &t.changes[0].after.sha));
            restore(&t.data, &list[0].0).unwrap();
        }
        assert!(t.originals());
        t.apply(&t.changes).unwrap();
    }
}
#[test]
fn counts_disk_needs() {
    assert_eq!(replace_need([(10, 30), (50, 20)].into_iter()), 50 + 20);
    assert!(free(Path::new("/proc/self")).is_ok());
}
#[test]
fn leftover_preparation_does_not_block() {
    let t = setup();
    let dir = t.data.join("backups/2026-01-01_00-00-00_0");
    let s = Snapshot {
        game: t.game.clone(),
        state: PREPARING.into(),
        rows: vec![],
        note: String::new(),
        removed: false,
    };
    storage::save(&dir.join("journal.json"), &s).unwrap();
    t.apply(&t.changes).unwrap();
}
#[test]
fn start_and_swap_exclude_each_other() {
    let t = setup();
    let held = lock(&t.data).unwrap();
    assert!(start_lock(&t.data, Duration::ZERO).is_err());
    drop(held);
    let starts = [
        start_lock(&t.data, Duration::ZERO).unwrap(),
        start_lock(&t.data, Duration::ZERO).unwrap(),
    ];
    assert!(lock(&t.data).is_err());
    drop(starts);
    lock(&t.data).unwrap();
}
#[test]
fn open_file_in_the_game_folder_blocks() {
    let t = setup();
    let file = fs::File::open(&t.changes[0].path).unwrap();
    let e = t.apply(&t.changes).unwrap_err().to_string();
    assert!(e.contains("wird verwendet"), "{e}");
    drop(file);
    t.apply(&t.changes).unwrap();
}
/// Runs `check` while other threads start programs. Until its `exec`, such a child holds copies
/// of all files that are open here.
fn while_programs_start(mut check: impl FnMut(usize)) {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let relaxed = std::sync::atomic::Ordering::Relaxed;
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while !stop.load(relaxed) {
                    std::process::Command::new("true").status().unwrap();
                }
            });
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let start = Instant::now();
            let mut n = 0;
            while start.elapsed() < Duration::from_secs(1) {
                check(n);
                n += 1
            }
        }));
        stop.store(true, relaxed);
        if let Err(e) = result {
            std::panic::resume_unwind(e)
        }
    })
}
#[test]
fn starting_programs_do_not_keep_locks() {
    let t = setup();
    while_programs_start(|n| {
        let held = lock(&t.data).unwrap_or_else(|e| panic!("Durchlauf {n}: {e:#}"));
        assert!(lock(&t.data).is_err());
        drop(held);
        let shared =
            start_lock(&t.data, Duration::ZERO).unwrap_or_else(|e| panic!("Durchlauf {n}: {e:#}"));
        assert!(lock(&t.data).is_err());
        drop(shared);
    });
}
#[test]
fn starting_programs_do_not_count_as_users_of_the_game() {
    use std::{
        io::Read,
        os::unix::{net::UnixStream, process::CommandExt},
        process::Command,
    };
    let t = setup();
    let file = fs::File::open(&t.changes[0].path).unwrap();
    let (mut forked, tell) = UnixStream::pair().unwrap();
    let mut cmd = Command::new("true");
    // SAFETY: only reads its id, writes to a socket and sleeps, all allowed between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            (&tell).write_all(&std::process::id().to_ne_bytes())?;
            std::thread::sleep(Duration::from_millis(400));
            Ok(())
        });
    }
    std::thread::scope(|s| {
        let program = s.spawn(move || cmd.status().unwrap());
        let mut id = [0; 4];
        forked.read_exact(&mut id).unwrap();
        let proc = Path::new("/proc").join(u32::from_ne_bytes(id).to_string());
        // Closed here, but the child still has its copy.
        drop(file);
        assert!(starting(&proc) && uses(&proc, &t.game));
        assert!(!in_use(&proc, &t.game));
        program.join().unwrap();
    });
    // A program that runs in the game folder counts, also when this process started it.
    let mut program = Command::new("sleep")
        .arg("20")
        .current_dir(&t.game)
        .spawn()
        .unwrap();
    let result = idle(&t.data, &t.game);
    program.kill().unwrap();
    program.wait().unwrap();
    let e = result.unwrap_err().to_string();
    assert!(e.contains("wird verwendet (sleep)"), "{e}");
}
#[test]
fn reads_alpha1_journals() {
    let s: Snapshot = serde_json::from_str(
        r#"{"game":"/g","state":"Angewendet","rows":[{"relative":"nvngx_dlss.dll","old":"a","new":"b"}]}"#,
    )
    .unwrap();
    let list = vec![("x".into(), s)];
    let path = Path::new("/g/nvngx_dlss.dll");
    assert_eq!(original(&list, path, "b"), "a");
    assert_eq!(original(&list, path, "c"), "c");
}
#[test]
fn rejects_symlink_and_outside() {
    let t = tempfile::tempdir().unwrap();
    let game = t.path().join("game");
    fs::create_dir(&game).unwrap();
    let p = t.path().join("nvngx_dlss.dll");
    fs::write(&p, "x").unwrap();
    let alias = game.join("nvngx_dlss.dll");
    std::os::unix::fs::symlink(&p, &alias).unwrap();
    assert!(validate(&game, &p).is_err());
    assert!(validate(&game, &alias).is_err());
}
fn change(path: &Path, after: &Item) -> Change {
    let before = catalog::read(path).map(|(_, i)| i).unwrap_or(Item {
        kind: after.kind,
        ..Default::default()
    });
    Change {
        path: path.into(),
        before,
        after: after.clone(),
    }
}
#[test]
fn origin_decides_what_is_swapped_in() {
    use crate::signature::testca::{Style, sign};
    let t = setup();
    let file = |tail: &[u8]| dll(library::NAMES[2], [310, 10, 0, 0], tail);
    let path = &t.changes[0].path;
    // A signature that no longer matches is refused at import and at the swap.
    let good = sign(file(b""), &Style::default());
    let mut bad = good.clone();
    bad[0x300] ^= 1;
    let e = catalog::store(&t.data, 2, &bad, "Test").unwrap_err();
    assert!(e.to_string().contains("verändert"), "{e}");
    let unsigned = catalog::store(&t.data, 2, &file(b"mod"), "Test").unwrap();
    assert!(unsigned.waiting());
    let e = t.apply(&[change(path, &unsigned)]).unwrap_err().to_string();
    assert!(e.contains("Trotzdem verwenden"), "{e}");
    catalog::accept(&t.data, &unsigned.sha).unwrap();
    t.apply(&[change(path, &unsigned)]).unwrap();
    // The answer survives another import of the same file.
    assert!(
        catalog::store(&t.data, 2, &file(b"mod"), "Test")
            .unwrap()
            .accepted
    );
    let genuine = catalog::store(&t.data, 2, &good, "Test").unwrap();
    assert!(!genuine.waiting() && !genuine.accepted);
    t.apply(&[change(path, &genuine)]).unwrap();
    assert!(t.holds(0, &genuine.sha));
    // An edited catalog entry does not help a broken file.
    let sha = hash(&bad);
    let dir = t.data.join("catalog").join(&sha);
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(library::NAMES[2]), &bad).unwrap();
    let forged = Item {
        sha,
        accepted: true,
        ..genuine.clone()
    };
    storage::save(&dir.join("item.json"), &forged).unwrap();
    let e = t.apply(&[change(path, &forged)]).unwrap_err().to_string();
    assert!(e.contains("beschädigt"), "{e}");
    assert!(catalog::accept(&t.data, &"0".repeat(64)).is_err());
}
#[test]
fn entries_of_earlier_versions_are_checked_later() {
    let t = setup();
    let item = &t.changes[0].after;
    let file = item.path(&t.data).with_file_name("item.json");
    let old = format!(
        r#"{{"kind":2,"version":"310.9.16.0","sha":"{}","source":"Lokale Datei"}}"#,
        item.sha
    );
    fs::write(&file, old).unwrap();
    let known = || catalog::items(&t.data).remove(0);
    assert!(catalog::outdated(&known()) && known().refusal().is_none());
    // The swap itself does not rely on the entry.
    assert!(t.apply(&t.changes).is_err());
    catalog::refresh(&t.data).unwrap();
    assert!(!catalog::outdated(&known()) && known().waiting());
    catalog::accept(&t.data, &item.sha).unwrap();
    t.apply(&t.changes).unwrap();
}
#[test]
fn broken_original_can_be_replaced_and_returns() {
    use crate::signature::testca::{Style, sign};
    let t = setup();
    let path = &t.changes[0].path;
    let mut bad = sign(fg(b""), &Style::default());
    bad[0x300] ^= 1;
    fs::write(path, &bad).unwrap();
    let there = change(path, &t.changes[0].after);
    t.apply(std::slice::from_ref(&there)).unwrap();
    assert_eq!(catalog::items(&t.data).len(), 1);
    t.back(&[there]);
    assert_eq!(fs::read(path).unwrap(), bad);
}
#[test]
fn streamline_is_swapped_as_a_set() {
    use crate::signature::testca::{Style, sign};
    let t = setup();
    let names = ["sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll"];
    let dir = t.game.join("a");
    let file = |name: &str, minor| sign(dll(name, [2, minor, 0, 0], b""), &Style::default());
    let mut changes = Vec::new();
    for name in names {
        let path = dir.join(name);
        fs::write(&path, file(name, 7)).unwrap();
        let kind = component(&path).unwrap();
        let new = catalog::store(&t.data, kind, &file(name, 10), "Test").unwrap();
        changes.push(change(&path, &new));
    }
    let e = t.apply(&changes[..2]).unwrap_err().to_string();
    assert!(e.contains("verschiedener Versionen"), "{e}");
    let kind = changes[0].after.kind;
    let e = catalog::store(&t.data, kind, &dll(names[0], [2, 10, 0, 0], b""), "Test");
    assert!(e.unwrap_err().to_string().contains("NVIDIA sie signiert"));
    fs::write(dir.join("sl.nrd.dll"), "x").unwrap();
    assert!(t.apply(&changes).is_err());
    fs::remove_file(dir.join("sl.nrd.dll")).unwrap();
    let backup = t.apply(&changes).unwrap();
    assert!(
        changes
            .iter()
            .all(|c| digest(&c.path).unwrap() == c.after.sha)
    );
    // One file alone does not return either.
    let single = change(&changes[0].path, &changes[0].before);
    assert!(t.apply(&[single]).is_err());
    restore(&t.data, &backup).unwrap();
    assert!(
        changes
            .iter()
            .all(|c| digest(&c.path).unwrap() == c.before.sha)
    );
}
struct Native {
    t: Setup,
    own: PathBuf,
    new: [Item; 2],
}
/// A native game with a library, the usual link to it, and two newer versions in the catalog.
fn native_setup() -> Native {
    let t = setup();
    let name = |v: &str| format!("libnvidia-ngx-dlss.so.{v}");
    let file = |v: &str| crate::elf::library(&name(v), true, b"");
    let own = t.game.join("a").join(name("3.7.10"));
    fs::write(&own, file("3.7.10")).unwrap();
    std::os::unix::fs::symlink(name("3.7.10"), t.game.join("a/libnvidia-ngx-dlss.so")).unwrap();
    let new = ["310.1.0", "310.9.16"].map(|v| {
        assert!(
            catalog::store(&t.data, 14, &file(v), "Test")
                .unwrap()
                .waiting()
        );
        catalog::put(&t.data, 14, &file(v), "Test").unwrap()
    });
    Native { t, own, new }
}
impl Native {
    fn path(&self, n: usize) -> PathBuf {
        rules::place(&self.own, &self.new[n]).unwrap()
    }
    fn remove(&self, n: usize) -> Change {
        let mut c = change(&self.path(n), &self.new[n]);
        c.after = Item {
            kind: 14,
            ..Default::default()
        };
        c
    }
    fn original(&self, n: usize) -> String {
        original(&snapshots(&self.t.data), &self.path(n), &self.new[n].sha)
    }
    /// The game's library and the link are as they were.
    fn untouched(&self) -> bool {
        let link = self.own.with_file_name("libnvidia-ngx-dlss.so");
        catalog::read(&self.own).unwrap().1.version == "3.7.10"
            && fs::read_link(link).unwrap() == Path::new(self.own.file_name().unwrap())
    }
}
#[test]
fn native_library_is_added_and_removed() {
    let n = native_setup();
    let (t, path) = (&n.t, n.path(0));
    let dir = t.apply(&[change(&path, &n.new[0])]).unwrap();
    let mode = path.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    assert!(n.untouched() && n.original(0).is_empty());
    assert_eq!(t.swapped(), std::slice::from_ref(&path));
    // Another version replaces the added file, never the one of the game.
    let both = [n.remove(0), change(&n.path(1), &n.new[1])];
    let second = t.apply(&both).unwrap();
    assert!(!path.exists() && n.path(1).exists() && n.untouched());
    // Removing the first version has ended its series, so the way back leads to the original.
    assert!(restore(&t.data, &dir).is_err());
    restore(&t.data, &second).unwrap();
    assert!(!path.exists() && !n.path(1).exists());
    assert!(n.untouched() && t.swapped().is_empty());
    // Removing by profile ends the series like a return to the original.
    let dir = t.apply(&[change(&path, &n.new[0])]).unwrap();
    t.apply(&[n.remove(0)]).unwrap();
    assert!(!path.exists());
    assert!(!snapshots(&t.data).iter().any(|(_, s)| s.live()));
    assert!(restore(&t.data, &dir).is_err());
}
#[test]
fn native_library_that_the_game_now_needs_stays() {
    let n = native_setup();
    let (t, path) = (&n.t, n.path(0));
    let own = change(&n.own, &n.new[0]);
    assert!(t.apply(&[own]).is_err());
    let dir = t.apply(&[change(&path, &n.new[0])]).unwrap();
    // The update brings the same version and removes the old file.
    fs::remove_file(&n.own).unwrap();
    assert!(t.apply(&[n.remove(0)]).is_err());
    let text = restore(&t.data, &dir).unwrap();
    assert!(text.contains("einzige Bibliothek"), "{text}");
    assert!(path.exists());
}
#[test]
fn interrupted_addition_and_foreign_files() {
    let n = native_setup();
    let (t, path) = (&n.t, n.path(1));
    // The place is taken by something the scan does not know as a file.
    std::os::unix::fs::symlink("missing", &path).unwrap();
    assert!(t.apply(&[change(&path, &n.new[1])]).is_err());
    assert!(path.is_symlink());
    fs::remove_file(&path).unwrap();
    // The disk fills up while the library is written.
    hooks::WRITES.set(Some(0));
    let e = t.apply(&[change(&path, &n.new[1])]).unwrap_err();
    reset_hooks();
    assert!(e.to_string().contains("zurückgenommen"), "{e}");
    assert!(!path.exists() && n.untouched());
    let dir = t.apply(&[change(&path, &n.new[1])]).unwrap();
    let mut s = t.state(&dir);
    s.state = SWITCHING.into();
    storage::save(&dir.join("journal.json"), &s).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(restore(&t.data, &dir).unwrap().contains("Keine Datei"));
    // Removal and its way back.
    t.apply(&[change(&path, &n.new[1])]).unwrap();
    let dir = t.apply(&[n.remove(1)]).unwrap();
    undo(&lock(&t.data).unwrap(), &t.data, &dir).unwrap();
    assert!(path.exists() && n.original(1).is_empty());
}
#[test]
fn unreadable_journals_are_shown_and_stop_only_their_game() {
    let t = setup();
    let dir = t.apply(&t.changes[..1]).unwrap();
    assert!(damaged(&t.data).is_empty());
    let journal = dir.join("journal.json");
    let whole = fs::read(&journal).unwrap();
    fs::write(&journal, &whole[..whole.len() / 2]).unwrap();
    let list = damaged(&t.data);
    assert_eq!(
        (list.len(), list[0].game.as_deref()),
        (1, Some(t.game.as_path()))
    );
    assert!(damaged_for(&t.data, &t.game).is_some());
    assert!(damaged_for(&t.data, &t.game.join("a")).is_some());
    assert!(damaged_for(&t.data, Path::new("/other")).is_none());
    let e = t.apply(&t.changes[1..]).unwrap_err().to_string();
    assert!(e.contains(dir.to_str().unwrap()), "{e}");
    release(&t.data, &dir).unwrap();
    assert_eq!(fs::read(&journal).unwrap(), whole[..whole.len() / 2]);
    assert!(dir.join("0.bak").exists());
    assert!(damaged_for(&t.data, &t.game).is_none() && damaged(&t.data)[0].released);
    t.apply(&t.changes[1..]).unwrap();
    // Another damage has to be seen again.
    fs::write(&journal, &whole[..whole.len() / 3]).unwrap();
    assert!(!damaged(&t.data).iter().any(|d| d.dir == dir && d.released));
    for content in [&b""[..], &[0; 99], b"{\"game\":5}", b"{\"game\":\"rel\"}"] {
        fs::write(&journal, content).unwrap();
        let all = damaged(&t.data);
        assert!(all.len() == 1 && all[0].game.is_none());
    }
    fs::remove_file(&journal).unwrap();
    assert_eq!(damaged(&t.data).len(), 1);
    // Nothing was backed up yet, so nothing was changed.
    fs::remove_file(dir.join("0.bak")).unwrap();
    fs::remove_file(dir.join("journal.gesehen")).unwrap();
    assert!(damaged(&t.data).is_empty());
}
#[test]
#[ignore = "Needs a directory with genuine NVIDIA SR, RR and FG DLLs. Never executes them."]
fn real_dll_transaction() {
    let source = PathBuf::from(std::env::var_os("DLSS_TEST_DLLS").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let game = tmp.path().join("game");
    fs::create_dir(&game).unwrap();
    fs::create_dir(&data).unwrap();
    let mut changes = Vec::new();
    for (kind, name) in library::NAMES.iter().take(3).enumerate() {
        let path = game.join(name);
        let (bytes, before) = catalog::read(&source.join(name)).unwrap();
        println!("{name} {}", before.version);
        assert!(catalog::inspect((kind + 1) % 3, &bytes).is_err());
        fs::write(&path, &bytes).unwrap();
        let longer = [bytes.as_slice(), b"changed"].concat();
        let e = catalog::store(&data, kind, &longer, "Test").unwrap_err();
        assert!(e.to_string().contains("Signatur beschädigt"), "{e}");
        // Test files without code, so the way back restores the genuine ones.
        let after = catalog::put(&data, kind, &dll(name, [999, 0, 0, 0], b""), "Test").unwrap();
        changes.push(Change {
            path,
            before,
            after,
        })
    }
    let swap = |changes: &[Change]| apply(&lock(&data).unwrap(), &data, &game, changes);
    fs::create_dir(game.join("BattlEye")).unwrap();
    assert!(swap(&changes).is_err());
    fs::remove_dir(game.join("BattlEye")).unwrap();
    let mut wrong = changes[2].clone();
    wrong.after = changes[0].after.clone();
    assert!(swap(&[wrong]).is_err());
    let dir = swap(&changes).unwrap();
    let genuine = catalog::items(&data)
        .into_iter()
        .filter(|i| i.refusal().is_none());
    assert_eq!(genuine.filter(|i| !i.accepted).count(), 3);
    fs::write(&changes[1].path, b"update").unwrap();
    let mut snapshot = load(&data, &dir).unwrap();
    snapshot.state = SWITCHING.into();
    storage::save(&dir.join("journal.json"), &snapshot).unwrap();
    assert!(restore(&data, &dir).unwrap().contains("Spielupdate"));
    assert_eq!(fs::read(&changes[1].path).unwrap(), b"update");
    fs::copy(dir.join("1.bak"), &changes[1].path).unwrap();
    for c in changes {
        check(&game, &c.path, &c.before.sha).unwrap()
    }
}
/// Reason for keeping the newest-first backup with this number, `None` if it may go.
fn kept(t: &Setup, dir: &Path) -> Option<String> {
    let all = backups(&t.data);
    all.into_iter().find(|b| b.dir == dir).unwrap().keep
}
#[track_caller]
fn stays(t: &Setup, dir: &Path, part: &str) {
    let why = kept(t, dir).expect("kept");
    assert!(why.contains(part), "{why}");
    // A request does not help either, for example from a page that is out of date.
    let text = remove(&t.data, &[dir.into()]).unwrap();
    assert!(text.contains(part), "{text}");
    assert!(dir.join("0.bak").exists() && !t.state(dir).removed);
}
#[track_caller]
fn goes(t: &Setup, dirs: &[&Path]) {
    let dirs: Vec<_> = dirs.iter().map(|d| d.to_path_buf()).collect();
    for dir in &dirs {
        assert_eq!(kept(t, dir), None);
    }
    let game: Vec<_> = t.changes.iter().map(|c| fs::read(&c.path).ok()).collect();
    remove(&t.data, &dirs).unwrap();
    for dir in &dirs {
        assert!(cleanup_copies(dir) == 0 && t.state(dir).removed);
        assert!(!backups(&t.data).iter().any(|b| b.dir == *dir));
    }
    let after: Vec<_> = t.changes.iter().map(|c| fs::read(&c.path).ok()).collect();
    assert_eq!(game, after);
}
fn cleanup_copies(dir: &Path) -> usize {
    entries(dir)
        .filter(|p| p.extension() == Some("bak".as_ref()))
        .count()
}
/// A swap of the first file to a new version with this content.
fn next(t: &Setup, tail: &[u8]) -> PathBuf {
    let new = catalog::put(&t.data, 2, &fg(tail), "Test").unwrap();
    t.apply(&[change(&t.changes[0].path, &new)]).unwrap()
}
#[test]
fn there_and_back_leaves_removable_backups_and_the_right_original() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    stays(&t, &first, "gilt noch");
    let second = t.back(&t.changes[..1]);
    // One after the other, in the order that would mislead without the journals.
    goes(&t, &[&second]);
    assert!(snapshots(&t.data).iter().all(|(_, s)| !s.live()));
    goes(&t, &[&first]);
    assert_eq!(t.original(0), t.changes[0].before.sha);
    // The game now ships the version that was swapped in before.
    fs::write(&t.changes[0].path, fg(b"new")).unwrap();
    assert_eq!(t.original(0), t.changes[0].after.sha);
    assert!(t.swapped().is_empty() && damaged(&t.data).is_empty());
    let third = next(&t, b"third");
    assert_eq!(t.original(0), t.changes[0].after.sha);
    stays(&t, &third, "gilt noch");
    restore(&t.data, &third).unwrap();
    assert!(t.holds(0, &t.changes[0].after.sha));
}
#[test]
fn a_series_keeps_all_steps_until_it_ends() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let second = next(&t, b"third");
    stays(&t, &first, "gilt noch");
    stays(&t, &second, "gilt noch");
    // The catalog no longer has the original, so the way back needs the first backup.
    fs::remove_file(t.changes[0].before.path(&t.data)).unwrap();
    restore(&t.data, &second).unwrap();
    goes(&t, &[&second]);
    stays(&t, &first, "gilt noch");
    restore(&t.data, &first).unwrap();
    assert!(t.holds(0, &t.changes[0].before.sha));
    goes(&t, &[&first]);
    assert_eq!(t.original(0), t.changes[0].before.sha);
}
#[test]
fn a_game_update_ends_the_need() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    fs::write(&t.changes[0].path, fg(b"update")).unwrap();
    // Until the user has closed it, the swap still counts.
    stays(&t, &first, "gilt noch");
    let second = next(&t, b"third");
    goes(&t, &[&first]);
    stays(&t, &second, "gilt noch");
    // Going back does not revive the removed one.
    restore(&t.data, &second).unwrap();
    assert!(t.holds(0, &hash(&fg(b"update"))));
    assert!(snapshots(&t.data).iter().all(|(_, s)| !s.live()));
    goes(&t, &[&second]);
    // Without a later swap the way leads over the restore.
    let third = next(&t, b"new");
    fs::write(&t.changes[0].path, fg(b"again")).unwrap();
    restore(&t.data, &third).unwrap();
    goes(&t, &[&third]);
    assert_eq!(t.original(0), hash(&fg(b"again")));
}
#[test]
fn the_same_original_in_two_games() {
    let t = setup();
    let done = t.apply(&t.changes[..1]).unwrap();
    t.back(&t.changes[..1]);
    // Another game with the same file, still swapped.
    let game = t.game.with_file_name("other");
    let path = game.join(library::NAMES[2]);
    fs::create_dir(&game).unwrap();
    fs::write(&path, fg(b"")).unwrap();
    let there = change(&path, &t.changes[0].after);
    let live = apply(&lock(&t.data).unwrap(), &t.data, &game, &[there]).unwrap();
    stays(&t, &live, "gilt noch");
    // Its own copy is damaged, so the finished backup of the first game may be the last one.
    let own = fs::read(live.join("0.bak")).unwrap();
    fs::write(live.join("0.bak"), b"damaged").unwrap();
    fs::remove_file(t.changes[0].before.path(&t.data)).unwrap();
    stays(&t, &done, "beschädigt");
    restore(&t.data, &live).unwrap();
    assert_eq!(fs::read(&path).unwrap(), fg(b""));
    // With an intact copy each game stands for itself.
    let there = change(&path, &t.changes[0].after);
    let live = apply(&lock(&t.data).unwrap(), &t.data, &game, &[there]).unwrap();
    assert_eq!(fs::read(live.join("0.bak")).unwrap(), own);
    goes(&t, &[&done]);
    restore(&t.data, &live).unwrap();
    assert_eq!(fs::read(&path).unwrap(), fg(b""));
}
#[test]
fn backups_of_native_libraries() {
    let n = native_setup();
    let (t, path) = (&n.t, n.path(0));
    let first = t.apply(&[change(&path, &n.new[0])]).unwrap();
    // Nothing was replaced, so there is no copy, but the journal still tells who added the file.
    assert_eq!(cleanup_copies(&first), 0);
    assert!(kept(t, &first).unwrap().contains("gilt noch"));
    let both = [n.remove(0), change(&n.path(1), &n.new[1])];
    let second = t.apply(&both).unwrap();
    assert!(kept(t, &second).unwrap().contains("gilt noch"));
    goes(t, &[&first]);
    assert!(n.original(1).is_empty());
    restore(&t.data, &second).unwrap();
    assert!(!path.exists() && !n.path(1).exists() && n.untouched());
    goes(t, &[&second]);
    assert!(n.untouched());
}
#[test]
fn a_streamline_set_goes_or_stays_as_a_whole() {
    use crate::signature::testca::{Style, sign};
    let t = setup();
    let file = |name: &str, minor| sign(dll(name, [2, minor, 0, 0], b""), &Style::default());
    let mut changes = Vec::new();
    for name in ["sl.interposer.dll", "sl.common.dll"] {
        let path = t.game.join("a").join(name);
        fs::write(&path, file(name, 7)).unwrap();
        let kind = component(&path).unwrap();
        let new = catalog::store(&t.data, kind, &file(name, 10), "Test").unwrap();
        changes.push(change(&path, &new));
    }
    let first = t.apply(&changes).unwrap();
    // An update has replaced one file only.
    fs::write(&changes[0].path, file("sl.interposer.dll", 9)).unwrap();
    stays(&t, &first, "gilt noch");
    assert_eq!(cleanup_copies(&first), 2);
    restore(&t.data, &first).unwrap();
    assert_eq!(digest(&changes[1].path).unwrap(), changes[1].before.sha);
    goes(&t, &[&first]);
}
#[test]
fn unreadable_journals_keep_everything_they_might_concern() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let second = t.back(&t.changes[..1]);
    let journal = second.join("journal.json");
    let whole = fs::read(&journal).unwrap();
    let broken = t.data.join("backups/2026-01-01_00-00-00_1");
    fs::create_dir_all(&broken).unwrap();
    let write = |content: &[u8]| fs::write(broken.join("journal.json"), content).unwrap();
    write(b"{\"game\":\"/anderes/Spiel\",");
    assert_eq!(kept(&t, &first), None);
    for content in [&b""[..], &whole[..whole.len() / 2]] {
        write(content);
        stays(&t, &first, "nicht lesbar");
    }
    // It is no backup of the list itself and is never removed.
    let text = remove(&t.data, std::slice::from_ref(&broken)).unwrap();
    assert!(text.starts_with("Keine") && broken.join("journal.json").exists());
    release(&t.data, &broken).unwrap();
    goes(&t, &[&first, &second]);
    // The journal of a needed backup breaks: its copies stay.
    let live = t.apply(&t.changes[..1]).unwrap();
    fs::write(live.join("journal.json"), b"{").unwrap();
    remove(&t.data, std::slice::from_ref(&live)).unwrap();
    assert!(live.join("0.bak").exists());
}
#[test]
fn a_missing_drive_is_no_deleted_game() {
    let t = setup_in("drive/game");
    let drive = t.game.parent().unwrap();
    let away = drive.with_file_name("away");
    let first = t.apply(&t.changes).unwrap();
    fs::rename(drive, &away).unwrap();
    for empty in [false, true] {
        if empty {
            fs::create_dir(drive).unwrap()
        }
        stays(&t, &first, "gilt noch");
    }
    // The user closes it by mistake, although the game still holds the other version.
    accept(&t.data, &first).unwrap();
    stays(&t, &first, "Laufwerk");
    fs::remove_dir(drive).unwrap();
    stays(&t, &first, "Laufwerk");
    fs::rename(&away, drive).unwrap();
    stays(&t, &first, "Im Spiel liegt noch");
    let second = next(&t, b"third");
    fs::write(&t.changes[1].path, fg(b"update")).unwrap();
    stays(&t, &first, "späterer Wechsel");
    restore(&t.data, &second).unwrap();
    stays(&t, &first, "Im Spiel liegt noch");
    // The drive is there and holds other games, but this one was deleted.
    fs::create_dir(drive.join("other")).unwrap();
    fs::remove_dir_all(&t.game).unwrap();
    goes(&t, &[&first]);
}
#[test]
fn interrupted_removal_can_be_repeated() {
    for full in [false, true] {
        let t = setup();
        let first = t.apply(&t.changes).unwrap();
        restore(&t.data, &first).unwrap();
        hooks::WRITES.set(Some(1));
        let result = remove(&t.data, std::slice::from_ref(&first));
        reset_hooks();
        assert!(result.is_err() && t.state(&first).removed);
        assert_eq!(cleanup_copies(&first), 1);
        if full {
            // Stopped before the journal was marked.
            let mut s = t.state(&first);
            s.removed = false;
            storage::save(&first.join("journal.json"), &s).unwrap();
        }
        // Nothing else suffers from it.
        assert!(damaged(&t.data).is_empty() && t.originals());
        let live = t.apply(&t.changes).unwrap();
        restore(&t.data, &live).unwrap();
        assert_eq!(kept(&t, &first), None);
        goes(&t, &[&first]);
    }
}
#[test]
fn removal_respects_swaps_starts_and_open_operations() {
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    let second = t.back(&t.changes[..1]);
    let all = [first.clone(), second];
    let held = lock(&t.data).unwrap();
    assert!(remove(&t.data, &all).is_err());
    drop(held);
    let start = start_lock(&t.data, Duration::ZERO).unwrap();
    assert!(remove(&t.data, &all).is_err());
    drop(start);
    assert_eq!(cleanup_copies(&first), 1);
    let open = t.interrupt();
    stays(&t, &open, "unterbrochen");
    assert_eq!(remove(&t.data, &all).unwrap().lines().count(), 1);
    restore(&t.data, &open).unwrap();
    assert!(t.originals());
}
#[test]
fn a_pinned_version_without_a_catalog_copy_stays() {
    use crate::{book::Book, profile::Profile};
    let t = setup();
    let first = t.apply(&t.changes[..1]).unwrap();
    restore(&t.data, &first).unwrap();
    let before = &t.changes[0].before;
    let mut p = Profile::default();
    p.dlls.insert(t.changes[0].path.clone(), before.sha.clone());
    Book::save(&t.data, &t.game, "Alt", &p, None).unwrap();
    assert_eq!(kept(&t, &first), None);
    // Without the profiles nobody knows whether one asks for it. The catalog has it, though.
    let file = crate::book::file(&t.data, &t.game);
    let whole = fs::read(&file).unwrap();
    fs::write(&file, b"{").unwrap();
    assert_eq!(kept(&t, &first), None);
    fs::remove_file(before.path(&t.data)).unwrap();
    stays(&t, &first, "Profildatei");
    fs::write(&file, whole).unwrap();
    stays(&t, &first, "Profil „Alt“");
    fs::remove_file(&file).unwrap();
    goes(&t, &[&first]);
}
#[test]
fn backups_are_named_by_local_time() {
    let dir = |name: &str| Path::new("/b").join(name);
    let local = |f: &str| {
        let utc = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let utc = utc.and_hms_nano_opt(18, 30, 2, 100_000_000).unwrap();
        let local: chrono::DateTime<chrono::Local> = utc.and_utc().into();
        local.format(f).to_string()
    };
    let own = dir("2026-12-28_18-30-02_100000000");
    let mut all = vec![
        own.clone(),
        dir("2026-12-28_18-31-02_100000000"),
        dir("alt"),
    ];
    assert_eq!(title(&own, &all), local("%d.%m.%Y %H:%M"));
    for (other, format) in [
        ("2026-12-28_18-30-40_000000000", "%d.%m.%Y %H:%M:%S"),
        ("2026-12-28_18-30-02_200000000", "%d.%m.%Y %H:%M:%S%.9f"),
    ] {
        all.push(dir(other));
        assert_eq!(title(&own, &all), local(format));
        let mut names: Vec<_> = all.iter().map(|d| title(d, &all)).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len());
    }
    for other in ["alt", "1", "2026-13-01_00-00-00_1", "2026-12-28"] {
        assert_eq!(title(&dir(other), &all), other);
    }
}
