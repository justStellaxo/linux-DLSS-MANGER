use super::{unusable::Unusable, *};
use crate::setup::{self, Pending};
use crate::{terminal, wording};
use gpu_unlocker::text::Lang;
use gpu_unlocker::*;
// The launcher has a type of the same name.
use gpu_unlocker::Report;
use std::ffi::OsString;
use wording::de;

const RED: Color32 = Color32::from_rgb(255, 143, 134);
const AMBER: Color32 = Color32::from_rgb(242, 200, 110);

pub(super) struct Unlocks {
    view: Option<View>,
    pending: Vec<Pending>,
    /// The list of open checks cannot be read.
    unusable: Option<Unusable>,
    /// A terminal is being opened.
    busy: bool,
    source_dir: String,
    path: OsString,
    /// Counts opened plans and started scripts, see `scroll_id`.
    opened: usize,
    started: usize,
}

/// The opened plan. It is computed anew from the current report each time.
struct View {
    target: PlanTarget,
    title: String,
    enable: bool,
    trial: bool,
    remove_packages: bool,
    /// The plan whose risks the user confirmed. Any change asks again.
    confirmed: Option<Plan>,
}

impl Unlocks {
    pub fn new(root: &std::path::Path) -> (Self, String) {
        let list = setup::load_pending(root);
        let (pending, unusable) = Unusable::split(setup::pending_file(root), list);
        let message = unusable.as_ref().map(|u| u.why.clone());
        let page = Self {
            view: None,
            pending,
            unusable,
            busy: false,
            source_dir: setup::source_dir(root),
            path: std::env::var_os("PATH").unwrap_or_default(),
            opened: 0,
            started: 0,
        };
        (page, message.unwrap_or_default())
    }
    /// A plan opens at its top, where the risks are, and so does the list after
    /// a script was started. Going back keeps the place in the list.
    pub fn scroll_id(&self) -> (bool, usize) {
        match self.view {
            Some(_) => (true, self.opened),
            None => (false, self.started),
        }
    }
    pub fn has_open_checks(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// The window toolkit is built without support for opening links.
fn link(ui: &mut Ui, title: &str, url: &str) {
    if ui
        .link(title)
        .on_hover_text(format!("{url}\nKlick öffnet den Browser"))
        .clicked()
    {
        let child = std::process::Command::new("xdg-open").arg(url).spawn();
        match child {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(_) => ui.ctx().copy_text(url.into()),
        }
    }
}

fn panel(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_rgb(20, 24, 28))
        .corner_radius(8)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            body(ui);
        });
}

fn evidence(ui: &mut Ui, list: &[Evidence]) {
    if list.is_empty() {
        return;
    }
    ui.weak("Nachweise");
    for item in list {
        ui.label(
            RichText::new(wording::evidence(item))
                .monospace()
                .size(12.5)
                .weak(),
        );
    }
}

fn hurdles(ui: &mut Ui, list: &[Hurdle], id: Option<UnlockId>) {
    for hurdle in list {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(AMBER, "•");
            ui.label(de(hurdle));
            if let Some(url) = id.map_or_else(|| hurdle.url(), |id| hurdle.url_for(id)) {
                link(ui, "Quelle", url);
            }
        });
    }
}

fn state_color(ui: &Ui, state: &State) -> Color32 {
    match state {
        State::Failed { .. } => RED,
        State::LostAfterResume | State::Unknown { .. } => AMBER,
        State::Measured {
            rate: Rate::Full, ..
        } => GREEN,
        _ => ui.visuals().text_color(),
    }
}

fn is_nvidia(card: &Card) -> bool {
    card.vendor == 0x10de
}

fn name_of(report: &Report, pci: &str) -> String {
    let name = report.card(pci).map_or("Karte".into(), wording::card);
    format!("{name} ({pci})")
}

fn title_of(report: &Report, target: &PlanTarget) -> String {
    match target {
        PlanTarget::Unlock { pci, id } => format!("{} · {}", de(id), name_of(report, pci)),
        PlanTarget::P2p { a, b } => {
            format!("P2P · {} und {}", name_of(report, a), name_of(report, b))
        }
    }
}

fn state_of(report: &Report, target: &PlanTarget) -> Option<String> {
    match target {
        PlanTarget::Unlock { pci, id } => report
            .card(pci)?
            .unlock(*id)
            .map(|u| u.state_text(Lang::De)),
        PlanTarget::P2p { a, b } => report.pair(a, b).map(|p| de(&p.state)),
    }
}

/// Boxes and circles are hardly visible on a card without an outline.
fn outline_choices(ui: &mut Ui) {
    let line = egui::Stroke::new(1., Color32::from_rgb(125, 140, 151));
    ui.visuals_mut().widgets.inactive.bg_stroke = line;
}

/// The two buttons. Returns the view to open.
fn buttons(ui: &mut Ui, report: &Report, target: PlanTarget, worked: bool) -> Option<View> {
    let (set_up, take_back) = setup::offers(report, &target);
    let mut chosen = None;
    if set_up || take_back {
        ui.horizontal_wrapped(|ui| {
            if set_up && ui.button("Einrichten …").clicked() {
                chosen = Some(true);
            }
            if take_back && ui.button("Zurücknehmen …").clicked() {
                chosen = Some(false);
            }
        });
    }
    chosen.map(|enable| View {
        title: title_of(report, &target),
        target,
        enable,
        // After a trial that worked the next step is the permanent setup.
        trial: !worked,
        remove_packages: true,
        confirmed: None,
    })
}

