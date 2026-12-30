use super::*;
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
impl Manager {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) {
        let Some(g) = self.game.as_ref() else {
            ui.label("Ein Profil speichert die Startoptionen und die gewünschte DLL-Auswahl pro Installation.");
            if ui.button("Spiel auswählen").clicked() {
                self.page = 1
            }
            return;
        };
        let editor = &mut self.editor;
        if editor.broken.is_some() {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Gespeicherte Profile konnten nicht gelesen werden. Keine Änderungen möglich.",
            );
            return;
        }
        let mut reset = false;
        ui.horizontal_wrapped(|ui|{
            ui.label("Laden");
            for (name,p) in &editor.book.profiles{
                if ui.selectable_label(editor.name==*name,name).clicked(){editor.name=name.clone();editor.draft=p.clone();reset=true;}
            }
            if ui.button("JSON importieren").clicked()&&let Some(path)=rfd::FileDialog::new().add_filter("Profil",&["json"]).pick_file(){
                match Profile::import(&path){Ok(p)=>{editor.draft=p;editor.name="Import".into();reset=true;self.message="Optionen importiert. Eigene Befehle und Dateipfade bleiben ausgeschlossen.".into()},Err(e)=>self.message=e.to_string()}
            }
        });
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
            editor.ack = false
        }
        editor.draft.dlls = self.versions.pinned();
        let external =
            editor.draft.fg >= 3 || editor.draft.hdr == 2 || editor.draft.nvk || editor.draft.nr;
        if external {
            ui.checkbox(
                &mut editor.ack,
                "Offline-Spiel ohne Anti-Cheat, externe Komponenten geprüft, kein zweites FG",
            );
        }
        let can_save = (!external || editor.ack)
            && self
                .inventory
                .as_ref()
                .is_some_and(|i| !i.incomplete && i.protected.is_empty());
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut editor.name);
            if ui
                .add_enabled(can_save, egui::Button::new("Speichern und aktivieren"))
                .clicked()
            {
                self.message = match editor.save(&self.root).and_then(|_| {
                    editor.book = Book::set_active(
                        &self.root,
                        &editor.book.root,
                        &editor.name,
                        &editor.draft,
                    )?;
                    Ok(())
                }) {
                    Ok(_) => "Profil gespeichert".into(),
                    Err(e) => e.to_string(),
                }
            }
            if ui
                .add_enabled(can_save, egui::Button::new("Als globale Vorgabe"))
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
                    Err(e) => e.to_string(),
                }
            }
        });
        if ui
            .link(format!(
                "{} festgelegte DLLs · Im Katalog ändern und anwenden",
                editor.draft.dlls.len()
            ))
            .clicked()
        {
            self.page = 2
        }
        let prior = editor.draft.clone();
        options(ui, &mut editor.draft);
        if prior != editor.draft {
            editor.ack = false
        }
        let p = &editor.draft;
        let plan = match p.plan() {
            Ok(plan) => plan,
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, e.to_string());
                return;
            }
        };
        let Some(inv) = &self.inventory else {
            ui.spinner();
            return;
        };
        if inv.incomplete || !inv.protected.is_empty() {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Kein Profilstart bei Schutzmerkmalen oder unvollständiger Prüfung.",
            );
            return;
        }
        let mut missing = Vec::new();
        if let Some(s) = &self.system {
            for (on, cmd) in [
                (p.gamemode, "gamemoderun"),
                (p.gamescope, "gamescope"),
                (p.hud && !p.gamescope, "mangohud"),
                (p.hud && p.gamescope, "mangoapp"),
            ] {
                if on && !s.tools.iter().any(|t| t == cmd) {
                    missing.push(cmd.to_string());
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
                    ui.colored_label(
                        Color32::YELLOW,
                        format!("Für diesen Standardpfad ist mindestens RTX {need} vorgesehen."),
                    );
                }
                if matches!(p.fg, 8 | 9) && !cards.contains(&30) {
                    ui.colored_label(Color32::YELLOW, "Keine passende Ampere-Karte nachgewiesen.");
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
                    ui.colored_label(
                        Color32::YELLOW,
                        format!("Kein passendes Layer-Manifest gefunden · {key}"),
                    );
                }
            }
        }
        if matches!(p.fg, 6 | 7) {
            let dll = format!("{}.dll", profile::PROXY[p.proxy]);
            if !inv.mods.contains(&dll) {
                missing.push(dll)
            }
        }
        card(ui, |ui| {
            ui.strong("Startvorschau");
            ui.monospace(plan.preview());
            ui.weak("Angeforderte Optionen. Wirkungsnachweis im Spiel mit Indikator oder Log.");
            if !missing.is_empty() {
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!("Fehlt · {}", missing.join(", ")),
                );
                return;
            }
            if !can_save || prior != *p {
                ui.weak("Zum Übernehmen oben die Voraussetzungen bestätigen.");
                return;
            }
            if ui.button("Startoptionen kopieren").clicked() {
                ui.ctx().copy_text(plan.preview())
            }
            if !self.versions.matches() {
                ui.colored_label(
                    Color32::YELLOW,
                    "Zuerst die vorgemerkten DLLs im Katalog anwenden.",
                );
                return;
            }
            if editor.book.selected != editor.name
                || editor.book.profiles.get(&editor.name) != Some(p)
                || !book::file(&self.root, &g.root).exists()
            {
                ui.label("Für den Profilstarter zuerst speichern.");
                return;
            }
            if let Some(id) = g.steam {
                if let Ok(exe) = std::env::current_exe() {
                    let quoted = exe.to_string_lossy().replace('\'', "'\"'\"'");
                    let cmd = format!("'{quoted}' --run {} %command%", profile::id(&g.root));
                    ui.label("Einmal in Steam unter Eigenschaften → Startoptionen eintragen. Weitere Profilwechsel übernimmt der Starter.");
                    ui.monospace(&cmd);
                    if ui.button("Profilstarter kopieren").clicked() {
                        ui.ctx().copy_text(cmd)
                    }
                }
                if ui
                    .button("In Steam starten")
                    .on_hover_text("Steam verwendet die dort gespeicherten Startoptionen")
                    .clicked()
                    && let Err(e) = Command::new("steam")
                        .args(["-applaunch", &id.to_string()])
                        .spawn()
                {
                    self.message = e.to_string()
                }
            } else {
                ui.weak("Für andere Launcher die Startoptionen in deren Umgebung übernehmen. Direktstart verwendet bei EXE-Dateien umu-run.");
                if ui.button("Programm auswählen und starten …").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_directory(&g.root)
                        .pick_file()
                        .and_then(|p| p.canonicalize().ok())
                {
                    let result = (|| -> anyhow::Result<()> {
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
                        Ok(())
                    })();
                    if let Err(e) = result {
                        self.message = e.to_string()
                    }
                }
            }
        });
    }
}
