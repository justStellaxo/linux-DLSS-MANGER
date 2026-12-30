//! Input in the profile editor that is not saved yet, and the question before it would be lost.
use super::*;
use crate::profile::Profile;

/// What replaces the draft.
pub(super) enum Leave {
    Profile(String),
    Preset(usize),
    /// Settings that are saved nowhere yet, from a file or a measurement.
    Draft(String, Profile),
    Game(Game),
    Close,
}
impl Manager {
    /// The draft with the files chosen in the catalog, if leaving it would lose something.
    fn unsaved_draft(&self) -> Option<Profile> {
        let mut draft = self.editor.draft.clone();
        draft.dlls = self.versions.pinned();
        self.editor.differs(&draft).then_some(draft)
    }
    pub(super) fn unsaved(&self) -> bool {
        self.unsaved_draft().is_some()
    }
    /// Replaces the draft at once if nothing would be lost, otherwise asks first.
    pub(super) fn leave(&mut self, ui: &Ui, to: Leave) {
        if self.unsaved() {
            self.leaving = Some(to)
        } else {
            self.replace_draft(ui, to)
        }
    }
    fn replace_draft(&mut self, ui: &Ui, to: Leave) {
        match to {
            Leave::Profile(name) => self.editor.open(&name),
            Leave::Preset(i) => self
                .editor
                .start(crate::profile::PRESETS[i].into(), Profile::preset(i)),
            Leave::Draft(name, p) => {
                self.editor.start_unsaved(name, p);
                self.page = 3
            }
            Leave::Game(game) => return self.select(ui, game),
            Leave::Close => {
                self.closing = true;
                return;
            }
        }
        self.versions.set_picks(self.editor.draft.dlls.clone());
    }
    pub(super) fn leave_question(&mut self, ui: &Ui) {
        let Some(to) = self.leaving.take() else {
            return;
        };
        let name = self.editor.name.trim().to_owned();
        let (mut save, mut discard) = (false, false);
        let window = egui::Modal::new(egui::Id::unique("unsaved"))
            .frame(egui::Frame::popup(ui.style()).inner_margin(20));
        let answer = window.show(ui.ctx(), |ui| {
            ui.set_max_width(520.);
            ui.spacing_mut().item_spacing.y = 12.;
            ui.heading("Änderungen nicht gespeichert");
            ui.label(format!(
                "Im Profil „{name}“ stehen Eingaben, die noch nicht gespeichert sind. {}",
                match &to {
                    Leave::Game(g) => format!("Beim Wechsel zu „{}“ gehen sie verloren.", g.name),
                    Leave::Close => "Beim Schließen gehen sie verloren.".into(),
                    _ => "Mit der neuen Auswahl gehen sie verloren.".to_owned(),
                }
            ));
            if name.is_empty() {
                ui.label("Zum Speichern fehlt ein Name.");
            }
            ui.horizontal_wrapped(|ui| {
                save = ui
                    .add_enabled(!name.is_empty(), egui::Button::new("Speichern und weiter"))
                    .clicked();
                discard = ui.button("Verwerfen und weiter").clicked();
                ui.button("Hier bleiben").clicked()
            })
            .inner
        });
        if save {
            self.editor.draft.dlls = self.versions.pinned();
            if let Err(e) = self.editor.save(&self.root) {
                self.message = format!("Nicht gespeichert. {e:#}");
                return;
            }
        }
        if save || discard {
            self.editor.keep(self.versions.pinned());
            self.replace_draft(ui, to)
        } else if !answer.inner && !answer.should_close() {
            self.leaving = Some(to)
        }
    }
    /// The draft stays while other pages are open, so there a reminder is enough.
    pub(super) fn unsaved_hint(&mut self, ui: &mut Ui) {
        if self.page == 3 || !self.unsaved() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                Color32::YELLOW,
                format!(
                    "Profil „{}“ hat Änderungen, die noch nicht gespeichert sind.",
                    self.editor.name.trim()
                ),
            );
            if self.game.is_some() && ui.link("Zum Profil").clicked() {
                self.page = 3
            }
        });
    }
    /// Takes over what another window saved. Own input is never replaced.
    pub(super) fn sync_profiles(&mut self) {
        if self.versions.busy || self.game.is_none() {
            return;
        }
        let unsaved = self.unsaved();
        let mut changed = self.editor.reload(&self.root);
        if !changed && !unsaved {
            changed = self.editor.follow()
        }
        if changed {
            self.versions.set_picks(self.editor.draft.dlls.clone())
        }
    }
    /// "Als Entwurf laden" on this page writes to the editor itself. This puts the old draft back,
    /// so that the measured one arrives in the same way as any other.
    pub(super) fn measure_page(&mut self, ui: &mut Ui) {
        let state = |app: &Self| {
            let mut draft = app.editor.draft.clone();
            draft.dlls = app.versions.pinned();
            (app.editor.name.clone(), draft)
        };
        let old = state(self);
        self.measurements(ui);
        let new = state(self);
        if self.page != 3 || new == old {
            return;
        }
        self.page = 4;
        self.versions.set_picks(old.1.dlls.clone());
        (self.editor.name, self.editor.draft) = old;
        self.leave(ui, Leave::Draft(new.0, new.1))
    }
}
