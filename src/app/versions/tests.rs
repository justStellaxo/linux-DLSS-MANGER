//! The pages as a user sees them, operated by mouse.
use super::*;
use crate::{
    book::Book,
    library::{NAMES, component},
    profile::Profile,
    testpe::dll,
};
use std::fs;

fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
    match shape {
        egui::Shape::Vec(list) => list.iter().for_each(|s| texts(s, out)),
        egui::Shape::Text(t) => out.push((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.)),
        _ => {}
    }
}
fn frame(app: &mut Manager, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
    let size = egui::vec2(1200., 3000.);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let ctx = CTX.with(Clone::clone);
    let mut out = ctx.run_ui(input, |ui| app.draw(ui));
    out.textures_delta.clear();
    let mut list = Vec::new();
    out.shapes.iter().for_each(|s| texts(&s.shape, &mut list));
    list
}
thread_local!(static CTX: egui::Context = egui::Context::default());
/// Waits for running tasks and returns what is on screen.
fn settle(app: &mut Manager) -> Vec<(String, egui::Pos2)> {
    for _ in 0..500 {
        let shown = frame(app, vec![]);
        if !app.versions.occupied() && app.inventory.is_some() {
            frame(app, vec![]);
            // Opened parts of the page unfold with an animation.
            std::thread::sleep(std::time::Duration::from_millis(150));
            frame(app, vec![]);
            return frame(app, vec![]);
        }
        drop(shown);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("task does not end")
}
#[track_caller]
fn sees(shown: &[(String, egui::Pos2)], part: &str) -> egui::Pos2 {
    let found = shown.iter().rev().find(|(t, _)| t.contains(part));
    found
        .unwrap_or_else(|| panic!("„{part}“ fehlt in {shown:?}"))
        .1
}
#[track_caller]
fn click(app: &mut Manager, part: &str) -> Vec<(String, egui::Pos2)> {
    let pos = sees(&settle(app), part);
    for pressed in [true, false] {
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(app, vec![egui::Event::PointerMoved(pos), button]);
    }
    settle(app)
}
#[test]
fn origin_sets_and_unreadable_journals_are_shown() {
    use crate::signature::testca::{Style, sign};
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let (data, root) = (base.join("data"), base.join("game"));
    fs::create_dir_all(&root).unwrap();
    let file = |name: &str, minor| sign(dll(name, [2, minor, 0, 0], b""), &Style::default());
    for name in ["sl.interposer.dll", "sl.common.dll"] {
        fs::write(root.join(name), file(name, 7)).unwrap();
        let kind = component(Path::new(name)).unwrap();
        catalog::store(&data, kind, &file(name, 10), "Test").unwrap();
    }
    fs::write(root.join(NAMES[0]), dll(NAMES[0], [3, 7, 0, 0], b"")).unwrap();
    fs::write(root.join("nvngx_dlssnr.dll"), file("nvngx_dlssnr.dll", 9)).unwrap();
    let mod_file = dll(NAMES[0], [310, 0, 0, 0], b"mod");
    let own = catalog::store(&data, 0, &mod_file, "Mod").unwrap();
    // An entry from an earlier version is checked when the page opens.
    let entry = own.path(&data).with_file_name("item.json");
    let old = format!(
        r#"{{"kind":0,"version":"310.0.0.0","sha":"{}","source":"Mod"}}"#,
        own.sha
    );
    fs::write(entry, old).unwrap();
    let backup = data.join("backups/2026-01-01_00-00-00_1");
    fs::create_dir_all(&backup).unwrap();
    let journal = format!(r#"{{"game":{root:?},"state":"Wech"#);
    fs::write(backup.join("journal.json"), &journal).unwrap();

    let mut app = Manager::new(data.clone());
    app.page = 2;
    CTX.with(Clone::clone)
        .run_ui(Default::default(), |ui| {
            app.select(ui, Game::folder(root.clone()))
        })
        .textures_delta
        .clear();
    let shown = settle(&mut app);
    for part in [
        "Nicht bestätigte Herkunft: 1.",
        "Nicht signiert",
        "Streamline · Spielordner",
        "Installiert 2.7.0.0 (Original)",
        "nvngx_dlssnr.dll · 2.9.0.0 · Von NVIDIA signiert",
    ] {
        sees(&shown, part);
    }
    click(&mut app, "Alle Versionen");
    click(&mut app, "Trotzdem verwenden");
    let shown = click(&mut app, "Ich vertraue");
    sees(&shown, "Von dir freigegeben");
    assert!(catalog::stored(&data, &own.sha).unwrap().accepted);

    app.page = 6;
    let shown = settle(&mut app);
    sees(&shown, backup.to_str().unwrap());
    sees(&shown, "hält dieses Spiel an");
    let shown = click(&mut app, "Spiel freigeben");
    sees(&shown, "Von dir freigegeben");
    assert_eq!(
        fs::read_to_string(backup.join("journal.json")).unwrap(),
        journal
    );
}
#[test]
fn backups_and_catalog_are_cleaned_by_mouse() {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let (data, root) = (base.join("data"), base.join("game"));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    let path = root.join(NAMES[0]);
    let file = |v| dll(NAMES[0], [v, 0, 0, 0], b"");
    fs::write(&path, file(3)).unwrap();
    let [new, pinned] = [310, 311].map(|v| catalog::put(&data, 0, &file(v), "Test").unwrap());
    let mut p = Profile::default();
    p.dlls.insert(path.clone(), pinned.sha.clone());
    Book::save(&data, &root, "Abends", &p, None).unwrap();
    let swap_in = |after: &Item| {
        let change = swap::Change {
            path: path.clone(),
            before: catalog::read(&path).unwrap().1,
            after: after.clone(),
        };
        let guard = swap::lock(&data).unwrap();
        swap::apply(&guard, &data, &root, &[change]).unwrap()
    };
    let mut app = Manager::new(data.clone());
    CTX.with(Clone::clone)
        .run_ui(Default::default(), |ui| {
            app.select(ui, Game::folder(root.clone()))
        })
        .textures_delta
        .clear();
    app.page = 6;
    sees(&settle(&mut app), "Beim ersten DLL-Wechsel");
    // The page does not read the folder in every frame ...
    let first = swap_in(&new);
    sees(&settle(&mut app), "Beim ersten DLL-Wechsel");
    // ... but again when it is opened, for example after a swap on another page.
    app.page = 3;
    settle(&mut app);
    app.page = 6;
    let shown = settle(&mut app);
    sees(&shown, "Dieser Wechsel gilt noch");
    sees(&shown, "keine Sicherung entfernen");
    click(&mut app, "Wiederherstellen …");
    let shown = click(&mut app, "Wiederherstellen");
    sees(&shown, "Nicht mehr benötigt: 1 Sicherung");
    click(&mut app, "Nicht mehr benötigte entfernen …");
    assert!(first.join("0.bak").exists());
    let shown = click(&mut app, "1 Sicherung entfernen");
    assert!(
        app.message.contains("1 Sicherung entfernt"),
        "{}",
        app.message
    );
    sees(&shown, "Beim ersten DLL-Wechsel");
    assert!(!first.join("0.bak").exists() && first.join("journal.json").exists());

    app.page = 2;
    click(&mut app, "Alle Versionen");
    let shown = click(&mut app, "Unbenutzte entfernen …");
    sees(&shown, "game · Profil „Abends“");
    // The version for the profile stays, the other one and the stored original go.
    sees(&shown, "•  Super Resolution 310.0.0.0");
    assert!(
        !shown
            .iter()
            .any(|(t, _)| t.starts_with("•  Super Resolution 311"))
    );
    click(&mut app, "Alle entfernen");
    assert!(app.message.contains("2 Dateien"), "{}", app.message);
    let left = catalog::items(&data);
    assert!(left.len() == 1 && left[0].sha == pinned.sha);
    assert_eq!(fs::read(&path).unwrap(), file(3));
}
#[test]
fn downloads_for_linux_follow_the_libraries_of_the_game() {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let data = base.join("data");
    storage::save(&data.join(TAGS), &["v310.9.16"]).unwrap();
    let mut app = Manager::new(data);
    app.page = 2;
    let buttons = |app: &mut Manager, files: &[usize]| {
        let root = base.join(format!("game{}", files.len()));
        fs::create_dir_all(&root).unwrap();
        for kind in files {
            let name = format!("{}.3.7.10", NAMES[*kind]);
            fs::write(root.join(&name), crate::elf::library(&name, true, b"")).unwrap();
        }
        // A Windows library changes nothing.
        fs::write(root.join(NAMES[1]), dll(NAMES[1], [3, 7, 0, 0], b"")).unwrap();
        CTX.with(Clone::clone)
            .run_ui(Default::default(), |ui| {
                app.select(ui, Game::folder(root.clone()))
            })
            .textures_delta
            .clear();
        let shown = settle(app);
        sees(&shown, "RR laden");
        let native = shown.into_iter().map(|(text, _)| text);
        native
            .filter(|text| text.ends_with("für Linux-Spiel laden"))
            .collect::<Vec<_>>()
    };
    assert!(buttons(&mut app, &[]).is_empty());
    assert_eq!(buttons(&mut app, &[14]), ["SR für Linux-Spiel laden"]);
    assert_eq!(
        buttons(&mut app, &[14, 16]),
        ["SR für Linux-Spiel laden", "FG für Linux-Spiel laden"]
    );
}
#[test]
fn a_damaged_folder_list_is_never_overwritten() {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let (data, root) = (base.join("data"), base.join("game"));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    let file = data.join("folders.json");
    let damaged = b"[\"/spiele/a\", \"/spie";
    fs::write(&file, damaged).unwrap();
    let mut app = Manager::new(data.clone());
    assert!(app.message.contains("unvollständig"), "{}", app.message);
    let e = app.manual.edit(|list| list.push(root.clone())).unwrap_err();
    assert!(e.contains(file.to_str().unwrap()), "{e}");
    assert_eq!(fs::read(&file).unwrap(), damaged);
    CTX.with(Clone::clone)
        .run_ui(Default::default(), |ui| {
            app.select(ui, Game::folder(root.clone()))
        })
        .textures_delta
        .clear();
    app.page = 1;
    sees(&settle(&mut app), file.to_str().unwrap());
    let shown = click(&mut app, "Datei beiseitelegen");
    assert!(!shown.iter().any(|(t, _)| t.contains("beiseitelegen")));
    let kept = crate::library::entries(&data).find(|p| p.extension() == Some("bad".as_ref()));
    assert_eq!(fs::read(kept.unwrap()).unwrap(), damaged);
    app.manual.edit(|list| list.push(root.clone())).unwrap();
    // Another window has added a folder in the meantime.
    let other = PathBuf::from("/spiele/b");
    storage::save(&file, &[&root, &other]).unwrap();
    app.manual.edit(|list| list.retain(|p| *p != root)).unwrap();
    assert_eq!(app.manual.list, std::slice::from_ref(&other));
    // Damaged while the app runs: what it has read before is not lost.
    fs::write(&file, damaged).unwrap();
    app.manual.edit(|list| list.clear()).unwrap_err();
    click(&mut app, "Datei beiseitelegen");
    assert_eq!(storage::load::<Vec<PathBuf>>(&file).unwrap(), [other]);
}
