use super::*;
use crate::{
    activation::{self, Outlook, State},
    system::System,
};
use crate::{
    book::{self, Book},
    profile::{self, Profile},
};
use std::process::Command;

#[derive(Default)]
pub(super) struct Editor {
    book: Book,
    pub draft: Profile,
    pub name: String,
    pub ack: bool,
    /// What the confirmation was given for.
    confirmed: Vec<String>,
    broken: Option<String>,
}
impl Editor {
    pub fn load(&mut self, root: &std::path::Path, game: &Game) -> anyhow::Result<()> {
        *self = Self::default();
        let book = match Book::open(root, &game.root) {
            Ok(b) => b,
            Err(e) => {
                self.broken = Some(format!("{e:#}"));
                return Err(e);
            }
        };
        let first = book.profiles.first_key_value();
        if let Some((name, p)) = book.profiles.get_key_value(&book.selected).or(first) {
            self.name = name.clone();
            self.draft = p.clone();
        }
        self.book = book;
        Ok(())
    }
    /// Reads the file again without touching the draft.
    pub fn reload(&mut self, root: &std::path::Path) {
        if self.broken.is_none()
            && let Ok(book) = Book::open(root, &self.book.root)
        {
            self.book = book
        }
    }
    fn save(&mut self, data: &std::path::Path) -> anyhow::Result<()> {
        let name = self.name.trim();
        let known = self.book.profiles.get(name);
        match Book::save(data, &self.book.root, name, &self.draft, known) {
            Ok(book) => {
                self.name = name.to_owned();
                self.book = book;
                Ok(())
            }
            Err(e) => {
                self.reload(data);
                Err(e)
            }
        }
    }
}
fn choice(ui: &mut Ui, title: &str, idx: &mut usize, options: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        egui::ComboBox::from_id_salt(title)
            .width(212.)
            .selected_text(options[*idx])
            .show_ui(ui, |ui| {
                for (i, name) in options.iter().enumerate() {
                    ui.selectable_value(idx, i, *name);
                }
            });
    });
}
fn options(ui: &mut Ui, p: &mut Profile) {
    card(ui, |ui| {
        ui.strong("DLSS und Laufzeit");
        choice(ui, "Quelle", &mut p.runtime, &profile::RUNTIME);
        if p.runtime == 1 {
            ui.horizontal(|ui| {
                ui.label("Version · 1 für automatisch");
                ui.text_edit_singleline(&mut p.version);
            });
        }
        if p.runtime == 2 {
            ui.weak(
                "Erfordert NGX-Unterstützung des Proton-Builds. GE nennt Treiber R620 oder neuer.",
            );
        }
        choice(ui, "Super Resolution", &mut p.mode, &profile::MODES);
        choice(ui, "SR-Modell", &mut p.sr, &profile::SR);
        choice(ui, "Ray Reconstruction", &mut p.rr_mode, &profile::MODES);
        choice(ui, "RR-Modell", &mut p.rr, &profile::RR);
        if p.mode == 6 || p.rr_mode == 6 {
            ui.add(egui::Slider::new(&mut p.scale, 33..=100).text("Skalierung in %"));
        }
        ui.weak("RTX 20/30 · Zuerst K testen. M und L benötigen hier oft mehr Rechenzeit.");
    });
    card(ui, |ui| {
        ui.strong("Zwischenbilder und HDR");
        choice(ui, "Frame Generation", &mut p.fg, &profile::FG);
        if matches!(p.fg, 2 | 4 | 5) {
            let max = if p.fg == 4 { 4 } else { 6 };
            p.multiplier = p.multiplier.min(max);
            ui.add(egui::Slider::new(&mut p.multiplier, 2..=max).text("Faktor"));
        }
        match p.fg {
            2 => {
                choice(ui, "FG-Modell", &mut p.model, &profile::FM);
                ui.checkbox(&mut p.dynamic, "Dynamisches MFG · experimentell");
                if p.dynamic {
                    ui.add(egui::Slider::new(&mut p.target, 30..=500).text("Ziel-FPS"));
                }
                ui.weak("Erfordert Spielintegration. 2× ab RTX 40, höhere Faktoren auf RTX 50. Preset C und dynamisches MFG je Spiel prüfen.");
            }
            3 => {
                ui.weak("NVIDIA Vulkan-Layer ab RTX 40. Spielinternes FG deaktivieren.");
            }
            4 => {
                ui.weak(
                    "nv-vfg-vk · RTX, Vulkan 64 Bit. Zusätzliche Latenz um etwa ein Spielbild.",
                );
            }
            5 => {
                ui.weak("Erfordert eine separat konfigurierte lsfg-vk-Installation mit passendem Modell.");
            }
            6 | 7 => {
                choice(ui, "Installierte Proxy-DLL", &mut p.proxy, &profile::PROXY);
                ui.weak("Das Profil aktiviert den installierten Proxy. FG-Anbieter und Faktor im Mod-Menü einstellen.");
            }
            8 => {
                ui.weak("Benötigt das separat installierte dlssg-open mit passendem Proton und Ampere-GPU.");
            }
            9 => {
                ui.weak("Benötigt den SM86-Layer für den aktuellen NVIDIA-Treiber.");
            }
            _ => {}
        }
        choice(ui, "HDR", &mut p.hdr, &profile::HDR);
        if p.hdr == 2 {
            ui.add(egui::Slider::new(&mut p.nits, 100..=4000).text("Spitzenhelligkeit in Nits"));
            ui.add(egui::Slider::new(&mut p.saturation, -100..=100).text("Sättigung"));
            ui.weak("Nur für SDR-Inhalte. HDR-Ausgabe und nv-hdr-vk müssen verfügbar sein.");
        }
    });
    card(ui, |ui| {
        ui.strong("Proton und Werkzeuge");
        ui.horizontal_wrapped(|ui| {
            for (v, k) in [
                (&mut p.nvapi, "NVAPI anfordern"),
                (&mut p.hags, "Wine HAGS"),
                (&mut p.indicator, "DLSS-Indikator"),
                (&mut p.streamline, "Streamline-Override"),
                (&mut p.sl_upgrade, "GE Streamline-Upgrade"),
                (&mut p.reflex, "Vulkan Reflex-Layer"),
                (&mut p.wayland, "Wine Wayland"),
                (&mut p.gamemode, "GameMode"),
                (&mut p.gamescope, "Gamescope"),
                (&mut p.hud, "MangoHud"),
                (&mut p.log, "Proton-Log"),
            ] {
                ui.checkbox(v, k);
            }
        });
        ui.add(
            egui::Slider::new(&mut p.fps, 0..=500).text("FPS-Limit · 0 übernimmt Spielstandard"),
        );
        ui.collapsing("Experimentelle Grafikfunktionen",|ui|{
            ui.checkbox(&mut p.nr,"DLSS Neural Rendering und Streamline NR");
            ui.checkbox(&mut p.ser,"D3D12 Shader-Erweiterungen · SER");
            ui.checkbox(&mut p.nvk,"Mesa NVK · DLSS");
            if p.nvk{ui.checkbox(&mut p.nvk_compat,"Kompatible frühere GPU-Architekturen");}
            ui.weak("OMM erfordert VK_KHR_opacity_micromap, VKD3D-Proton 3.1 und Spielunterstützung. Sichtbare Erweiterungen stehen unter System.");
        });
    });
}
/// Reasons why requested options may stay without effect on this system.
fn doubts(p: &Profile, s: &System, inv: &Inventory) -> Vec<String> {
    let mut list = Vec::new();
    if p.proxy_mod() {
        let dll = format!("{}.dll", profile::PROXY[p.proxy]);
        if !inv.mods.contains(&dll) {
            list.push(format!(
                "{dll} wurde im Spielordner nicht gefunden. Der gewählte Mod ist vermutlich nicht installiert."
            ))
        }
    }
    let cards = s.rtx();
    if !cards.is_empty() {
        let need = match p.fg {
            2 if p.multiplier > 2 || p.dynamic => 50,
            2 | 3 => 40,
            _ => 0,
        };
        if !cards.iter().any(|g| *g >= need) {
            list.push(format!(
                "Für diesen Standardpfad ist mindestens RTX {need} vorgesehen."
            ))
        }
        if matches!(p.fg, 8 | 9) && !cards.contains(&30) {
            list.push("Keine passende Ampere-Karte nachgewiesen.".into())
        }
    }
    let layers = s.layers.join(" ").to_ascii_lowercase();
    for (on, key) in [
        (p.fg == 3, "nv_present"),
        (p.fg == 4, "vfg"),
        (p.fg == 5, "lsfg"),
        (p.fg == 9, "sm86"),
        (p.hdr == 2, "hdrvk"),
    ] {
        if on && !layers.contains(key) {
            list.push(format!("Kein passendes Layer-Manifest gefunden · {key}"))
        }
    }
    list
}
enum Request {
    Activate,
    Catalog,
    Backups,
}
impl Manager {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) {
        if self.game.is_none() {
            ui.label("Ein Profil speichert die Startoptionen und die gewünschte DLL-Auswahl pro Installation.");
            if ui.button("Spiel auswählen").clicked() {
                self.page = 1
            }
            return;
        }
        if self.versions.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Dateivorgang läuft …");
            });
        }
        let request = ui
            .add_enabled_ui(!self.versions.busy, |ui| self.profile_editor(ui))
            .inner;
        match request {
            Some(Request::Catalog) => self.page = 2,
            Some(Request::Backups) => self.page = 6,
            Some(Request::Activate) => {
                let root = self.game.as_ref().unwrap().root.clone();
                let e = &mut self.editor;
                e.name = e.name.trim().to_owned();
                let (name, draft) = (e.name.clone(), e.draft.clone());
                let known = e.book.profiles.get(&name).cloned();
                self.write_task(ui, move |data| {
                    activation::activate(data, &root, &name, &draft, known.as_ref())
                })
            }
            None => {}
        }
    }
    fn profile_editor(&mut self, ui: &mut Ui) -> Option<Request> {
        let g = self.game.as_ref()?;
        let editor = &mut self.editor;
        if let Some(reason) = &editor.broken {
            ui.colored_label(Color32::LIGHT_RED, reason);
            ui.label("Die Datei bleibt erhalten. Beim Neuanfang wird sie umbenannt und liegt weiter im Datenordner unter „profiles“. Bei einer Datei aus einer neueren Version hilft ein Update der App.");
            if ui.button("Datei beiseitelegen und neu beginnen").clicked() {
                self.message = match book::set_aside(&self.root, &g.root)
                    .and_then(|path| editor.load(&self.root, g).map(|_| path))
                {
                    Ok(path) => format!("Alte Profildatei: {}", path.display()),
                    Err(e) => format!("{e:#}"),
                };
                self.versions.set_picks(editor.draft.dlls.clone());
            }
            return None;
        }
        if !editor.book.notice.is_empty() {
            ui.colored_label(Color32::YELLOW, &editor.book.notice);
        }
        let active = &editor.book.selected;
        if editor.book.active.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(GREEN, format!("Aktiv · {active}"));
                if *active == editor.name && editor.book.active.as_ref() != Some(&editor.draft) {
                    ui.colored_label(Color32::YELLOW, "Änderungen noch nicht aktiviert");
                }
            });
        } else if editor.book.active_damaged.is_some() {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Das aktive Profil „{active}“ ist nicht lesbar. Ein anderes aktivieren."),
            );
        } else {
            ui.weak("Noch kein Profil aktiv");
        }
        let mut reset = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Bearbeiten");
            for (name, p) in &editor.book.profiles {
                if ui.selectable_label(editor.name == *name, name).clicked() {
                    editor.name = name.clone();
                    editor.draft = p.clone();
                    reset = true;
                }
            }
            if ui.button("JSON importieren").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Profil", &["json"])
                    .pick_file()
            {
                match Profile::import(&path) {
                    Ok(p) => {
                        editor.draft = p;
                        editor.name = "Import".into();
                        reset = true;
                        self.message = "Optionen importiert. Eigene Befehle und Dateipfade bleiben ausgeschlossen.".into()
                    }
                    Err(e) => self.message = format!("{e:#}"),
                }
            }
        });
        let mut drop = None;
        for (name, d) in &editor.book.damaged {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Color32::YELLOW,
                    format!("„{name}“ ist nicht nutzbar · {}", d.reason),
                );
                if ui
                    .button("Eintrag entfernen")
                    .on_hover_text("Eine Kopie der bisherigen Datei bleibt im Datenordner")
                    .clicked()
                {
                    drop = Some(name.clone())
                }
            });
        }
        if let Some(name) = drop {
            match Book::remove_damaged(&self.root, &g.root, &name) {
                Ok(book) => editor.book = book,
                Err(e) => self.message = format!("{e:#}"),
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Vorlagen");
            for (i, name) in profile::PRESETS.iter().enumerate() {
                if ui.button(*name).clicked() {
                    editor.draft = Profile::preset(i);
                    editor.name = name.to_string();
                    reset = true;
                }
            }
        });
        if reset {
            self.versions.set_picks(editor.draft.dlls.clone());
        }
        editor.draft.dlls = self.versions.pinned();
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut editor.name);
            if ui
                .button("Speichern")
                .on_hover_text(
                    "Merkt sich die Einstellungen. Spiel und aktives Profil bleiben, wie sie sind.",
                )
                .clicked()
            {
                self.message = match editor.save(&self.root) {
                    Ok(_) => "Profil gespeichert. Wirksam wird es mit „Aktivieren“.".into(),
                    Err(e) => format!("{e:#}"),
                }
            }
            if ui
                .button("Als globale Vorgabe")
                .on_hover_text("Für neue Spiele, ohne lokale DLL-Pfade")
                .clicked()
            {
                let mut p = editor.draft.clone();
                p.dlls.clear();
                self.message = match p
                    .plan()
                    .and_then(|_| storage::save(&self.root.join("global.json"), &p))
                {
                    Ok(_) => "Vorgabe für neue Spiele gespeichert".into(),
                    Err(e) => format!("{e:#}"),
                }
            }
        });
        let mut request = None;
        let pins = editor.draft.pins().count();
        if ui
            .link(match pins {
                0 => "DLLs · Original des Spiels · Im Katalog ändern".into(),
                n => format!("DLLs · {n} festgelegt, übrige Original · Im Katalog ändern"),
            })
            .clicked()
        {
            request = Some(Request::Catalog)
        }
        let p = &editor.draft;
        let Some(inv) = &self.inventory else {
            ui.spinner();
            return request;
        };
        let outlook = activation::outlook(
            p,
            &State {
                root: &g.root,
                inventory: inv,
                installed: &self.versions.installed,
                catalog: &self.versions.all,
                history: &self.versions.history,
            },
            |tool| {
                self.system
                    .as_ref()
                    .is_none_or(|s| s.tools.iter().any(|t| t == tool))
            },
        );
        let doubts = self
            .system
            .as_ref()
            .map(|s| doubts(p, s, inv))
            .unwrap_or_default();
        let current = editor.book.active.as_ref() == Some(p)
            && editor.book.selected == editor.name
            && outlook.changes.is_empty();
        activation_card(
            ui,
            editor.name.trim(),
            (&mut editor.ack, &mut editor.confirmed),
            p,
            (&outlook, &doubts),
            current,
            &mut request,
        );
        if let Some(r) = &self.starts.0 {
            card(ui, |ui| {
                ui.strong("Letzter Start über den Profilstarter");
                start_report(ui, r);
            });
        }
        options(ui, &mut editor.draft);
        if let Ok(plan) = editor.draft.plan() {
            card(ui, |ui| {
                if let Err(e) = start_card(ui, g, &plan.preview(), current) {
                    self.message = format!("{e:#}")
                }
            });
        }
        request
    }
}
fn activation_card(
    ui: &mut Ui,
    name: &str,
    (ack, confirmed): (&mut bool, &mut Vec<String>),
    p: &Profile,
    (outlook, doubts): (&Outlook, &[String]),
    current: bool,
    request: &mut Option<Request>,
) {
    card(ui, |ui| {
        ui.strong("Aktivieren");
        if current {
            ui.colored_label(GREEN, "Dieses Profil ist aktiv und die DLLs passen.");
        } else if outlook.steps.is_empty() {
            ui.label("Übernimmt die Startoptionen. Die DLLs im Spiel passen bereits.");
        } else {
            ui.label(
                "Übernimmt die Startoptionen und tauscht diese Dateien, jeweils mit Sicherung:",
            );
            for step in &outlook.steps {
                ui.monospace(step);
            }
        }
        for hint in outlook.hints.iter().chain(doubts) {
            ui.colored_label(Color32::YELLOW, hint);
        }
        for blocker in &outlook.blockers {
            ui.colored_label(Color32::LIGHT_RED, blocker);
        }
        if !outlook.blockers.is_empty() {
            if ui.link("Sicherungen öffnen").clicked() {
                *request = Some(Request::Backups)
            }
            return;
        }
        if current {
            return;
        }
        let external = p.fg >= 3 || p.hdr == 2 || p.nvk || p.nr;
        // The confirmation belongs to exactly this profile and these files.
        let mut subject = outlook.steps.clone();
        subject.push(serde_json::to_string(p).unwrap_or_default());
        if *confirmed != subject {
            *ack = false;
            *confirmed = subject
        }
        if external || !outlook.steps.is_empty() {
            ui.checkbox(
                ack,
                if external {
                    "Spiel beendet, Offline-Titel ohne Anti-Cheat, externe Komponenten geprüft, kein zweites FG"
                } else {
                    "Spiel beendet, Offline-Titel ohne Anti-Cheat, Quelle der DLLs geprüft"
                },
            );
        } else {
            *ack = true
        }
        if name.is_empty() {
            ui.label("Zuerst oben einen Namen eintragen.");
        }
        if ui
            .add_enabled(*ack && !name.is_empty(), egui::Button::new("Aktivieren"))
            .clicked()
        {
            *request = Some(Request::Activate)
        }
    });
}
fn start_card(ui: &mut Ui, g: &Game, preview: &str, current: bool) -> anyhow::Result<()> {
    ui.strong("Spiel starten");
    ui.monospace(preview);
    ui.weak("Angeforderte Optionen. Wirkungsnachweis im Spiel mit Indikator oder Log.");
    if !current {
        ui.label("Zum Starten mit diesem Profil zuerst „Aktivieren“ wählen.");
        return Ok(());
    }
    if ui
        .button("Startoptionen kopieren")
        .on_hover_text("Feste Zeile ohne Prüfung der Dateien. Ein Profilwechsel ändert sie nicht.")
        .clicked()
    {
        ui.ctx().copy_text(preview.into())
    }
    if let Some(id) = g.steam {
        let exe = std::env::current_exe()?;
        let quoted = exe.to_string_lossy().replace('\'', "'\"'\"'");
        let cmd = format!("'{quoted}' --run {} %command%", profile::id(&g.root));
        ui.label("Einmal in Steam unter Eigenschaften → Startoptionen eintragen. Weitere Profilwechsel übernimmt der Starter.");
        ui.monospace(&cmd);
        if ui.button("Profilstarter kopieren").clicked() {
            ui.ctx().copy_text(cmd)
        }
        if ui
            .button("In Steam starten")
            .on_hover_text("Steam verwendet die dort gespeicherten Startoptionen")
            .clicked()
        {
            Command::new("steam")
                .args(["-applaunch", &id.to_string()])
                .spawn()
                .map_err(|e| anyhow::anyhow!("Steam ließ sich nicht starten ({e})"))?;
        }
        return Ok(());
    }
    ui.weak("Für andere Launcher die Startoptionen in deren Umgebung übernehmen. Direktstart verwendet bei EXE-Dateien umu-run.");
    if ui.button("Programm auswählen und starten …").clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_directory(&g.root)
            .pick_file()
            .and_then(|p| p.canonicalize().ok())
    {
        anyhow::ensure!(
            path.starts_with(&g.root),
            "Programm außerhalb des Spielordners"
        );
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg("--run")
            .arg(profile::id(&g.root))
            .current_dir(path.parent().unwrap());
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            cmd.arg("umu-run");
            if let Some(pref) = &g.prefix {
                cmd.env("WINEPREFIX", pref);
            }
        }
        cmd.arg(path).spawn()?;
    }
    Ok(())
}
