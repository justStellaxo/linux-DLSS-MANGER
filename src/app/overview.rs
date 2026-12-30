use super::*;
use crate::{book::Book, swap, wording};

const AMBER: Color32 = Color32::from_rgb(242, 200, 110);
const SHOWN: usize = 4;

/// What the data folder says about all games. Read again every few seconds.
#[derive(Default)]
pub(super) struct Overview {
    read: Option<Instant>,
    /// Game folder and name of the active profile.
    active: Vec<(PathBuf, String)>,
    interrupted: Vec<PathBuf>,
    /// Nothing was ever activated, swapped or started.
    fresh: bool,
}
impl Overview {
    pub fn outdated(&mut self) {
        self.read = None
    }
    fn refresh(&mut self, data: &std::path::Path) {
        if self
            .read
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        let mut active: Vec<_> = library::entries(&data.join("profiles"))
            .filter_map(|p| {
                let b = Book::read(&p).ok()?;
                // Copies and folders whose profiles were taken over do not count.
                (p == crate::book::file(data, &b.root) && b.active.is_some() && b.moved.is_none())
                    .then_some((b.root, b.selected))
            })
            .collect();
        active.sort();
        let history = swap::snapshots(data);
        let mut interrupted: Vec<_> = history
            .iter()
            .filter(|(_, s)| s.open())
            .map(|(_, s)| s.game.clone())
            .collect();
        interrupted.sort();
        interrupted.dedup();
        *self = Self {
            read: Some(Instant::now()),
            fresh: active.is_empty() && history.is_empty() && launch::latest(data).is_none(),
            active,
            interrupted,
        }
    }
}
/// One line of a list, without the height that buttons need.
fn row(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.;
        ui.horizontal_wrapped(body)
    });
}
/// A problem with the page that solves it. Returns whether that page was chosen.
fn problem(ui: &mut Ui, title: &str, text: &str, action: &str) -> bool {
    ui.colored_label(AMBER, title);
    ui.label(text);
    ui.link(action).clicked()
}
impl Manager {
    pub(super) fn game_name(&self, root: &std::path::Path) -> String {
        self.games.iter().find(|g| g.root == root).map_or_else(
            || {
                root.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |g| g.name.clone(),
        )
    }
    fn open_game(&mut self, ui: &Ui, root: &std::path::Path, page: usize) {
        if let Some(game) = self.games.iter().find(|g| g.root == root).cloned() {
            self.select(ui, game)
        }
        self.page = page
    }
    pub(super) fn overview(&mut self, ui: &mut Ui) {
        self.overview.refresh(&self.root);
        self.open_points(ui);
        if self.overview.fresh {
            self.first_steps(ui)
        }
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| self.graphics(ui));
            card(&mut cols[1], |ui| self.active_profiles(ui));
        });
        card(ui, |ui| self.library_summary(ui));
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.heading("Versionen vergleichen");
                ui.label(
                    "MangoHud-Aufnahmen nach Spielprofil auswerten und Frametimes vergleichen.",
                );
                if ui.link("Zu den Messungen").clicked() {
                    self.page = 4
                }
            });
            card(&mut cols[1], |ui| {
                ui.heading("Wiederherstellung");
                ui.label(
                    "Gesicherte DLLs prüfen und den Stand vor einem Wechsel wiederherstellen.",
                );
                if ui.link("Sicherungen öffnen").clicked() {
                    self.page = 6
                }
            });
        });
        ui.collapsing("Datenspeicher", |ui| {
            ui.monospace(self.root.display().to_string());
        });
    }
    fn open_points(&mut self, ui: &mut Ui) {
        // While this window swaps files, the open journal is its own.
        let interrupted = if self.versions.writing {
            vec![]
        } else {
            self.overview.interrupted.clone()
        };
        let start = self
            .starts
            .1
            .clone()
            .filter(|r| r.outcome != Outcome::Started && !interrupted.contains(&r.game));
        let unlock = self.unlocks.has_open_checks();
        if interrupted.is_empty() && start.is_none() && !unlock {
            if !self.overview.fresh {
                ui.colored_label(GREEN, "Keine offenen Punkte bekannt.");
            }
            return;
        }
        card(ui, |ui| {
            ui.heading("Offene Punkte");
            for game in interrupted {
                let title = format!("DLL-Wechsel unterbrochen · {}", self.game_name(&game));
                let text = "Der Profilstarter hält das Spiel an, bis der Wechsel zurückgenommen oder abgeschlossen ist.";
                if problem(ui, &title, text, "Zu den Sicherungen") {
                    self.page = 6
                }
                ui.add_space(6.);
            }
            if let Some(r) = start {
                start_report(ui, &r);
                if ui.link("Zum Profil").clicked() {
                    self.open_game(ui, &r.game, 3)
                }
                ui.add_space(6.);
            }
            if unlock
                && problem(
                    ui,
                    "Unlocks · Einrichtung prüfen",
                    "Ein Skript wurde gestartet, das Ergebnis ist noch nicht geprüft.",
                    "Zu den Unlocks",
                )
            {
                self.page = 7
            }
        });
    }
    fn first_steps(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.heading("Erste Schritte");
            for (title, text, page) in [
                (
                    "1. Spiel auswählen",
                    "Ein gefundenes Spiel anklicken oder seinen Ordner hinzufügen.",
                    1,
                ),
                (
                    "2. Profil aktivieren",
                    "Eine Vorlage wählen, speichern und aktivieren. Die DLSS-Version lässt sich vorher im DLL-Katalog festlegen.",
                    3,
                ),
                (
                    "3. Profilstarter in Steam eintragen",
                    "Nach dem Aktivieren kopieren und in Steam bei den Startoptionen einfügen. Erst damit gilt das Profil im Spiel.",
                    3,
                ),
            ] {
                if ui.link(title).clicked() {
                    self.page = page
                }
                ui.label(text);
            }
        });
    }
    fn graphics(&mut self, ui: &mut Ui) {
        ui.heading("Grafikkarten");
        let Some(s) = &self.system else {
            ui.spinner();
            return;
        };
        for (count, card) in s.groups() {
            let name = wording::card(card);
            ui.strong(if count > 1 {
                format!("{count} × {name}")
            } else {
                name
            });
            ui.weak(system::driver(card));
        }
        if !s.has_nvidia() {
            for hint in s.advice() {
                ui.label(hint.text);
            }
        }
        if ui.link("Treiber und Empfehlungen").clicked() {
            self.page = 5
        }
    }
    fn active_profiles(&mut self, ui: &mut Ui) {
        ui.heading("Aktive Profile");
        if self.overview.active.is_empty() {
            ui.label("Für kein Spiel ist ein Profil aktiv.");
        }
        let mut opened = None;
        for (root, profile) in self.overview.active.iter().take(SHOWN) {
            row(ui, |ui| {
                if ui
                    .link(self.game_name(root))
                    .on_hover_text(root.display().to_string())
                    .clicked()
                {
                    opened = Some(root.clone())
                }
                ui.weak(format!("Profil „{profile}“"));
            });
        }
        if let Some(more) = self.overview.active.len().checked_sub(SHOWN + 1) {
            ui.weak(format!("und {} weitere", more + 1));
        }
        if let Some(root) = opened {
            self.open_game(ui, &root, 3)
        }
    }
    fn library_summary(&mut self, ui: &mut Ui) {
        ui.heading("Spielebibliothek");
        if self.games.is_empty() {
            ui.label("Füge einen Spielordner hinzu oder suche nach installierten Spielen. Beim Scan bleiben die Dateien unverändert.");
        } else {
            let mut selected = None;
            for g in self.games.iter().take(SHOWN) {
                row(ui, |ui| {
                    if ui.link(&g.name).clicked() {
                        selected = Some(g.clone())
                    }
                    ui.weak(&g.launcher);
                });
            }
            if let Some(g) = selected {
                self.select(ui, g);
                self.page = 1
            }
        }
        ui.weak(format!(
            "Installationen: {}   ·   DLLs im Katalog: {}",
            self.games.len(),
            self.versions.count()
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Bibliothek öffnen").clicked() {
                self.page = 1;
            }
            if ui.button("+  Spielordner").clicked() {
                self.add(ui)
            }
            if ui
                .add_enabled(!self.loading, egui::Button::new("Aktualisieren"))
                .clicked()
            {
                self.refresh(ui)
            }
        });
    }
}