fn unlock_block(ui: &mut Ui, report: &Report, card: &Card, unlock: &Unlock) -> Option<View> {
    let mut opened = None;
    panel(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(de(&unlock.id));
            ui.weak("·");
            ui.weak(de(&unlock.availability));
        });
        let (brings, not) = wording::about(unlock.id, card.generation);
        ui.label(brings);
        ui.weak(not);
        ui.horizontal_wrapped(|ui| {
            ui.label("Zustand:");
            ui.colored_label(state_color(ui, &unlock.state), unlock.state_text(Lang::De));
            if unlock.after_suspend != AfterSuspend::NoSuspendSeen {
                ui.weak(format!("· {}", de(&unlock.after_suspend)));
            }
        });
        hurdles(ui, &unlock.hurdles, Some(unlock.id));
        evidence(ui, &unlock.evidence);
        let target = PlanTarget::Unlock {
            pci: card.pci.clone(),
            id: unlock.id,
        };
        let worked = matches!(unlock.state, State::Reported | State::Measured { .. });
        opened = buttons(ui, report, target, worked);
    });
    opened
}

fn card_block(ui: &mut Ui, report: &Report, item: &Card) -> Option<View> {
    let mut opened = None;
    card(ui, |ui| {
        ui.heading(wording::card(item));
        let mut facts = vec![format!("PCI {}", item.pci)];
        if let Some(chip) = &item.chip {
            facts.push(format!("Chip {chip}"));
        }
        facts.push(format!("Generation {}", de(&item.generation)));
        if item.mobile {
            facts.push("Laptop-Karte".into());
        }
        if item.boot_display {
            facts.push("zeigt das Startbild".into());
        }
        ui.label(facts.join("  ·  "));
        ui.label(format!(
            "Treiber: {}  ·  Version {}",
            de(&item.driver),
            item.driver_version.as_deref().unwrap_or("unbekannt")
        ));
        let size = |v: Option<u64>| v.map_or("unbekannt".into(), wording::bytes);
        let mut window = format!("Speicherfenster BAR1: {}", size(item.bar1_bytes));
        if let Some(max) = item.bar1_max_bytes
            && item.bar1_bytes.is_none_or(|now| now < max)
        {
            window += &format!(" (möglich bis {})", wording::bytes(max));
        }
        ui.label(format!(
            "{window}  ·  Grafikspeicher {}",
            size(item.vram_bytes)
        ));
        let (missing, usable): (Vec<_>, Vec<_>) = item
            .unlocks
            .iter()
            .partition(|u| matches!(u.availability, Availability::No { .. }));
        for unlock in usable {
            ui.push_id(unlock.id as usize, |ui| {
                if let Some(view) = unlock_block(ui, report, item, unlock) {
                    opened = Some(view);
                }
            });
        }
        for unlock in missing {
            ui.horizontal_wrapped(|ui| {
                ui.label(de(&unlock.id));
                ui.weak(format!("· {}", de(&unlock.availability)));
            });
        }
    });
    opened
}

fn pairs_block(ui: &mut Ui, report: &Report) -> Option<View> {
    let mut opened = None;
    card(ui, |ui| {
        ui.heading("Kartenpaare · P2P");
        let (brings, not) = wording::about(UnlockId::NvdriverP2p, Generation::Other);
        ui.label(brings);
        ui.weak(not);
        for (at, pair) in report.pairs.iter().enumerate() {
            ui.push_id(at, |ui| {
                panel(ui, |ui| {
                    ui.strong(format!(
                        "{}  und  {}",
                        name_of(report, &pair.a),
                        name_of(report, &pair.b)
                    ));
                    let closed = !pair.routes.is_empty()
                        && pair
                            .routes
                            .iter()
                            .all(|r| matches!(r.availability, Availability::No { .. }));
                    let offered = !matches!(
                        pair.state,
                        P2pState::NotOffered { .. } | P2pState::Unknown { .. }
                    );
                    if !closed || offered {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Zustand:");
                            let color = match pair.state {
                                P2pState::DataMismatch => RED,
                                P2pState::Verified { .. } => GREEN,
                                P2pState::OfferedUnverified | P2pState::Unknown { .. } => AMBER,
                                P2pState::NotOffered { .. } => ui.visuals().text_color(),
                            };
                            ui.colored_label(color, de(&pair.state));
                        });
                    }
                    for route in &pair.routes {
                        let asked = if route.requested {
                            " · angefordert, Wirkung nicht belegt"
                        } else {
                            ""
                        };
                        ui.weak(format!(
                            "Weg: {} · {}{asked}",
                            de(&route.id),
                            de(&route.availability)
                        ));
                        if route.availability.is_yes() {
                            hurdles(ui, &route.hurdles, None);
                        }
                    }
                    if !closed || offered {
                        evidence(ui, &pair.evidence);
                    }
                    let target = PlanTarget::P2p {
                        a: pair.a.clone(),
                        b: pair.b.clone(),
                    };
                    if let Some(view) = buttons(ui, report, target, false) {
                        opened = Some(view);
                    }
                });
            });
        }
    });
    opened
}

