//! What the search of the game folder found, and questions about the folder itself.
use super::{unusable::Unusable, *};
use crate::{activation, book::Book, confirm, swap};
use anyhow::Context;

/// Folders that the user has added by hand.
pub(super) struct Folders {
    pub list: Vec<PathBuf>,
    file: PathBuf,
    unusable: Option<Unusable>,
}
impl Folders {
    pub fn new(data: &std::path::Path) -> Self {
        let file = data.join("folders.json");
        let (list, unusable) = Unusable::split(file.clone(), Self::read(&file));
        Self {
            list,
            file,
            unusable,
        }
    }
    fn read(file: &std::path::Path) -> anyhow::Result<Vec<PathBuf>> {
        storage::load_or_default(file).context("Liste der hinzugefügten Ordner nicht lesbar")
    }
    /// Why the list is empty although there is a file.
    pub fn problem(&self) -> Option<&str> {
        self.unusable.as_ref().map(|u| u.why.as_str())
    }
    /// Changes what the file holds now. A damaged file stays as it is.
    pub fn edit(&mut self, change: impl FnOnce(&mut Vec<PathBuf>)) -> Result<(), String> {
        let (list, unusable) = Unusable::split(self.file.clone(), Self::read(&self.file));
        self.unusable = unusable;
        if let Some(why) = self.problem() {
            return Err(format!(
                "{why}\nDie Datei {} bleibt unverändert. Unter „Spiele“ kannst du sie beiseitelegen.",
                self.file.display()
            ));
        }
        self.list = list;
        change(&mut self.list);
        storage::save(&self.file, &self.list)
            .map_err(|e| format!("Liste der hinzugefügten Ordner nicht gespeichert: {e:#}"))
    }
    /// Shows a damaged list. Returns a message after the user has moved it away.
    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        let unusable = self.unusable.as_ref()?;
        let result = unusable.show(ui, "Um wieder Ordner hinzuzufügen,")?;
        if result.is_ok() {
            self.unusable = None;
            // The file may have been damaged after the start. What was read then still counts.
            if !self.list.is_empty()
                && let Err(e) = storage::save(&self.file, &self.list)
            {
                return Some(format!(
                    "Liste der hinzugefügten Ordner nicht gespeichert: {e:#}"
                ));
            }
        }
        Some(result.unwrap_or_else(|e| e))
    }
}

