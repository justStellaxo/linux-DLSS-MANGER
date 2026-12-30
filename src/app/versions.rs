use super::*;
use crate::{
    activation::{self, Installed},
    catalog::{self, Item, LABELS},
    library::{Family, family},
    signature::Signature,
    swap::{self, History},
};
use std::{collections::BTreeMap, path::Path};

mod sets;

const TAGS: &str = "releases.json";
const SL_TAGS: &str = "releases-streamline.json";

#[derive(Default)]
pub(super) struct Versions {
    pub all: Vec<Item>,
    tags: Vec<String>,
    tag: String,
    sl_tags: Vec<String>,
    sl_tag: String,
    /// The check of older catalog entries has been started once.
    refreshed: bool,
    /// File in the catalog whose use the user has yet to confirm.
    asked: Option<String>,
    pub installed: Installed,
    /// Backup journals as of the last scan or operation.
    pub history: History,
    pub picks: BTreeMap<PathBuf, String>,
    pub busy: bool,
    /// Set while files change, so the window stays open until that is done.
    pub writing: bool,
    restore: Option<(PathBuf, bool)>,
}
impl Versions {
    pub fn new(root: &Path) -> Self {
        Self {
            all: catalog::items(root),
            tags: storage::load(&root.join(TAGS)).unwrap_or_default(),
            sl_tags: storage::load(&root.join(SL_TAGS)).unwrap_or_default(),
            history: swap::snapshots(root),
            ..Default::default()
        }
    }
    pub fn reset(&mut self) {
        self.installed.clear();
        self.picks.clear();
        self.restore = None
    }
    pub fn inspected(&mut self, root: &Path, data: Installed) {
        self.installed = data;
        self.history = swap::snapshots(root)
    }
    pub fn done(&mut self, root: &Path) {
        self.all = catalog::items(root);
        self.history = swap::snapshots(root);
        self.busy = false;
        self.writing = false;
        self.restore = None;
        self.asked = None;
        self.tags = storage::load(&root.join(TAGS)).unwrap_or_default();
        self.sl_tags = storage::load(&root.join(SL_TAGS)).unwrap_or_default();
    }
}
fn signature_color(s: &Signature) -> Color32 {
    match s {
        Signature::Nvidia { .. } => Color32::LIGHT_GREEN,
        Signature::Broken(_) => Color32::LIGHT_RED,
        _ => Color32::YELLOW,
    }
}
fn tag_box(ui: &mut Ui, id: &str, tags: &[String], tag: &mut String) {
    if let Some(first) = tags.first().filter(|_| tag.is_empty()) {
        *tag = first.clone()
    }
    egui::ComboBox::from_id_salt(id)
        .selected_text(&*tag)
        .show_ui(ui, |ui| {
            for t in tags {
                ui.selectable_value(tag, t.clone(), t);
            }
        });
}
/// Returns whether the user wants to stop.
fn download_row(ui: &mut Ui, (done, total): (u64, Option<u64>)) -> bool {
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(200));
    let mib = |n: u64| format!("{:.1} MiB", n as f64 / f64::from(1 << 20));
    ui.horizontal_wrapped(|ui| {
        if let Some(total) = total {
            ui.add(
                egui::ProgressBar::new(done as f32 / total as f32)
                    .desired_width(300.)
                    .text(format!("{} von {}", mib(done), mib(total))),
            );
        } else {
            ui.label(format!("{} geladen", mib(done)));
        }
        ui.button("Download abbrechen").clicked()
    })
    .inner
}
impl Manager {
    fn task(
        &mut self,
        ui: &Ui,
        job: impl FnOnce(&Path) -> anyhow::Result<String> + Send + 'static,
    ) {
        self.versions.busy = true;
        self.message.clear();
        let data = self.root.clone();
        self.work(ui, move || {
            // A panic must not leave the window waiting for this task forever.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&data)));
            Event::Operation(match result {
                Ok(r) => r.map_err(|e| format!("Fehler · {e:#}")),
                Err(_) => Err("Unerwarteter Programmfehler. Unter „Sicherungen“ prüfen, ob ein Vorgang offen ist.".into()),
            })
        });
    }
    /// For tasks that change game files or journals.
    pub(super) fn write_task(
        &mut self,
        ui: &Ui,
        job: impl FnOnce(&Path) -> anyhow::Result<String> + Send + 'static,
    ) {
        self.task(ui, job);
        self.versions.writing = true;
    }
    pub(super) fn catalog_page(&mut self, ui: &mut Ui) {
        if self.versions.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Dateivorgang läuft …");
            });
            if let Some(state) = catalog::DOWNLOAD.get()
                && download_row(ui, state)
            {
                catalog::DOWNLOAD.cancel()
            }
        }
        let v = &mut self.versions;
        if !v.busy && !v.refreshed && v.all.iter().any(catalog::outdated) {
            v.refreshed = true;
            self.task(ui, catalog::refresh)
        }
        ui.add_enabled_ui(!self.versions.busy, |ui| self.version_selection(ui));
    }
    fn catalog_list(&mut self, ui: &mut Ui) {
        let v = &mut self.versions;
        let waiting = v.all.iter().filter(|i| i.waiting()).count();
        if waiting > 0 {
            ui.colored_label(
                Color32::YELLOW,
                format!("Nicht bestätigte Herkunft bei {waiting} Dateien. Sie werden erst eingesetzt, wenn du sie unten im Katalog freigibst."),
            );
        }
        let mut accepted = None;
        ui.collapsing(format!("Lokaler Katalog · {} Dateien", v.all.len()), |ui| {
            for item in &v.all {
                ui.label(format!(
                    "{}   {}    ·    {}",
                    LABELS[item.kind], item.version, item.source
                ));
                ui.monospace(&item.sha);
                let Some(signature) = &item.signature else {
                    ui.weak("Signatur noch nicht geprüft");
                    continue;
                };
                ui.colored_label(signature_color(signature), signature.label());
                if let Some(why) = item.unusable() {
                    ui.weak(why);
                } else if !item.waiting() {
                    if item.accepted && !signature.nvidia() {
                        ui.weak("Von dir freigegeben");
                    }
                } else if v.asked.as_ref() != Some(&item.sha) {
                    if ui.button("Trotzdem verwenden …").clicked() {
                        v.asked = Some(item.sha.clone())
                    }
                } else {
                    ui.label("Bei Mods ist eine fehlende oder fremde Signatur normal. Die App kann dann aber nicht erkennen, wer die Datei erstellt hat und ob sie Schadcode enthält. Nur freigeben, wenn du der Quelle vertraust.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Ich vertraue der Quelle").clicked() {
                            accepted = Some(item.sha.clone())
                        }
                        if ui.button("Abbrechen").clicked() {
                            v.asked = None
                        }
                    });
                }
            }
        });
        if let Some(sha) = accepted {
            self.task(ui, move |data| catalog::accept(data, &sha))
        }
    }
    fn version_selection(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.heading("Quelle");
            ui.horizontal_wrapped(|ui| {
                if ui.button("NVIDIA-Versionen abrufen").clicked() {
                    self.task(ui, |root| {
                        let tags = catalog::releases(catalog::DLSS)?;
                        storage::save(&root.join(TAGS), &tags)?;
                        let streamline = catalog::releases(catalog::STREAMLINE)?;
                        storage::save(&root.join(SL_TAGS), &streamline)?;
                        Ok(format!(
                            "{} Versionen von DLSS und {} von Streamline gefunden",
                            tags.len(),
                            streamline.len()
                        ))
                    })
                }
                if ui.button("Lokale Datei oder ZIP importieren").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("DLSS", &["dll", "zip"])
                        .add_filter("Alle Dateien, auch .so.310.x", &["*"])
                        .pick_file()
                {
                    self.task(ui, move |root| catalog::import(root, &path))
                }
            });
            ui.weak("Die App prüft bei Windows-DLLs, ob NVIDIA sie signiert hat und ob sie seitdem unverändert sind. Ob ein Zertifikat später widerrufen wurde, prüft sie nicht. Dateien mit beschädigter Signatur nimmt sie nicht an.");
            let v = &mut self.versions;
            let native = v.has(Family::Native);
            let mut request = None;
            if !v.tags.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    tag_box(ui, "release", &v.tags, &mut v.tag);
                    let mut buttons = vec![(0, "SR laden"), (1, "RR laden"), (2, "FG laden")];
                    if native {
                        buttons.extend([
                            (14, "SR für Linux-Spiel laden"),
                            (15, "RR für Linux-Spiel laden"),
                            (16, "FG für Linux-Spiel laden"),
                        ])
                    }
                    for (kind, name) in buttons {
                        if ui.button(name).clicked() {
                            request = Some((kind, v.tag.clone()))
                        }
                    }
                });
            }
            if let Some((k, tag)) = request {
                self.task(ui, move |data| catalog::download(data, &tag, k))
            }
            let v = &mut self.versions;
            if !v.sl_tags.is_empty() && v.has(Family::Streamline) {
                let mut load = false;
                ui.horizontal_wrapped(|ui| {
                    tag_box(ui, "streamline", &v.sl_tags, &mut v.sl_tag);
                    load = ui.button("Streamline laden").clicked();
                });
                if load {
                    let tag = v.sl_tag.clone();
                    self.task(ui, move |data| catalog::download_streamline(data, &tag))
                }
            }
            self.catalog_list(ui);
        });
        let Some(game) = self.game.clone() else {
            if ui.link("Zuerst ein Spiel auswählen").clicked() {
                self.page = 1
            }
            return;
        };
        let Some(inv) = &self.inventory else {
            ui.spinner();
            return;
        };
        let v = &mut self.versions;
        if v.installed.is_empty() {
            ui.label("Keine austauschbaren Dateien im Spiel gefunden.");
            sets::extras(ui, &game.root, inv);
            return;
        }
        if v.picks
            .iter()
            .any(|(path, sha)| !sha.is_empty() && v.stray(path))
        {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Das gespeicherte Profil verweist auf fehlende Dateien.",
            );
            if ui.button("Verwaiste Auswahl entfernen").clicked() {
                let mut picks = std::mem::take(&mut v.picks);
                picks.retain(|p, _| !v.stray(p));
                v.picks = picks
            }
            return;
        }
        ui.label("Für jede Datei festlegen, welche Version das Profil verwendet. Getauscht wird erst beim Aktivieren des Profils.");
        let single =
            |p: &Path| crate::library::component(p).is_none_or(|k| family(k) == Family::Dlss);
        for (p, item) in v.installed.iter().filter(|(p, _)| single(p)) {
            ui.push_id(p, |ui| {
                card(ui, |ui| {
                    ui.strong(
                        p.strip_prefix(&game.root)
                            .unwrap_or(p)
                            .display()
                            .to_string(),
                    );
                    let before = match item {
                        Ok(i) => i,
                        Err(e) => {
                            if v.picks.get(p).is_some_and(|s| !s.is_empty())
                                && ui.button("Auswahl entfernen").clicked()
                            {
                                v.picks.remove(p);
                            }
                            ui.colored_label(Color32::LIGHT_RED, e);
                            return;
                        }
                    };
                    let pick = v.picks.entry(p.clone()).or_default();
                    let original = swap::original(&v.history, p, &before.sha);
                    ui.label(format!(
                        "{}    ·    installiert {}",
                        LABELS[before.kind],
                        if original == before.sha {
                            format!("{} (Original)", before.version)
                        } else {
                            format!("{} (getauscht)", before.version)
                        }
                    ))
                    .on_hover_text(&before.sha);
                    if let Some(s) = &before.signature {
                        ui.colored_label(signature_color(s), s.label());
                    }
                    let same = v.all.iter().filter(|i| i.kind == before.kind);
                    // The game's own file may always return.
                    let candidates: Vec<_> = same
                        .filter(|i| i.refusal().is_none() || i.sha == original || i.sha == *pick)
                        .collect();
                    let caption =
                        |i: &Item| format!("{} · {} · {}", i.version, i.source, &i.sha[..8]);
                    let current = candidates
                        .iter()
                        .find(|i| i.sha == *pick)
                        .map(|i| caption(i))
                        .unwrap_or_else(|| {
                            if pick == &before.sha {
                                "Installierte Version fixiert".into()
                            } else if pick.is_empty() {
                                "Original des Spiels".into()
                            } else {
                                "Version fehlt".into()
                            }
                        });
                    egui::ComboBox::from_id_salt("replacement")
                        .width(300.)
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(pick, String::new(), "Original des Spiels");
                            if !candidates.iter().any(|i| i.sha == before.sha) {
                                ui.selectable_value(
                                    pick,
                                    before.sha.clone(),
                                    "Installierte Version fixieren",
                                );
                            }
                            for i in &candidates {
                                ui.selectable_value(pick, i.sha.clone(), caption(i));
                            }
                        });
                    if !pick.is_empty()
                        && pick != &before.sha
                        && !candidates.iter().any(|i| i.sha == *pick)
                    {
                        ui.colored_label(
                            Color32::YELLOW,
                            "Gewünschte Version zuerst herunterladen oder importieren.",
                        );
                    }
                    if let Some(i) = candidates.iter().find(|i| i.sha == *pick)
                        && i.sha != original
                        && i.sha != before.sha
                        && let Some(why) = i.refusal()
                    {
                        ui.colored_label(Color32::YELLOW, why);
                    }
                })
            });
        }
        v.groups_ui(ui, &game.root, inv);
        sets::extras(ui, &game.root, inv);
        folder::findings(ui, inv);
        if !inv.reasons().is_empty() {
            ui.weak("Zum Original zurück führt meist trotzdem ein Weg, über ein Profil ohne DLL-Auswahl oder die Sicherungen.");
        }
        if ui.button("Weiter zum Profil").clicked() {
            self.page = 3
        }
    }
    fn damaged_backup(&mut self, ui: &mut Ui, d: swap::Damaged) {
        ui.strong("Sicherung mit unlesbarem Protokoll");
        ui.monospace(d.dir.display().to_string());
        ui.label(format!("Grund: {}", d.reason));
        let Some(game) = &d.game else {
            ui.colored_label(
                Color32::YELLOW,
                "Zu welchem Spiel sie gehört, lässt sich nicht feststellen. Ein unterbrochener Wechsel könnte unbemerkt bleiben. Startet ein Spiel nicht mehr, die Spieldateien im Launcher prüfen lassen.",
            );
            return;
        };
        ui.monospace(game.display().to_string());
        if d.released {
            ui.weak(
                "Von dir freigegeben. Protokoll und Sicherungskopien liegen unverändert im Ordner.",
            );
            return;
        }
        ui.colored_label(
            Color32::YELLOW,
            "Der Profilstarter hält dieses Spiel an, und seine DLLs lassen sich nicht wechseln, bis du es freigibst.",
        );
        ui.label("Am besten zuerst die Spieldateien im Launcher prüfen lassen. Er setzt sie auf den Stand des Spiels zurück. Nach der Freigabe gilt die vorhandene Datei als Original. Gelöscht wird nichts.");
        if !self.versions.busy && ui.button("Spiel freigeben").clicked() {
            self.write_task(ui, move |data| swap::release(data, &d.dir))
        }
    }
    pub(super) fn backups_page(&mut self, ui: &mut Ui) {
        let list = swap::snapshots(&self.root);
        let damaged = swap::damaged(&self.root);
        if list.is_empty() && damaged.is_empty() {
            ui.label("Beim ersten DLL-Wechsel wird hier die Sicherung abgelegt.");
        }
        if self.versions.busy {
            ui.spinner();
        }
        for d in damaged {
            card(ui, |ui| self.damaged_backup(ui, d))
        }
        for (dir, s) in list {
            card(ui, |ui| {
                ui.strong(format!(
                    "{} UTC    ·    {}",
                    dir.file_name().unwrap().to_string_lossy(),
                    s.status()
                ));
                ui.monospace(s.game.display().to_string());
                ui.label(s.files());
                if !s.note.is_empty() {
                    ui.weak(&s.note);
                }
                let gone = s.live() && !s.game.is_dir();
                if s.open() {
                    ui.colored_label(
                        Color32::YELLOW,
                        "Unterbrochener Vorgang. Der Profilstarter hält dieses Spiel an, bis er wiederhergestellt oder abgeschlossen ist.",
                    );
                } else if gone {
                    ui.colored_label(Color32::YELLOW, "Spielordner nicht erreichbar.");
                }
                if self.versions.busy || !s.live() {
                    return;
                }
                let asked = self
                    .versions
                    .restore
                    .as_ref()
                    .filter(|(d, _)| *d == dir)
                    .map(|(_, accept)| *accept);
                match asked {
                    Some(false) => {
                        ui.label("Spiel beendet? Dateien, die noch die gewechselte Version enthalten, werden auf den Stand vor diesem Wechsel zurückgesetzt. Inzwischen geänderte Dateien, etwa nach einem Spielupdate, bleiben unverändert und werden danach genannt.");
                    }
                    Some(true) => {
                        ui.label("Alle Spieldateien so lassen, wie sie jetzt sind, und den Vorgang abschließen? Danach startet das Spiel wieder. Die gesicherten Dateien bleiben im Datenordner. Fehlt der Spielordner nur, weil ein Laufwerk nicht eingehängt ist, zuerst das Laufwerk einhängen.");
                    }
                    None => {}
                }
                ui.horizontal_wrapped(|ui| match asked {
                    Some(accept) => {
                        let label = if accept {
                            "Stand übernehmen und abschließen"
                        } else {
                            "Wiederherstellen"
                        };
                        if ui.button(label).clicked() {
                            let game = s.game.clone();
                            self.write_task(ui, move |data| {
                                let mut text = if accept {
                                    swap::accept(data, &dir)?
                                } else {
                                    swap::restore(data, &dir)?
                                };
                                if let Some(hint) = activation::mismatch(data, &game) {
                                    text += &format!("\n{hint}")
                                }
                                Ok(text)
                            })
                        }
                        if ui.button("Abbrechen").clicked() {
                            self.versions.restore = None;
                        }
                    }
                    None => {
                        if !gone && ui.button("Wiederherstellen …").clicked() {
                            self.versions.restore = Some((dir.clone(), false))
                        }
                        if (s.open() || gone) && ui.button("Aktuellen Stand übernehmen …").clicked()
                        {
                            self.versions.restore = Some((dir, true))
                        }
                    }
                });
            });
        }
    }
}
impl Versions {
    pub fn pinned(&self) -> BTreeMap<PathBuf, String> {
        self.picks
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(p, v)| (p.clone(), v.clone()))
            .collect()
    }
    pub fn set_picks(&mut self, p: BTreeMap<PathBuf, String>) {
        self.picks = p
    }
    pub fn matches(&self) -> bool {
        self.pinned().iter().all(|(p, sha)| {
            self.installed
                .iter()
                .any(|(path, i)| path == p && i.as_ref().is_ok_and(|i| i.sha == *sha))
        })
    }
}
impl Versions {
    pub fn snapshot(&self) -> (BTreeMap<PathBuf, String>, String) {
        let mut paths = BTreeMap::new();
        let mut labels = Vec::new();
        for (path, item) in &self.installed {
            let Ok(i) = item else { continue };
            let (group, name) = (family(i.kind), crate::library::NAMES[i.kind]);
            // The game's own files need no fixed version, so an update of the game stays possible.
            if group == Family::Dlss || swap::original(&self.history, path, &i.sha) != i.sha {
                paths.insert(path.clone(), i.sha.clone());
            }
            let label = match group {
                Family::Dlss => ["SR", "RR", "FG"][i.kind],
                // One of the files stands for the set.
                Family::Streamline if name == "sl.interposer.dll" => "Streamline",
                Family::Streamline => continue,
                Family::Native => name,
            };
            labels.push(format!("{label} {} · {}", i.version, &i.sha[..8]));
        }
        (paths, labels.join("  /  "))
    }
}
impl Versions {
    pub fn count(&self) -> usize {
        self.all.len()
    }
}

#[test]
fn download_row_shows_progress_and_cancels() {
    let ctx = egui::Context::default();
    let draw = |state, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let (mut stop, mut area) = (false, egui::Rect::NOTHING);
        let mut out = ctx.run_ui(input, |ui| {
            stop = download_row(ui, state);
            area = ui.min_rect();
        });
        out.textures_delta.clear();
        let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        (stop, area, format!("{:?}", out.shapes), wait)
    };
    let half = (5 << 20, Some(10 << 20));
    draw(half, vec![]);
    let (stop, area, shapes, wait) = draw(half, vec![]);
    assert!(!stop && shapes.contains("5.0 MiB von 10.0 MiB"));
    assert!(wait <= std::time::Duration::from_millis(200));
    // The button is the last item of the row.
    let pos = area.right_center() - egui::vec2(20., 0.);
    let press = |pressed| {
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(half, vec![egui::Event::PointerMoved(pos), button]).0
    };
    assert!(!press(true));
    assert!(press(false));
    assert!(draw((3 << 20, None), vec![]).2.contains("3.0 MiB geladen"));
}