fn driver_block(ui: &mut Ui, report: &Report) {
    card(ui, |ui| {
        ui.heading("Treiber");
        let mut groups: Vec<(String, usize)> = Vec::new();
        for item in report.cards.iter().filter(|c| is_nvidia(c)) {
            let version = item.driver_version.as_deref().unwrap_or("");
            let text = format!("{} {version}", de(&item.driver));
            match groups.iter_mut().find(|g| g.0 == text) {
                Some(group) => group.1 += 1,
                None => groups.push((text, 1)),
            }
        }
        for (driver, count) in groups {
            let cards = if count == 1 { "Karte" } else { "Karten" };
            ui.label(format!("{}  ·  {count} {cards}", driver.trim()));
        }
        let bound = report
            .cards
            .iter()
            .filter(|c| c.driver == DriverKind::Nvdriver)
            .count();
        let loaded = report
            .host
            .modules
            .iter()
            .any(|m| m.name == "nvidia_rs" && m.loaded);
        ui.label(match (bound, loaded) {
            (0, false) => "Community-Treiber nvdriver: nicht geladen".into(),
            (0, true) => "Community-Treiber nvdriver: geladen, steuert aber keine Karte".into(),
            (1, _) => "Community-Treiber nvdriver: steuert 1 Karte".into(),
            (n, _) => format!("Community-Treiber nvdriver: steuert {n} Karten"),
        });
        let host = &report.host;
        for entry in &host.invalid_targets {
            ui.colored_label(
                AMBER,
                de(&Hurdle::InvalidTarget {
                    entry: entry.entry.clone(),
                }),
            );
        }
        if host.kernel_log != LogAccess::Readable {
            ui.colored_label(AMBER, de(&Hurdle::LogUnreadable));
            ui.weak("Ohne das Protokoll bleibt offen, ob ein Unlock geklappt hat.");
        }
        ui.weak(format!(
            "Kernel {}  ·  Secure Boot {}  ·  IOMMU {}  ·  Kernel-Protokoll {}",
            host.kernel,
            de(&host.secure_boot),
            de(&host.iommu),
            de(&host.kernel_log)
        ));
    });
}

fn without_nvidia(ui: &mut Ui, report: &Report) {
    card(ui, |ui| {
        ui.heading("Keine NVIDIA-Karte gefunden");
        ui.label("Die Freischaltungen auf dieser Seite gibt es nur für NVIDIA-Karten. Auf diesem Rechner ist hier nichts einzurichten und nichts falsch. Alle anderen Seiten funktionieren wie gewohnt.");
        for item in &report.cards {
            ui.label(format!(
                "Gefunden: {} · {} · {}",
                wording::card(item),
                item.pci,
                de(&item.driver)
            ));
        }
        ui.weak("Ist doch eine NVIDIA-Karte eingebaut? Dann sieht das System sie nicht. Mögliche Gründe sind eine virtuelle Maschine, ein Container oder eine im BIOS/UEFI abgeschaltete Karte.");
    });
}

/// One step with its command, the way the script runs it.
fn steps(ui: &mut Ui, list: &[Step]) {
    for (at, step) in list.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{}.", at + 1));
            ui.label(de(step));
            if step.reboot && !step.manual {
                ui.weak("· macht das Skript nicht selbst");
            } else if step.manual {
                ui.weak("· von Hand");
            }
        });
        let Some(text) = render_command(step) else {
            continue;
        };
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .corner_radius(5)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(text).monospace().size(12.5)).wrap());
            });
    }
}

