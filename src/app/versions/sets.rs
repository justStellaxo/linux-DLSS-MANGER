//! Choices for files that only change together: Streamline and libraries of native Linux games.
use super::*;
use crate::{
    library::{Family, Inventory, component, family},
    swap::{Change, rules},
};
use std::collections::{BTreeMap, BTreeSet};

/// What the user can choose for a group of files.
struct Offer {
    label: String,
    picks: Vec<(PathBuf, String)>,
}
impl Versions {
    fn ready(&self) -> impl Iterator<Item = (&PathBuf, &Item)> + Clone {
        self.installed
            .iter()
            .filter_map(|(p, i)| Some((p, i.as_ref().ok()?)))
    }
    /// Why this choice does not work, by the same rules as the swap itself.
    fn problem(&self, inv: &Inventory, picks: &[(PathBuf, String)]) -> Option<String> {
        let known: Vec<_> = self.installed.iter().map(|(p, _)| p.as_path()).collect();
        let changes: Vec<_> = picks
            .iter()
            .filter_map(|(path, sha)| {
                let Some((_, before)) = self.ready().find(|(p, _)| *p == path) else {
                    return rules::addition(path, sha, &known, &self.all);
                };
                let after = self.all.iter().find(|i| i.sha == *sha)?;
                Some(Change {
                    path: path.clone(),
                    before: before.clone(),
                    after: after.clone(),
                })
            })
            .collect();
        let version = |kind: usize, sha: &str| {
            let mut all = self.ready().map(|(_, i)| i).chain(&self.all);
            let found = all.find(|i| i.kind == kind && i.sha == sha)?;
            Some(found.version.clone())
        };
        let files = self.ready().map(|(p, i)| (p.as_path(), i));
        rules::problem(
            &rules::planned(&self.history, files, &changes),
            &inv.extras,
            &version,
        )
    }
    /// Installed files that belong together, by folder and for native libraries also by kind.
    fn groups(&self) -> BTreeMap<(PathBuf, usize), Vec<PathBuf>> {
        let mut all: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (path, _) in &self.installed {
            let Some(kind) = component(path) else {
                continue;
            };
            let group = match family(kind) {
                Family::Dlss => continue,
                Family::Streamline => 0,
                Family::Native => kind,
            };
            let dir = path.parent().unwrap_or(path).to_owned();
            all.entry((dir, group)).or_default().push(path.clone())
        }
        all
    }
    /// A pick for a file that is not there, although an activation could not add it.
    pub(super) fn stray(&self, path: &Path) -> bool {
        let same = |p: &Path| p.parent() == path.parent() && component(p) == component(path);
        let native = component(path).is_some_and(|k| family(k) == Family::Native);
        !self
            .installed
            .iter()
            .any(|(p, _)| p == path || native && same(p))
    }
    pub(super) fn has(&self, wanted: Family) -> bool {
        let mut kinds = self.installed.iter().filter_map(|(p, _)| component(p));
        kinds.any(|k| family(k) == wanted)
    }
    /// Versions that are complete in the catalog for these files, newest first.
    fn offers(&self, kind: usize, paths: &[PathBuf]) -> Vec<Offer> {
        let usable = |k: usize| {
            self.all
                .iter()
                .filter(move |i| i.kind == k && i.refusal().is_none())
        };
        if kind != 0 {
            let offer = |i: &Item| {
                Some(Offer {
                    label: i.version.clone(),
                    picks: vec![(rules::place(paths.first()?, i)?, i.sha.clone())],
                })
            };
            return usable(kind).filter_map(offer).collect();
        }
        let mut seen = BTreeSet::new();
        let versions = usable(3).filter(|i| seen.insert(i.version.clone()));
        let complete = |version: &Item| {
            let pick = |p: &PathBuf| {
                let mut same = usable(component(p)?).filter(|i| i.version == version.version);
                Some((p.clone(), same.next()?.sha.clone()))
            };
            Some(Offer {
                label: version.version.clone(),
                picks: paths.iter().map(pick).collect::<Option<_>>()?,
            })
        };
        versions.filter_map(complete).collect()
    }
    fn members(&self, dir: &Path, kind: usize) -> Vec<PathBuf> {
        let wanted = |k: usize| match kind {
            0 => family(k) == Family::Streamline,
            _ => k == kind,
        };
        self.picks
            .iter()
            .filter(|(p, sha)| {
                !sha.is_empty() && p.parent() == Some(dir) && component(p).is_some_and(wanted)
            })
            .map(|(p, _)| p.clone())
            .collect()
    }
    fn choose(&mut self, dir: &Path, kind: usize, picks: &[(PathBuf, String)]) {
        for p in self.members(dir, kind) {
            self.picks.remove(&p);
        }
        self.picks.extend(picks.iter().cloned())
    }
    /// One card for each group with a single choice for all of its files.
    pub(super) fn groups_ui(&mut self, ui: &mut Ui, root: &Path, inv: &Inventory) {
        for ((dir, kind), paths) in self.groups() {
            ui.push_id((&dir, kind), |ui| {
                card(ui, |ui| self.group(ui, root, inv, &dir, kind, &paths))
            });
        }
    }
    fn group(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        inv: &Inventory,
        dir: &Path,
        kind: usize,
        paths: &[PathBuf],
    ) {
        let place = dir.strip_prefix(root).unwrap_or(dir).display().to_string();
        let place = if place.is_empty() {
            "Spielordner".into()
        } else {
            place
        };
        let what = if kind == 0 {
            "Streamline"
        } else {
            LABELS[kind]
        };
        ui.strong(format!("{what} · {place}"));
        let mut unreadable = false;
        let mut lines: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (path, item) in self.installed.iter().filter(|(p, _)| paths.contains(p)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match item {
                Ok(i) => {
                    let original = swap::original(&self.history, path, &i.sha);
                    let state = match &original {
                        o if *o == i.sha => "Original",
                        o if o.is_empty() => "hinzugefügt",
                        _ => "getauscht",
                    };
                    let line = format!("Installiert {} ({state})", i.version);
                    lines.entry(line).or_default().push(name.into())
                }
                Err(e) => {
                    unreadable = true;
                    ui.colored_label(Color32::LIGHT_RED, format!("{name} · {e}"));
                }
            }
        }
        for (line, names) in lines {
            ui.label(line).on_hover_text(names.join("\n"));
        }
        let picked = self.members(dir, kind);
        let offers = self.offers(kind, paths);
        let current: Vec<_> = picked
            .iter()
            .map(|p| (p.clone(), self.picks[p].clone()))
            .collect();
        let installed = |(p, sha): &(PathBuf, String)| {
            let mut all = self.ready();
            all.any(|(path, i)| path == p && i.sha == *sha)
        };
        let known = offers.iter().find(|o| {
            o.picks.len() == current.len() && o.picks.iter().all(|p| current.contains(p))
        });
        let text = match known {
            Some(o) => o.label.clone(),
            None if current.is_empty() => "Original des Spiels".into(),
            None if current.iter().all(installed) => "Installierte Version fixiert".into(),
            None => "Auswahl unvollständig oder Version fehlt".into(),
        };
        let mut choice = None;
        egui::ComboBox::from_id_salt("set")
            .width(300.)
            .selected_text(text)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_empty(), "Original des Spiels")
                    .clicked()
                {
                    choice = Some(vec![])
                }
                for o in &offers {
                    let why = if unreadable {
                        Some("Nicht alle Dateien sind lesbar.".into())
                    } else {
                        self.problem(inv, &o.picks)
                    };
                    let chosen = known.is_some_and(|k| k.label == o.label);
                    let entry = egui::Button::selectable(chosen, &o.label);
                    let entry = ui.add_enabled(why.is_none(), entry);
                    if entry.clicked() {
                        choice = Some(o.picks.clone())
                    }
                    if let Some(why) = why {
                        entry.on_disabled_hover_text(why);
                    }
                }
            });
        let blocked = offers.iter().find_map(|o| self.problem(inv, &o.picks));
        if !current.is_empty()
            && let Some(why) = self.problem(inv, &current)
        {
            ui.colored_label(Color32::YELLOW, why);
        } else if kind != 0 && self.all.iter().any(|i| i.kind == kind && i.waiting()) {
            ui.weak("Für diese Bibliothek wartet oben im Katalog eine Version auf deine Freigabe.");
        } else if offers.is_empty() {
            ui.weak("Noch keine passende Version im Katalog. Oben laden oder importieren.");
        } else if let Some(why) = blocked {
            ui.weak(format!("Nicht jede Version im Katalog passt. {why}"));
        }
        ui.weak(match kind {
            0 => "Alle Streamline-Dateien dieses Ordners wechseln gemeinsam auf eine Version. Nicht jedes Spiel startet damit. In dem Fall wieder „Original des Spiels“ wählen und das Profil aktivieren.",
            _ => "Die gewählte Version kommt als eigene Datei dazu, die Dateien des Spiels bleiben unverändert. Das Spiel lädt die neueste. „Original des Spiels“ entfernt die hinzugefügte Datei wieder.",
        });
        if let Some(picks) = choice {
            self.choose(dir, kind, &picks)
        }
    }
}
/// Files that are shown but never changed.
pub(super) fn extras(ui: &mut Ui, root: &Path, inv: &Inventory) {
    if inv.extras.is_empty() {
        return;
    }
    card(ui, |ui| {
        ui.strong("Weitere NVIDIA-Dateien, nur zur Ansicht");
        for f in &inv.extras {
            let path = f.path.strip_prefix(root).unwrap_or(&f.path);
            ui.label(format!("{} · {}", path.display(), f.text));
        }
        if inv.mods.iter().any(|m| m == "nvngx_dlssnr.dll") {
            ui.weak("nvngx_dlssnr.dll gehört zu DLSS Neural Rendering. NVIDIA veröffentlicht sie nicht zum Austausch.");
        }
        if inv.mods.iter().any(|m| m.starts_with("sl.")) {
            ui.weak("Streamline-Dateien, die NVIDIA nicht oder nicht mehr veröffentlicht oder die nur Verknüpfungen sind. In diesem Ordner ist kein Streamline-Wechsel möglich.");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::NAMES;
    use crate::signature::Signature;
    fn item(kind: usize, version: &str) -> Item {
        Item {
            kind,
            version: version.into(),
            sha: format!("{kind}-{version}"),
            signature: Some(Signature::Nvidia { time: None }),
            ..Default::default()
        }
    }
    fn versions(files: &[(&str, &str)], all: Vec<Item>) -> Versions {
        let file = |(name, version): &(&str, &str)| {
            let path = Path::new("/g").join(name);
            let kind = component(&path).unwrap();
            (path, Ok(item(kind, version)))
        };
        Versions {
            installed: files.iter().map(file).collect(),
            all,
            ..Default::default()
        }
    }
    #[test]
    fn a_set_is_offered_and_picked_as_a_whole() {
        let mut all: Vec<_> = [3, 4].map(|k| item(k, "2.10.0.0")).into();
        all.push(item(3, "2.11.0.0"));
        let files = [
            ("sl.common.dll", "2.7.0.0"),
            ("sl.interposer.dll", "2.7.0.0"),
        ];
        let mut v = versions(&files, all);
        let inv = Inventory::default();
        let ((dir, kind), paths) = v.groups().pop_first().unwrap();
        // 2.11 lacks a file in the catalog.
        let offers = v.offers(kind, &paths);
        assert_eq!(offers.len(), 1);
        assert!(v.problem(&inv, &offers[0].picks).is_none());
        assert!(v.problem(&inv, &offers[0].picks[..1]).is_some());
        v.choose(&dir, kind, &offers[0].picks);
        assert_eq!(v.pinned().len(), 2);
        v.choose(&dir, kind, &[]);
        assert!(v.pinned().is_empty());
        assert!(v.stray(Path::new("/g/x/sl.common.dll")));
    }
    #[test]
    fn a_newer_native_library_is_offered_next_to_the_old_one() {
        let name = NAMES[14];
        let old = format!("{name}.3.7.10");
        let files = [(old.as_str(), "3.7.10")];
        let mut v = versions(&files, vec![item(14, "310.9.16"), item(14, "3.1.13")]);
        let inv = Inventory::default();
        let ((dir, kind), paths) = v.groups().pop_first().unwrap();
        let offers = v.offers(kind, &paths);
        let new = Path::new("/g").join(format!("{name}.310.9.16"));
        assert_eq!(offers[0].picks[0].0, new);
        assert!(v.problem(&inv, &offers[0].picks).is_none());
        assert!(v.problem(&inv, &offers[1].picks).is_some());
        v.choose(&dir, kind, &offers[0].picks);
        assert!(v.pinned().contains_key(&new) && !v.stray(&new));
        assert!(v.stray(&Path::new("/other").join(name)));
    }
    fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => {
                out.push((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.))
            }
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
            if !app.versions.busy && app.inventory.is_some() {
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
        use crate::{
            signature::testca::{Style, sign},
            testpe::dll,
        };
        use std::fs;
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
        click(&mut app, "Lokaler Katalog");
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
}
