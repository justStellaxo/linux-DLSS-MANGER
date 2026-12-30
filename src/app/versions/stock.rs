//! What backups and catalog hold and who needs it, and the list of the catalog.
use super::*;
use crate::{catalog::usage, wording};
use std::sync::{Arc, Mutex};

/// Read by a worker thread, because it compares files.
pub(in crate::app) struct Stock {
    pub backups: Vec<swap::Backup>,
    pub damaged: Vec<swap::Damaged>,
    uses: usage::Uses,
    sizes: BTreeMap<String, u64>,
}
/// The last reading. It is repeated when a page opens, when the window gets the focus and
/// after every operation, not in every frame.
#[derive(Default)]
pub(super) struct Shelf {
    pub stock: Option<Stock>,
    loading: bool,
    stale: bool,
    /// Held while files are compared. A swap waits for it, because it refuses to work in a
    /// game folder with open files.
    pub reading: Arc<Mutex<()>>,
    /// Page and frame that used it last.
    seen: (usize, u64),
}
impl Shelf {
    pub fn outdated(&mut self) {
        self.stale = true
    }
}
impl Versions {
    pub(in crate::app) fn stocked(&mut self, stock: Stock) {
        self.stock.loading = false;
        self.stock.stock = Some(stock)
    }
    #[cfg(test)]
    pub(in crate::app) fn occupied(&self) -> bool {
        self.busy || self.stock.loading
    }
}
/// Files that are shown, used and removed together: one file, or a whole Streamline version.
struct Entry<'a> {
    items: Vec<&'a Item>,
    bytes: u64,
    /// Who needs one of the files.
    uses: Vec<String>,
}
impl Entry<'_> {
    fn title(&self) -> String {
        let first = self.items[0];
        match family(first.kind) {
            Family::Streamline => {
                format!(
                    "Streamline {} · {} Dateien",
                    first.version,
                    self.items.len()
                )
            }
            _ => format!("{} {}", LABELS[first.kind], first.version),
        }
    }
    fn shas(&self) -> Vec<String> {
        self.items.iter().map(|i| i.sha.clone()).collect()
    }
}
fn group(all: &[Item]) -> Vec<Vec<&Item>> {
    let mut groups: Vec<Vec<&Item>> = Vec::new();
    for item in all {
        let streamline = |i: &Item| family(i.kind) == Family::Streamline;
        let set = groups
            .iter_mut()
            .find(|g| streamline(item) && streamline(g[0]) && g[0].version == item.version);
        match set {
            Some(g) => g.push(item),
            None => groups.push(vec![item]),
        }
    }
    groups
}
/// Text of several styles in a row, without the height that buttons need.
pub(super) fn line(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.;
        ui.horizontal_wrapped(body)
    });
}
/// The buttons of a question. `Some(true)` is a yes.
pub(super) fn answer(ui: &mut Ui, yes: &str) -> Option<bool> {
    ui.horizontal_wrapped(|ui| {
        let yes = ui.button(yes).clicked();
        let no = ui.button("Abbrechen").clicked();
        (yes || no).then_some(yes)
    })
    .inner
}
impl Manager {
    /// Starts a new reading if the last one may be out of date.
    pub(super) fn read_stock(&mut self, ui: &Ui) {
        let frame = ui.ctx().cumulative_frame_nr();
        let focus = ui.input(|i| {
            let mut events = i.events.iter();
            events.any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        let busy = self.versions.busy;
        let shelf = &mut self.versions.stock;
        let (page, last) = std::mem::replace(&mut shelf.seen, (self.page, frame));
        shelf.stale |= focus || page != self.page || frame > last + 1;
        if !shelf.stale || shelf.loading || busy {
            return;
        }
        shelf.stale = false;
        shelf.loading = true;
        let reading = shelf.reading.clone();
        let data = self.root.clone();
        self.work(ui, move || {
            let _reading = reading.lock();
            Event::Stock(Stock {
                backups: swap::backups(&data),
                damaged: swap::damaged(&data),
                uses: usage::uses(&data),
                sizes: usage::sizes(&data),
            })
        })
    }
    fn entries<'a>(&self, stock: &Stock, all: &'a [Item]) -> Vec<Entry<'a>> {
        group(all)
            .into_iter()
            .map(|items| {
                let mut uses: Vec<_> = items
                    .iter()
                    .flat_map(|i| stock.uses.of(&i.sha))
                    .map(|u| format!("{} · {}", self.game_name(&u.game), u.what))
                    .collect();
                // Not saved yet, so no profile names it.
                if uses.is_empty()
                    && items
                        .iter()
                        .any(|i| self.versions.picks.values().any(|sha| *sha == i.sha))
                {
                    uses.push("Auswahl in diesem Fenster".into())
                }
                uses.sort();
                uses.dedup();
                let bytes = items.iter().filter_map(|i| stock.sizes.get(&i.sha)).sum();
                Entry { items, bytes, uses }
            })
            .collect()
    }
    pub(super) fn catalog_list(&mut self, ui: &mut Ui) {
        let all = std::mem::take(&mut self.versions.all);
        let stock = self.versions.stock.stock.take();
        card(ui, |ui| {
            ui.heading("Lokaler Katalog");
            let waiting = all.iter().filter(|i| i.waiting()).count();
            if waiting > 0 {
                ui.colored_label(
                    Color32::YELLOW,
                    format!("Nicht bestätigte Herkunft: {waiting}. Solche Dateien werden erst eingesetzt, wenn du sie hier freigibst."),
                );
            }
            match &stock {
                _ if all.is_empty() => {
                    ui.label("Noch leer. Oben zuerst „NVIDIA-Versionen abrufen“, dann eine Version laden. Oder eine Datei importieren.");
                }
                Some(stock) => self.catalog_entries(ui, stock, &all),
                None => {
                    ui.spinner();
                }
            }
        });
        // An operation may have started, but its result arrives with a later frame.
        self.versions.all = all;
        self.versions.stock.stock = stock;
    }
    fn catalog_entries(&mut self, ui: &mut Ui, stock: &Stock, all: &[Item]) {
        let entries = self.entries(stock, all);
        let bytes = entries.iter().map(|e| e.bytes).sum();
        let unused: Vec<_> = entries
            .iter()
            .filter(|e| e.uses.is_empty() && stock.uses.doubt.is_none())
            .collect();
        let free = unused.iter().map(|e| e.bytes).sum();
        ui.label(format!(
            "{} Dateien belegen {}. Nicht verwendet: {}.",
            all.len(),
            wording::bytes(bytes),
            wording::bytes(free)
        ));
        if let Some(why) = &stock.uses.doubt {
            ui.colored_label(
                Color32::YELLOW,
                format!("{why}. Deshalb lässt sich nicht feststellen, welche Versionen noch gebraucht werden. Bis das geklärt ist, bleibt alles im Katalog."),
            );
        }
        let mut remove = None;
        if self.versions.ask == Some(Ask::Files) && !unused.is_empty() {
            ui.label("Diese Versionen verwendet kein Profil, kein Spiel und keine Sicherung:");
            for e in &unused {
                ui.label(format!("•  {}", e.title()));
            }
            ui.label("Veröffentlichte Versionen kannst du wieder laden. Selbst importierte Dateien gibt es danach nur noch dort, wo du sie herhast.");
            let yes = format!("Alle entfernen ({})", wording::bytes(free));
            match answer(ui, &yes) {
                Some(true) => remove = Some(unused.iter().flat_map(|e| e.shas()).collect()),
                Some(false) => self.versions.ask = None,
                None => {}
            }
        } else if !unused.is_empty() && ui.button("Unbenutzte entfernen …").clicked() {
            self.versions.ask = Some(Ask::Files)
        }
        let mut accepted = None;
        ui.collapsing(format!("Alle Versionen · {}", entries.len()), |ui| {
            for e in &entries {
                ui.add_space(10.);
                ui.separator();
                ui.add_space(4.);
                ui.push_id(&e.items[0].sha, |ui| {
                    self.catalog_entry(ui, e, stock, &mut accepted, &mut remove)
                });
            }
        });
        if let Some(sha) = accepted {
            self.task(ui, move |data| catalog::accept(data, &sha))
        } else if let Some(shas) = remove {
            self.write_task(ui, move |data| usage::remove(data, &shas))
        }
    }
    fn catalog_entry(
        &mut self,
        ui: &mut Ui,
        e: &Entry,
        stock: &Stock,
        accepted: &mut Option<String>,
        remove: &mut Option<Vec<String>>,
    ) {
        let first = e.items[0];
        let v = &mut self.versions;
        line(ui, |ui| {
            ui.strong(e.title());
            ui.weak(format!("{} · {}", first.source, wording::bytes(e.bytes)));
        });
        match &first.signature {
            Some(s) => ui.colored_label(signature_color(s), s.label()),
            None => ui.weak("Signatur noch nicht geprüft"),
        };
        if let Some(why) = e.items.iter().find_map(|i| i.unusable()) {
            ui.weak(why);
        } else if first.waiting() {
            if v.asked.as_ref() == Some(&first.sha) {
                ui.label("Bei Mods ist eine fehlende oder fremde Signatur normal. Die App kann dann aber nicht erkennen, wer die Datei erstellt hat und ob sie Schadcode enthält. Nur freigeben, wenn du der Quelle vertraust.");
                match answer(ui, "Ich vertraue der Quelle") {
                    Some(true) => *accepted = Some(first.sha.clone()),
                    Some(false) => v.asked = None,
                    None => {}
                }
            } else if ui.button("Trotzdem verwenden …").clicked() {
                v.asked = Some(first.sha.clone())
            }
        } else if first.accepted && first.signature.as_ref().is_some_and(|s| !s.nvidia()) {
            ui.weak("Von dir freigegeben");
        }
        let asked = Ask::File(first.sha.clone());
        if !e.uses.is_empty() {
            ui.label("Wird gebraucht von:");
            for user in &e.uses {
                ui.label(format!("•  {user}"));
            }
        } else if stock.uses.doubt.is_none() && v.ask.as_ref() == Some(&asked) {
            ui.label("Aus dem Katalog entfernen? Spieldateien ändern sich dadurch nicht.");
            match answer(ui, "Entfernen") {
                Some(true) => *remove = Some(e.shas()),
                Some(false) => v.ask = None,
                None => {}
            }
        } else if stock.uses.doubt.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.weak("Nicht verwendet");
                if ui.button("Entfernen …").clicked() {
                    v.ask = Some(asked)
                }
            });
        }
        ui.collapsing("Details", |ui| {
            for i in &e.items {
                ui.label(crate::library::NAMES[i.kind]);
                ui.label("Prüfsumme (SHA-256)");
                ui.monospace(&i.sha);
            }
        });
    }
}