enum Act {
    Copy(String),
    Save(&'static str, String),
    /// File name, script and what to check afterwards.
    Run(&'static str, String, Option<Pending>),
}

impl View {
    /// Returns what to do and whether to stay on this page.
    fn show(
        &mut self,
        ui: &mut Ui,
        report: &Report,
        source_dir: &mut String,
        busy: bool,
    ) -> (Option<Act>, bool) {
        let mut stay = true;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Zurück zur Übersicht").clicked() {
                stay = false;
            }
            ui.weak("Die App führt nichts davon selbst aus.");
        });
        ui.heading(if self.enable {
            "Einrichten"
        } else {
            "Zurücknehmen"
        });
        ui.label(&self.title);
        let module = matches!(
            self.target,
            PlanTarget::Unlock {
                id: UnlockId::GpuUnlock | UnlockId::TuringUnlock,
                ..
            }
        );
        // With nothing entered any more, the packages are all that can go.
        let choice = self.enable || setup::disable(report, &self.target, false).is_ok();
        if module && choice {
            card(ui, |ui| self.options(ui));
        }
        let plan = if self.enable {
            setup::enable(report, &self.target, module && self.trial, source_dir)
        } else {
            setup::disable(report, &self.target, self.remove_packages)
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => {
                card(ui, |ui| {
                    ui.strong("Dafür gibt es keinen Plan");
                    ui.label(de(&error));
                    if error == PlanError::BadSourceDir {
                        ui.monospace(source_dir.as_str());
                        if ui.button("Anderen Ordner wählen").clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            *source_dir = dir.to_string_lossy().into_owned();
                        }
                    }
                });
                return (None, stay);
            }
        };
        (self.plan(ui, report, plan, module, busy), stay)
    }

    fn options(&mut self, ui: &mut Ui) {
        outline_choices(ui);
        if self.enable {
            ui.radio_value(&mut self.trial, true, "Probelauf (empfohlen)");
            ui.label("Der Unlock gilt nur für einen einzigen Start. Du trägst die Option einmal von Hand im Startmenü ein, und nach dem nächsten Neustart ist sie wieder weg.");
            ui.weak("Das Modul bleibt dabei installiert. Es tut ohne die Option nichts.");
            ui.radio_value(&mut self.trial, false, "Dauerhaft einrichten");
            ui.label("Der Unlock gilt ab dem nächsten Neustart bei jedem Start. Sinnvoll erst nach einem gelungenen Probelauf.");
        } else {
            ui.checkbox(
                &mut self.remove_packages,
                "Auch die Pakete des Projekts entfernen",
            );
            ui.weak("Sie bleiben erhalten, solange noch eine andere Karte eingetragen ist.");
        }
    }

    fn plan(
        &mut self,
        ui: &mut Ui,
        report: &Report,
        plan: Plan,
        module: bool,
        busy: bool,
    ) -> Option<Act> {
        let mut act = None;
        if !plan.hurdles.is_empty() {
            card(ui, |ui| {
                ui.heading("Hürden");
                ui.weak("Was dem Unlock im Weg steht. Einen Teil davon erledigen die Schritte unten, den Rest musst du vorher selbst klären.");
                let id = match &self.target {
                    PlanTarget::Unlock { id, .. } => Some(*id),
                    PlanTarget::P2p { .. } => None,
                };
                hurdles(ui, &plan.hurdles, id);
            });
        }
        card(ui, |ui| {
            ui.heading("Risiken");
            if plan.cautions.is_empty() {
                ui.label("Dem Projekt sind hierzu keine einzelnen Berichte bekannt. Das heißt nicht, dass es gefahrlos ist.");
            }
            for caution in &plan.cautions {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(RED, "•");
                    ui.label(de(&caution.kind));
                    link(ui, "Quelle", &caution.url);
                });
            }
            ui.add_space(4.);
            ui.strong("Wie gut ist das belegt?");
            ui.colored_label(AMBER, de(&plan.proof));
            for url in &plan.links {
                link(ui, url, url);
            }
        });
        let (apply, phase_name) = if self.enable {
            ("einrichten.sh", "Einrichtung")
        } else {
            ("zuruecknehmen.sh", "Rücknahme")
        };
        card(ui, |ui| {
            ui.heading("Schritte");
            if !plan.targets.is_empty() {
                ui.label(format!(
                    "Danach eingetragene Karten: {}",
                    plan.targets.join(", ")
                ));
            }
            if !plan.dropped_targets.is_empty() {
                ui.colored_label(
                    AMBER,
                    format!(
                        "Wirkungslose Einträge, die wegfallen: {}",
                        plan.dropped_targets.join(", ")
                    ),
                );
            }
            steps(ui, &plan.steps);
        });
        card(ui, |ui| {
            ui.heading("Ausführen");
            ui.label("Das Skript läuft in deinem Terminal, hält bei jedem Handgriff an und fragt selbst nach dem Passwort. Den Neustart machst du selbst.");
            let mut read = self.confirmed.as_ref() == Some(&plan);
            let changed = ui
                .scope(|ui| {
                    outline_choices(ui);
                    let text = "Ich habe die Risiken gelesen und will es trotzdem machen";
                    ui.checkbox(&mut read, text).changed()
                })
                .inner;
            if changed {
                self.confirmed = read.then(|| plan.clone());
            }
            ui.horizontal_wrapped(|ui| {
                let script = || render_script(&plan, Phase::Apply, Lang::De);
                if ui
                    .add_enabled(read && !busy, egui::Button::new("Im Terminal öffnen"))
                    .on_disabled_hover_text("Erst die Risiken lesen und bestätigen")
                    .clicked()
                {
                    let pending = Pending {
                        title: format!("{phase_name} · {}", self.title),
                        target: self.target.clone(),
                        trial: self.enable && module && self.trial,
                        boot_id: report.host.boot_id.clone(),
                        verify: render_script(&plan, Phase::Verify, Lang::De),
                        undo: self
                            .enable
                            .then(|| render_script(&plan, Phase::Undo, Lang::De)),
                    };
                    act = Some(Act::Run(
                        apply.trim_end_matches(".sh"),
                        script(),
                        Some(pending),
                    ));
                }
                if ui.button("Skript kopieren").clicked() {
                    act = Some(Act::Copy(script()));
                }
                if ui.button("Skript speichern …").clicked() {
                    act = Some(Act::Save(apply, script()));
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        for (title, note, list, phase, file) in [
            (
                "Prüfung danach",
                "Nach dem Neustart. Diese Befehle lesen nur.",
                &plan.verify,
                Phase::Verify,
                "pruefen.sh",
            ),
            (
                "Rückweg",
                "Speichere dieses Skript vor dem Einrichten, am besten auch auf einem anderen Gerät.",
                &plan.undo,
                Phase::Undo,
                "rueckweg.sh",
            ),
        ] {
            card(ui, |ui| {
                ui.heading(title);
                if phase == Phase::Verify || self.enable {
                    ui.weak(note);
                } else {
                    ui.weak("Stellt den jetzigen Zustand wieder her.");
                }
                if list.is_empty() {
                    ui.label(
                        "Keine Schritte. Wer das Modul wieder braucht, richtet den Unlock neu ein.",
                    );
                    return;
                }
                steps(ui, list);
                ui.push_id(file, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let script = || render_script(&plan, phase, Lang::De);
                        if ui.button(format!("{title}: kopieren")).clicked() {
                            act = Some(Act::Copy(script()));
                        }
                        if ui.button(format!("{title}: speichern …")).clicked() {
                            act = Some(Act::Save(file, script()));
                        }
                    });
                });
            });
        }
        act
    }
}

