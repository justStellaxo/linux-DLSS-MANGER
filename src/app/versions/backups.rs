//! The page with all backups: way back, interrupted swaps and removal.
use super::{
    stock::{answer, line},
    *,
};
use crate::{activation, wording};

fn count(n: usize) -> String {
    match n {
        1 => "1 Sicherung".into(),
        n => format!("{n} Sicherungen"),
    }
}
impl Manager {
    fn damaged_backup(&mut self, ui: &mut Ui, d: &swap::Damaged) {
        ui.strong(format!(
            "{}    ·    Sicherung mit unlesbarem Protokoll",
            d.title
        ));
        ui.monospace(d.dir.display().to_string());
        ui.label(format!("Grund: {}", d.reason));
        if let Some(game) = &d.game {
            ui.monospace(game.display().to_string());
        }
        if d.released {
            ui.weak(
                "Von dir freigegeben. Protokoll und Sicherungskopien liegen unverändert im Ordner.",
            );
            return;
        }
        let button = if d.game.is_some() {
            ui.colored_label(
                Color32::YELLOW,
                "Der Profilstarter hält dieses Spiel an, und seine DLLs lassen sich nicht wechseln, bis du es freigibst.",
            );
            ui.label("Am besten zuerst die Spieldateien im Launcher prüfen lassen. Er setzt sie auf den Stand des Spiels zurück. Nach der Freigabe gilt die vorhandene Datei als Original. Gelöscht wird nichts.");
            "Spiel freigeben"
        } else {
            ui.colored_label(
                Color32::YELLOW,
                "Zu welchem Spiel sie gehört, lässt sich nicht feststellen. Ein unterbrochener Wechsel könnte unbemerkt bleiben. Startet ein Spiel nicht mehr, die Spieldateien im Launcher prüfen lassen.",
            );
            if d.dir.ends_with("backups") {
                return;
            }
            ui.label("Bis du das bestätigst, behält die App alle fertigen Sicherungen und alle Versionen im Katalog. Diese Sicherung selbst bleibt auch danach liegen.");
            "Gesehen, Aufräumen erlauben"
        };
        if !self.versions.busy && ui.button(button).clicked() {
            let dir = d.dir.clone();
            self.write_task(ui, move |data| swap::release(data, &dir))
        }
    }
    pub(in crate::app) fn backups_page(&mut self, ui: &mut Ui) {
        self.read_stock(ui);
        if self.versions.busy {
            ui.spinner();
        }
        let Some(stock) = self.versions.stock.stock.take() else {
            ui.spinner();
            return;
        };
        if stock.backups.is_empty() && stock.damaged.is_empty() {
            ui.label("Noch keine Sicherungen. Vor jedem DLL-Wechsel legt die App hier eine an, damit du das Original zurückholen kannst.");
        }
        for d in &stock.damaged {
            card(ui, |ui| self.damaged_backup(ui, d))
        }
        if !stock.backups.is_empty() {
            card(ui, |ui| self.cleanup(ui, &stock.backups))
        }
        for b in &stock.backups {
            card(ui, |ui| self.backup(ui, b))
        }
        self.versions.stock.stock = Some(stock);
    }
    fn cleanup(&mut self, ui: &mut Ui, all: &[swap::Backup]) {
        ui.heading("Speicherplatz");
        let (kept, done): (Vec<_>, Vec<_>) = all.iter().partition(|b| b.keep.is_some());
        let size = |list: &[&swap::Backup]| wording::bytes(list.iter().map(|b| b.bytes).sum());
        if !kept.is_empty() {
            ui.label(format!("Bleibt: {} · {}", count(kept.len()), size(&kept)));
        }
        if done.is_empty() {
            ui.weak(
                "Im Moment lässt sich keine Sicherung entfernen. Der Grund steht jeweils dabei.",
            );
            return;
        }
        ui.label(format!(
            "Nicht mehr benötigt: {} · {}",
            count(done.len()),
            size(&done)
        ));
        if self.versions.busy {
            return;
        }
        if self.versions.ask != Some(Ask::Backups) {
            if ui.button("Nicht mehr benötigte entfernen …").clicked() {
                self.versions.ask = Some(Ask::Backups)
            }
            return;
        }
        ui.label("Die gesicherten Dateien dieser Wechsel endgültig löschen? Spieldateien ändern sich nicht. Was noch für einen Rückweg gebraucht wird, bleibt.");
        match answer(ui, &format!("{} entfernen", count(done.len()))) {
            Some(true) => {
                let dirs: Vec<_> = done.iter().map(|b| b.dir.clone()).collect();
                self.write_task(ui, move |data| swap::remove(data, &dirs))
            }
            Some(false) => self.versions.ask = None,
            None => {}
        }
    }
    fn backup(&mut self, ui: &mut Ui, b: &swap::Backup) {
        let (s, dir) = (&b.snapshot, &b.dir);
        line(ui, |ui| {
            ui.strong(format!("{}    ·    {}", b.title, s.status()))
                .on_hover_text(dir.file_name().unwrap_or_default().to_string_lossy());
            ui.weak(wording::bytes(b.bytes));
        });
        ui.monospace(s.game.display().to_string());
        ui.label(s.files());
        if !s.note.is_empty() {
            ui.weak(&s.note);
        }
        let gone = s.live() && b.gone;
        if s.open() {
            ui.colored_label(
                Color32::YELLOW,
                "Unterbrochener Vorgang. Der Profilstarter hält dieses Spiel an, bis er wiederhergestellt oder abgeschlossen ist.",
            );
        } else if gone && b.moved.is_none() {
            ui.colored_label(Color32::YELLOW, "Spielordner nicht erreichbar.");
        } else if b.updated {
            ui.colored_label(
                Color32::YELLOW,
                "Steam hat das Spiel seit diesem Wechsel aktualisiert. Vor dem Wiederherstellen fragt die App nach.",
            );
        }
        if s.removed {
            ui.colored_label(
                Color32::YELLOW,
                "Das Entfernen wurde unterbrochen, ein Teil der Dateien ist noch da.",
            );
        }
        if let Some(root) = &b.moved {
            ui.colored_label(Color32::YELLOW, swap::elsewhere(root));
            if !self.versions.busy && ui.button("Spiel am neuen Ort öffnen").clicked() {
                let known = self.games.iter().find(|g| g.root == *root).cloned();
                self.select(ui, known.unwrap_or_else(|| Game::folder(root.clone())));
                self.page = 1
            }
            return;
        }
        match &b.keep {
            Some(why) => ui.weak(format!("Bleibt erhalten. {why}")),
            None => ui.weak("Wird nicht mehr gebraucht."),
        };
        if self.versions.busy {
            return;
        }
        let ask = self.versions.ask.clone();
        let (restore, accept, remove) = (
            Ask::Restore(dir.clone()),
            Ask::Accept(dir.clone()),
            Ask::Backup(dir.clone()),
        );
        let updated = format!(
            "{}\n{}\nTrotzdem die gesicherte Datei zurückholen? Das Spiel muss dafür beendet sein.",
            swap::UPDATED,
            s.files()
        );
        let own = b.updated && !s.open();
        let (text, yes) = if ask.as_ref() == Some(&restore) && b.updated {
            (updated.as_str(), "Trotzdem wiederherstellen")
        } else if ask.as_ref() == Some(&accept) && own {
            (
                "Gehören die Dateien im Spiel zum Update von Steam? Dann gelten sie ab jetzt als Original des Spiels, und dieser Wechsel lässt sich nicht mehr zurücknehmen. Sicher ist das, wenn Steam die Spieldateien überprüft und nichts ersetzt hat.",
                "Als Original des Spiels behalten",
            )
        } else if ask.as_ref() == Some(&restore) {
            (
                "Spiel beendet? Dateien, die noch die gewechselte Version enthalten, werden auf den Stand vor diesem Wechsel zurückgesetzt. Inzwischen geänderte Dateien, etwa nach einem Spielupdate, bleiben unverändert und werden danach genannt.",
                "Wiederherstellen",
            )
        } else if ask.as_ref() == Some(&accept) && gone {
            (
                "Ist das Spiel wirklich gelöscht? Nur dann abschließen. Die Sicherung gilt danach als nicht mehr benötigt und lässt sich entfernen.\nWurde es verschoben, hier abbrechen und es unter „Spiele“ am neuen Ort öffnen, notfalls über „+  Spielordner“. Fehlt nur ein Laufwerk, zuerst das Laufwerk einhängen.",
                "Spiel ist gelöscht, abschließen",
            )
        } else if ask.as_ref() == Some(&accept) {
            (
                "Alle Spieldateien so lassen, wie sie jetzt sind, und den Vorgang abschließen? Danach startet das Spiel wieder. Die gesicherten Dateien bleiben im Datenordner.",
                "Stand übernehmen und abschließen",
            )
        } else if ask.as_ref() == Some(&remove) && b.keep.is_none() {
            (
                "Die gesicherten Dateien dieses Wechsels endgültig löschen? Spieldateien ändern sich nicht.",
                "Entfernen",
            )
        } else {
            if !s.live() && b.keep.is_some() {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                let mut offer = |on: bool, label: &str, action: Ask| {
                    if on && ui.button(label).clicked() {
                        self.versions.ask = Some(action)
                    }
                };
                offer(s.live() && !gone, "Wiederherstellen …", restore);
                offer(
                    s.open() || gone,
                    "Aktuellen Stand übernehmen …",
                    accept.clone(),
                );
                offer(own && !gone, "Datei im Spiel behalten …", accept);
                offer(b.keep.is_none(), "Entfernen …", remove);
            });
            return;
        };
        ui.label(text);
        match answer(ui, yes) {
            Some(false) => self.versions.ask = None,
            Some(true) => {
                let (dir, game, agreed) = (dir.clone(), s.game.clone(), b.updated);
                self.write_task(ui, move |data| {
                    let mut text = match ask {
                        Some(Ask::Backup(_)) => return swap::remove(data, &[dir]),
                        Some(Ask::Accept(_)) => swap::accept(data, &dir)?,
                        _ => swap::restore_as(data, &dir, agreed)?,
                    };
                    if let Some(hint) = activation::mismatch(data, &game) {
                        text += &format!("\n{hint}")
                    }
                    Ok(text)
                })
            }
            None => {}
        }
    }
}