pub(super) fn findings(ui: &mut Ui, inv: &Inventory) {
    let reasons = inv.reasons();
    if !reasons.is_empty() {
        ui.colored_label(Color32::LIGHT_RED, "Dateiwechsel gesperrt");
        for text in reasons.iter().take(5) {
            ui.label(text);
        }
        if reasons.len() > 5 {
            ui.collapsing(format!("{} weitere Fundstellen", reasons.len() - 5), |ui| {
                for text in &reasons[5..] {
                    ui.label(text);
                }
            });
        }
    }
    if let Some(advice) = inv.advice() {
        ui.label(advice);
    }
    for note in &inv.notes {
        ui.colored_label(Color32::YELLOW, note);
    }
}
/// Whether this is the game that the app knows from another folder.
fn moved_question(ui: &mut Ui, m: &swap::Moved) -> Option<bool> {
    ui.separator();
    ui.strong("Wurde dieses Spiel verschoben?");
    ui.label(
        "Die App hat DLLs getauscht, als es in diesem Ordner lag. Dort fehlen die Dateien jetzt:",
    );
    ui.monospace(m.from.display().to_string());
    if m.held.is_empty() {
        ui.label("Nach der Nummer in Steam ist es dasselbe Spiel. Getauschte Dateien liegen hier keine mehr. Profile und Sicherungen lassen sich trotzdem übertragen.");
    } else {
        ui.colored_label(
            Color32::YELLOW,
            "Hier liegen noch getauschte Dateien. Bis zu deiner Antwort lassen sich DLLs nicht wechseln:",
        );
        for p in &m.held {
            ui.monospace(p.strip_prefix(&m.to).unwrap_or(p).display().to_string());
        }
    }
    let mut answer = None;
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Ja, Wechsel und Profile übertragen")
            .on_hover_text(
                "Ändert keine Datei im Spiel. Danach holt die App die Originale auch hier zurück.",
            )
            .clicked()
        {
            answer = Some(true)
        }
        if ui
            .button("Nein, anderes Spiel")
            .on_hover_text("Die Dateien in diesem Ordner gelten dann als Originale.")
            .clicked()
        {
            answer = Some(false)
        }
    });
    ui.weak("Fehlt der alte Ordner nur, weil ein Laufwerk nicht eingehängt ist, zuerst das Laufwerk einhängen und „Neu prüfen“ wählen.");
    answer
}
impl Manager {
    /// Program folders below this game that have profiles of their own and are no listed game.
    fn former(&self, root: &std::path::Path) -> Vec<PathBuf> {
        let mut list = Book::former(&self.root, root);
        list.retain(|old| !self.games.iter().any(|g| g.root == *old));
        list
    }
    pub(super) fn folder_questions(&mut self, ui: &mut Ui, game: &Game) {
        let (mut result, mut taken) = (None, false);
        if let Some(inv) = self.inventory.as_ref().filter(|i| i.root_uncertain) {
            ui.separator();
            ui.label("Der Spielordner ließ sich nicht sicher bestimmen. Vermutet wird:");
            ui.monospace(inv.game_root.display().to_string());
            ui.label("Ist das der vollständige Ordner dieses Spiels? Ohne Bestätigung sucht die App auch in den umgebenden Ordnern nach Anti-Cheat. Funde im Spielordner selbst sperren immer. Ändert sich der Ordner, fragt die App erneut.");
            if ui.button("Ja, vollständiger Spielordner").clicked() {
                result = Some(
                    confirm::accept(&self.root, &game.root, inv)
                        .map(|_| "Spielordner bestätigt".to_owned()),
                )
            }
        } else if self.inventory.is_some() && confirm::exists(&self.root, &game.root) {
            ui.horizontal_wrapped(|ui| {
                ui.weak("Als vollständiger Spielordner bestätigt");
                if ui.button("Bestätigung zurücknehmen").clicked() {
                    result = Some(
                        confirm::revoke(&self.root, &game.root)
                            .map(|_| "Bestätigung zurückgenommen".to_owned()),
                    )
                }
            });
        }
        let moved = self.inventory.iter().flat_map(|i| &i.moved);
        let mut asked: Vec<&swap::Moved> = Vec::new();
        for m in moved {
            // One answer counts for the program folder and the folder above it.
            if asked.iter().any(|a| a.related(&m.from)) {
                continue;
            }
            asked.push(m);
            if let Some(answer) = moved_question(ui, m) {
                result = Some(if answer {
                    activation::transfer(&self.root, &game.root, &m.from)
                } else {
                    swap::decline(&self.root, &game.root, &m.from)
                });
                taken = answer
            }
        }
        for old in &self.former {
            ui.separator();
            ui.label("Für einen Unterordner dieses Spiels sind Profile gespeichert:");
            ui.monospace(old.display().to_string());
            ui.label("Frühere Versionen haben ihn für den Spielordner gehalten. Bei der Übernahme bleiben die alten Dateien erhalten.");
            if ui.button("Profile übernehmen").clicked() {
                result = Some(Book::take_over(&self.root, &game.root, old));
                taken = true
            }
        }
        let Some(result) = result else { return };
        if taken {
            // Loads the profiles again.
            self.game = None
        }
        self.select(ui, game.clone());
        self.message = result.unwrap_or_else(|e| format!("{e:#}"));
    }
    pub(super) fn read_former(&mut self) {
        self.former = self
            .game
            .as_ref()
            .map(|g| self.former(&g.root))
            .unwrap_or_default()
    }
}