fn pending_block(ui: &mut Ui, report: &Report, item: &Pending, busy: bool) -> (Option<Act>, bool) {
    let (mut act, mut done) = (None, false);
    egui::Frame::new()
        .fill(Color32::from_rgb(33, 46, 38))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("Einrichtung prüfen");
            ui.label(&item.title);
            ui.label(match item.restarted(report.host.boot_id.as_deref()) {
                Some(true) => "Der Rechner wurde seitdem neu gestartet. Sieh jetzt nach, ob es geklappt hat. Das Prüfskript liest nur.",
                Some(false) => "Das Skript wurde in diesem Systemstart geöffnet. Ob es durchgelaufen ist, steht im Terminal. Nach dem Neustart geht es hier mit der Prüfung weiter.",
                None => "Nach dem Neustart hier prüfen, ob es geklappt hat. Das Prüfskript liest nur.",
            });
            if let Some(state) = state_of(report, &item.target) {
                ui.label(format!("Zustand laut letzter Suche: {state}"));
            }
            if item.trial {
                ui.weak("Es war ein Probelauf. Er endet mit dem nächsten Neustart, das Modul bleibt installiert. Entfernen lässt es sich danach über „Zurücknehmen …“.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Prüfung im Terminal öffnen"))
                    .clicked()
                {
                    act = Some(Act::Run("pruefen", item.verify.clone(), None));
                }
                if ui.button("Prüfskript kopieren").clicked() {
                    act = Some(Act::Copy(item.verify.clone()));
                }
                if let Some(undo) = &item.undo
                    && ui.button("Rückweg kopieren").clicked()
                {
                    act = Some(Act::Copy(undo.clone()));
                }
                done |= ui.button("Geprüft, abschließen").clicked();
                done |= ui.button("Hinweis verwerfen").clicked();
            });
        });
    (act, done)
}

impl Manager {
    pub(super) fn unlocks_page(&mut self, ui: &mut Ui) {
        let Some(system) = &self.system else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Karten, Treiber und Kernel-Protokoll werden gelesen …");
            });
            return;
        };
        let Some(report) = system.report.clone() else {
            ui.label("Keine Angaben zur Grafik vorhanden.");
            return;
        };
        let busy = self.unlocks.busy;
        if let Some(mut view) = self.unlocks.view.take() {
            let (act, stay) = view.show(ui, &report, &mut self.unlocks.source_dir, busy);
            if stay {
                self.unlocks.view = Some(view);
            }
            self.act(ui, act);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Erneut prüfen").clicked() {
                self.system = None;
                self.work(ui, || Event::System(system::detect()));
            }
            ui.weak(format!("Stand {}", wording::time(report.taken_at)));
        });
        ui.label("Hier steht je Karte, welche Freischaltungen es gibt und was davon belegt ist. „Angefordert“ heißt nur, dass eine Einstellung gesetzt ist. „Gemeldet“ heißt, dass Kernel oder Treiber Erfolg melden. Ob es schneller ist, zeigt erst eine Messung.");
        if let Some(u) = &self.unlocks.unusable
            && let Some(result) = u.show(ui, "Um wieder Prüfungen zu merken,")
        {
            let moved = result.is_ok();
            self.message = result.unwrap_or_else(|e| e);
            if moved {
                self.unlocks.unusable = None;
                // Scripts may have been started in the meantime.
                if !self.unlocks.pending.is_empty() {
                    self.save_pending()
                }
            }
        }
        let mut act = None;
        let mut closed = None;
        for (at, item) in self.unlocks.pending.iter().enumerate() {
            ui.push_id(("pending", at), |ui| {
                let (wish, done) = pending_block(ui, &report, item, busy);
                act = act.take().or(wish);
                if done {
                    closed = Some(at);
                }
            });
        }
        if let Some(at) = closed {
            self.unlocks.pending.remove(at);
            self.save_pending();
        }
        self.act(ui, act);
        if !report.cards.iter().any(is_nvidia) {
            without_nvidia(ui, &report);
            return;
        }
        driver_block(ui, &report);
        let mut opened = None;
        for item in report.cards.iter().filter(|c| is_nvidia(c)) {
            ui.push_id(&item.pci, |ui| {
                if let Some(view) = card_block(ui, &report, item) {
                    opened = Some(view);
                }
            });
        }
        if report.cards.iter().filter(|c| is_nvidia(c)).count() > 1
            && let Some(view) = pairs_block(ui, &report)
        {
            opened = Some(view);
        }
        if opened.is_some() {
            self.unlocks.view = opened;
            self.unlocks.opened += 1;
        }
    }

    fn save_pending(&mut self) {
        if let Err(e) = setup::save_pending(&self.root, &self.unlocks.pending) {
            self.message = format!("Offene Prüfung nicht gespeichert: {e:#}");
            let list = setup::load_pending(&self.root);
            self.unlocks.unusable = Unusable::split(setup::pending_file(&self.root), list).1;
        }
    }

    fn act(&mut self, ui: &Ui, act: Option<Act>) {
        match act {
            None => {}
            Some(Act::Copy(text)) => {
                ui.ctx().copy_text(text);
                self.message = "Skript kopiert".into();
            }
            Some(Act::Save(name, text)) => {
                if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
                    self.message = match std::fs::write(&path, text) {
                        Ok(()) => format!(
                            "Gespeichert. Starten mit: sh {}",
                            quote(&path.to_string_lossy())
                        ),
                        Err(e) => format!("Nicht gespeichert: {e}"),
                    };
                }
            }
            Some(Act::Run(name, script, pending)) => {
                self.unlocks.busy = true;
                let (dir, path) = (setup::dir(&self.root), self.unlocks.path.clone());
                self.work(ui, move || {
                    let result =
                        terminal::open(&dir, name, &script, &path).map_err(|e| format!("{e:#}"));
                    Event::Terminal(result, pending.map(Box::new))
                });
            }
        }
    }

    pub(super) fn launched(
        &mut self,
        result: Result<String, String>,
        pending: Option<Box<Pending>>,
    ) {
        self.unlocks.busy = false;
        match result {
            Ok(terminal) => {
                self.message = format!("Skript in {terminal} geöffnet");
                if let Some(pending) = pending {
                    self.unlocks.pending.retain(|p| p.target != pending.target);
                    self.unlocks.pending.push(*pending);
                    self.unlocks.view = None;
                    self.unlocks.started += 1;
                    self.save_pending();
                }
            }
            Err(e) => self.message = e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::machine::*;
    use crate::terminal::tests::{stand_in, wait_for};
    use egui::{Event as Input, Modifiers, PointerButton, Pos2, Rect, Shape, epaint::ClippedShape};

    struct Page {
        ctx: egui::Context,
        app: Manager,
        root: tempfile::TempDir,
        texts: Vec<(String, Rect)>,
        copied: Vec<String>,
    }

    impl Page {
        fn new(machine: &Machine) -> Self {
            let root = tempfile::tempdir().unwrap();
            let mut app = Manager::new(root.path().join("dlss-manager"));
            app.page = 7;
            app.unlocks.path = root.path().join("bin").into();
            let mut page = Self {
                ctx: egui::Context::default(),
                app,
                root,
                texts: vec![],
                copied: vec![],
            };
            page.show(machine);
            page
        }
        fn show(&mut self, machine: &Machine) {
            self.app.system = Some(System {
                report: Some(Box::new(machine.scan())),
                ..Default::default()
            });
            self.draw(vec![]);
            self.draw(vec![]);
        }
        /// High enough that nothing is scrolled out of view.
        fn draw(&mut self, events: Vec<Input>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1190., 9000.))),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| self.app.draw(ui));
            output.textures_delta.clear();
            for command in output.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    self.copied.push(text);
                }
            }
            self.texts.clear();
            for ClippedShape { shape, .. } in output.shapes {
                collect(shape, &mut self.texts);
            }
        }
        fn text(&self) -> String {
            let texts: Vec<_> = self.texts.iter().map(|t| t.0.as_str()).collect();
            texts.join("\n")
        }
        fn count(&self, text: &str) -> usize {
            self.texts.iter().filter(|t| t.0 == text).count()
        }
        fn click(&mut self, text: &str, at: usize) {
            let found: Vec<_> = self.texts.iter().filter(|t| t.0 == text).collect();
            let pos = found
                .get(at)
                .unwrap_or_else(|| panic!("„{text}“ fehlt in:\n{}", self.text()))
                .1
                .center();
            self.draw(vec![Input::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.draw(vec![Input::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.draw(vec![Input::PointerGone]);
        }
    }

    fn collect(shape: Shape, texts: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Vec(list) => list.into_iter().for_each(|s| collect(s, texts)),
            Shape::Text(text) => {
                texts.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
            }
            _ => {}
        }
    }

    fn unlocked() -> Machine {
        let mut m = Machine::example();
        m.load("gpu_unlock", AMPERE);
        m.log(&["pci 0000:03:00.0: gpu_unlock: unlocked"]);
        m
    }

    #[test]
    fn example_machine_shows_cards_unlocks_and_pairs() {
        let page = Page::new(&Machine::example());
        let text = page.text();
        assert_eq!(page.count("NVIDIA GeForce RTX 5060 Ti"), 2);
        assert_eq!(page.count("NVIDIA GeForce RTX 3060 Ti"), 1);
        assert!(text.contains("Chip GB206") && text.contains("Generation Ampere"));
        assert!(text.contains("Speicherfenster BAR1: 256 MiB (möglich bis 8,0 GiB)"));
        assert!(text.contains("NVIDIA, offene Kernelmodule 610.43.02  ·  3 Karten"));
        assert!(text.contains("nvdriver: nicht geladen"));
        assert!(text.contains("Kein Gewinn in Spielen. Bei GGUF-Modellen in Q4"));
        // The two Blackwell cards show the reason and nothing else.
        assert_eq!(
            text.matches("nicht verfügbar: Diese Kartengeneration wird nicht unterstützt.")
                .count(),
            2
        );
        assert_eq!(page.count("Tensor-Durchsatz (gpu-unlock)"), 3);
        assert_eq!(page.count("nicht vorhanden"), 1);
        assert_eq!(page.count("Zurücknehmen …"), 0);
        // The same size reads the same in every line.
        assert!(text.contains("BAR1 ist mit 256 MiB kleiner als der Grafikspeicher mit 8,0 GiB"));
        assert!(!text.contains("0,2 GiB") && !text.contains("0.2 GiB"));
        assert!(text.contains("Kartenpaare · P2P"));
        assert!(text.contains("GNS: Karte nicht unterstützt"));
        assert!(!text.to_lowercase().contains("aktiv"), "{text}");
    }

    #[test]
    fn pairs_need_two_nvidia_cards() {
        let mut m = Machine::new();
        m.write("proc/driver/nvidia/version", OPEN);
        m.card(AMPERE, 0x2489, "nvidia");
        m.device("0000:00:02.0", 0x8086, 0x4680, "i915");
        m.sources.smi_query = None;
        let page = Page::new(&m);
        assert!(!page.text().contains("Kartenpaare"));
        assert!(page.text().contains("Chip GA104"));
    }

    #[test]
    fn machine_without_nvidia_card_gets_an_explanation() {
        let m = Machine::new();
        m.device("0000:00:02.0", 0x1002, 0x744c, "amdgpu");
        let page = Page::new(&m);
        let text = page.text();
        assert!(text.contains("Keine NVIDIA-Karte gefunden"));
        assert!(text.contains("Gefunden: AMD-Grafik"));
        assert!(!text.contains("Einrichten …") && !text.contains("Kartenpaare"));
    }

    #[test]
    fn reported_unlock_is_not_called_active() {
        let page = Page::new(&unlocked());
        let text = page.text();
        assert!(text.contains("von Kernel oder Treiber gemeldet, Wirkung nicht gemessen"));
        assert!(text.contains("Kernel-Protokoll · 01.01.1970"));
        assert!(text.contains("pci 0000:03:00.0: gpu_unlock: unlocked"));
        assert!(!text.to_lowercase().contains("aktiv"), "{text}");
    }

    #[test]
    fn failed_unlock_and_unreadable_log() {
        let mut m = unlocked();
        m.log(&["pci 0000:03:00.0: gpu_unlock: unlock failed (-5)"]);
        let text = Page::new(&m).text();
        assert!(text.contains("fehlgeschlagen"), "{text}");
        assert!(text.contains("Zurücknehmen …"));

        let mut m = unlocked();
        m.sources.kernel_log = Some(String::new());
        let text = Page::new(&m).text();
        assert!(text.contains("unbekannt: Das Kernel-Protokoll ist nicht lesbar."));
        assert!(text.contains("Gruppen systemd-journal oder adm"));
        assert!(text.contains("Kernel-Protokoll keine Leseberechtigung"));
    }

    #[test]
    fn nvdriver_is_named_with_its_switches() {
        let m = Machine::new();
        m.write("proc/driver/nvidia/version", OPEN);
        m.write("sys/module/nvidia_rs/version", "0.5.0");
        m.write("sys/module/nvidia_rs/parameters/unlock_nvenc_sessions", "1");
        m.card(AMPERE, 0x2489, "nvidia_rs");
        let page = Page::new(&m);
        let text = page.text();
        assert!(text.contains("nvdriver: steuert 1 Karte"));
        assert!(text.contains("Treiber: nvdriver (Community-Treiber)"));
        assert!(text.contains("NVENC-Sitzungen (nvdriver)"));
        assert!(text.contains("angefordert, Wirkung nicht belegt"));
        assert!(!text.to_lowercase().contains("aktiv"), "{text}");
    }

    #[test]
    fn plan_starts_in_a_terminal_only_after_confirming_the_risks() {
        let m = Machine::example();
        let mut page = Page::new(&m);
        let bin = page.root.path().join("bin");
        stand_in(&bin, "xterm", 1);
        // First button belongs to the tensor unlock of the only eligible card.
        page.click("Einrichten …", 0);
        let text = page.text();
        for part in [
            "Probelauf (empfohlen)",
            "Der Unlock gilt nur für einen einzigen Start.",
            "Risiken",
            "noch nie ausprobiert",
            "Pakete bauen und installieren",
            "Prüfung danach",
            "Rückweg",
            "make install-deb",
        ] {
            assert!(text.contains(part), "{part} fehlt:\n{text}");
        }
        assert!(text.contains("Neu starten, im Startmenü"), "trial first");
        assert!(!text.contains("update-grub"));

        page.click("Im Terminal öffnen", 0);
        assert!(!page.app.unlocks.busy, "disabled without confirmation");
        let confirm = "Ich habe die Risiken gelesen und will es trotzdem machen";
        page.click(confirm, 0);
        // Another plan has to be confirmed again.
        page.click("Dauerhaft einrichten", 0);
        assert!(page.text().contains("update-grub"));
        page.click("Im Terminal öffnen", 0);
        assert!(!page.app.unlocks.busy);

        page.click("Probelauf (empfohlen)", 0);
        page.click("Skript kopieren", 0);
        let script = page.copied.pop().unwrap();
        assert!(script.starts_with("#!/bin/sh") && script.contains("read -r _"));

        // From here on a harmless script stands in for the real one.
        assert!(page.app.unlocks.pending.is_empty());
        let pending = Pending {
            title: "Einrichtung · Test".into(),
            target: PlanTarget::Unlock {
                pci: AMPERE.into(),
                id: UnlockId::GpuUnlock,
            },
            trial: true,
            boot_id: Some(BOOT.into()),
            verify: "echo geprüft".into(),
            undo: Some("echo zurück".into()),
        };
        let ctx = page.ctx.clone();
        let mut run = Some(Act::Run("einrichten", "echo harmlos".into(), Some(pending)));
        ctx.run_ui(Default::default(), |ui| page.app.act(ui, run.take()))
            .textures_delta
            .clear();
        assert!(page.app.unlocks.busy);
        assert!(wait_for(&bin.join("xterm.out")).contains("harmlos"));
        for _ in 0..200 {
            page.draw(vec![]);
            if !page.app.unlocks.busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        page.draw(vec![]);
        let text = page.text();
        assert!(text.contains("Skript in xterm geöffnet"), "{text}");
        assert!(text.contains("Einrichtung prüfen"));
        assert!(text.contains("in diesem Systemstart geöffnet"));
        page.app.page = 0;
        page.draw(vec![]);
        page.draw(vec![]);
        assert!(page.text().contains("Unlocks · Einrichtung prüfen"));

        // The next start of the program after a reboot.
        let mut app = Manager::new(page.root.path().join("dlss-manager"));
        app.page = 7;
        page.app = app;
        m.write(
            "proc/sys/kernel/random/boot_id",
            "11111111-ae98-4227-8596-b36dfc8444cd",
        );
        page.show(&m);
        assert!(page.text().contains("wurde seitdem neu gestartet"));
        page.click("Prüfskript kopieren", 0);
        assert_eq!(page.copied, ["echo geprüft"]);
        page.click("Geprüft, abschließen", 0);
        assert!(!page.text().contains("Einrichtung prüfen"));
        assert!(setup::load_pending(&page.app.root).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_list_of_checks_is_kept_and_new_checks_are_not_lost() {
        let mut page = Page::new(&Machine::example());
        let file = setup::pending_file(&page.app.root);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"[{").unwrap();
        let pending = Pending {
            title: "Einrichtung · Test".into(),
            target: PlanTarget::Unlock {
                pci: AMPERE.into(),
                id: UnlockId::GpuUnlock,
            },
            trial: true,
            boot_id: Some(BOOT.into()),
            verify: "echo geprüft".into(),
            undo: Some("echo zurück".into()),
        };
        let opened = Ok("xterm".into());
        page.app.launched(opened, Some(Box::new(pending.clone())));
        assert!(page.app.message.contains("nicht gespeichert"));
        assert_eq!(std::fs::read(&file).unwrap(), b"[{");
        page.draw(vec![]);
        page.draw(vec![]);
        assert!(page.text().contains(file.to_str().unwrap()));
        page.click("Datei beiseitelegen und neu beginnen", 0);
        assert_eq!(setup::load_pending(&page.app.root).unwrap(), [pending]);
        let mut files = crate::library::entries(file.parent().unwrap());
        let kept = files.find(|p| p.extension() == Some("bad".as_ref()));
        assert_eq!(std::fs::read(kept.unwrap()).unwrap(), b"[{");
    }

    #[test]
    fn a_plan_opens_at_its_top_and_the_list_keeps_its_place() {
        let mut page = Page::new(&Machine::example());
        let list = page.app.unlocks.scroll_id();
        page.click("Einrichten …", 0);
        let plan = page.app.unlocks.scroll_id();
        assert_ne!(plan, list);
        page.click("Zurück zur Übersicht", 0);
        assert_eq!(page.app.unlocks.scroll_id(), list);
        page.click("Einrichten …", 1);
        assert_ne!(page.app.unlocks.scroll_id(), plan);
    }

    #[test]
    fn take_back_offers_to_remove_the_packages() {
        let m = unlocked();
        m.write(
            &format!("lib/modules/{KERNEL}/updates/dkms/gpu_unlock.ko"),
            "",
        );
        let mut page = Page::new(&m);
        page.click("Zurücknehmen …", 0);
        assert!(page.text().contains("dpkg --remove gpu-unlock-dkms"));
        page.click("Auch die Pakete des Projekts entfernen", 0);
        assert!(!page.text().contains("dpkg --remove"));
        page.click("Zurück zur Übersicht", 0);
        assert!(page.text().contains("Kartenpaare · P2P"));
    }

    #[test]
    fn finished_trial_and_p2p_checks() {
        let m = Machine::example();
        m.write(
            &format!("lib/modules/{KERNEL}/updates/dkms/gpu_unlock.ko"),
            "",
        );
        let mut page = Page::new(&m);
        page.click("Zurücknehmen …", 0);
        let text = page.text();
        assert!(text.contains("sudo dpkg --remove gpu-unlock-dkms"));
        assert!(!text.contains("Auch die Pakete"), "no choice left");
        assert!(text.contains("richtet den Unlock neu ein"));
        page.click("Zurück zur Übersicht", 0);
        // Tensor unlock and Resizable BAR of the 3060 Ti come first.
        page.click("Einrichten …", 2);
        let text = page.text();
        assert!(text.contains("für Lesezugriffe") && text.contains("für Schreibzugriffe"));
    }

    #[test]
    fn every_plan_can_be_opened() {
        for m in [Machine::example(), unlocked()] {
            let report = m.scan();
            let mut targets: Vec<_> = report
                .pairs
                .iter()
                .map(|p| PlanTarget::P2p {
                    a: p.a.clone(),
                    b: p.b.clone(),
                })
                .collect();
            for card in &report.cards {
                targets.extend(card.unlocks.iter().map(|u| PlanTarget::Unlock {
                    pci: card.pci.clone(),
                    id: u.id,
                }));
            }
            let mut page = Page::new(&m);
            for target in targets {
                for enable in [true, false] {
                    page.app.unlocks.view = Some(View {
                        title: title_of(&report, &target),
                        target: target.clone(),
                        enable,
                        trial: true,
                        remove_packages: true,
                        confirmed: None,
                    });
                    page.draw(vec![]);
                    page.draw(vec![]);
                    let text = page.text();
                    let plan = text.contains("Prüfung danach") && text.contains("Rückweg");
                    assert!(plan || text.contains("keinen Plan"), "{text}");
                }
            }
        }
    }
}
