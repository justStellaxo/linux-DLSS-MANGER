//! Compares what a profile requested with what the logs show.
use super::{
    Env, NVAPI_LEVEL, NVAPI_PATH, Record, Source, SourceState,
    logs::{self, Confidence, Fact, Finding, Layer},
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Contradicted,
    Confirmed,
    /// Nothing was found. This does not mean that the option had no effect.
    NoEvidence,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reason {
    pub text: String,
    /// What the user can do to find out more. Never empty if there is no evidence.
    pub help: String,
}
#[derive(Clone, Debug)]
pub struct Check {
    pub what: String,
    pub wanted: String,
    pub state: State,
    pub reason: Reason,
    pub source: Option<PathBuf>,
    pub time: Option<i64>,
}

const VFG_FIRST: &str = "VK_INSTANCE_LAYERS";
const REPEAT: &str =
    "Im Spiel die Funktion einschalten, eine Szene laden und danach neu auswerten.";
const LIBRARIES: &str = "Bei laufendem Spiel „Geladene Bibliotheken prüfen“ wählen.";

/// Whether the profile asks for the layer with this switch.
pub fn wants(requested: &Env, switch: &str) -> bool {
    requested.contains_key(switch) || switch == logs::HDR.switch && ordered_hdr(requested)
}
/// Together with Video FG the HDR layer is enabled by name so that it comes second.
fn ordered_hdr(requested: &Env) -> bool {
    requested
        .get(VFG_FIRST)
        .is_some_and(|v| v.contains("NVHDRVK"))
}

/// One entry per requested option, contradictions first.
pub fn compare(record: &Record, findings: &[Finding], sources: &[Source]) -> Vec<Check> {
    let run = Run {
        record,
        findings,
        sources,
    };
    let mut out = Vec::new();
    for (key, value) in &record.requested {
        run.option(key, value, &mut out);
    }
    run.wrappers(&mut out);
    // The order of the options is kept within a state.
    out.sort_by_key(|c| c.state);
    out
}

struct Run<'a> {
    record: &'a Record,
    findings: &'a [Finding],
    sources: &'a [Source],
}
impl Run<'_> {
    fn option(&self, key: &str, value: &str, out: &mut Vec<Check>) {
        let on = || "an".to_owned();
        let pairs = || value.split(',').filter_map(|s| s.split_once('='));
        let has = |key: &str| self.record.requested.contains_key(key);
        match key {
            "DXVK_NVAPI_DRS_SETTINGS" => {
                out.extend(pairs().map(|(key, value)| match logs::drs(key, value) {
                    Some((id, number)) => self.driver_setting(id, number),
                    None => open(key.into(), value.into(), no_log(COMPARE)),
                }))
            }
            crate::profile::INDICATOR => out.extend(pairs().map(|(key, value)| {
                let entry = logs::indicator(key);
                let what = match entry {
                    Some("ShowDlssIndicator") => "DLSS-Anzeige im Spiel",
                    Some(_) => "Frame-Generation-Anzeige im Spiel",
                    None => key,
                };
                let fact = |f: &Fact| match f {
                    Fact::Value(k, v) if Some(*k) == entry => Some(v == value),
                    _ => None,
                };
                self.judge(what.into(), on(), None, fact)
            })),
            "NV_VFG_VK_MULTIPLIER"
            | "NV_VFG_VK_QUALITY"
            | "NV_HDR_VK_PEAK_NITS"
            | "NV_HDR_VK_SATURATION"
            | "NV_HDR_VK_CONTRAST"
            | "NV_HDR_VK_MIDDLE_GREY"
            | "DXVK_NVAPI_GPU_ARCH" => {
                let fact = |f: &Fact| match f {
                    Fact::Value(k, v) if *k == key => Some(v == value),
                    _ => None,
                };
                let layer = [&logs::VFG, &logs::HDR]
                    .into_iter()
                    .find(|l| key.starts_with(l.switch));
                out.push(self.judge(label(key), logs::shown(value), layer, fact))
            }
            "NV_VFG_VK" => out.push(self.switch(key, Some(&logs::VFG))),
            "NV_HDR_VK" => out.push(self.switch(key, Some(&logs::HDR))),
            VFG_FIRST if ordered_hdr(&self.record.requested) => {
                out.push(self.switch(logs::HDR.switch, Some(&logs::HDR)))
            }
            "DXVK_NVAPI_VKREFLEX" => out.push(self.switch(key, None)),
            "NVPRESENT_ENABLE_SMOOTH_MOTION" => {
                let wanted = match has("NVPRESENT_SM86_TOGGLE") {
                    true => "im Spiel umschaltbar".into(),
                    false => on(),
                };
                let text =
                    "NVIDIA beschreibt den Aufbau dieses Protokolls nicht. Es wird nur aufbewahrt.";
                let help =
                    format!("{LIBRARIES} Steht dort „libnvidia-present“, ist der Layer geladen.");
                out.push(open(label(key), wanted, reason(text, help)))
            }
            // These only support an option that has an entry of its own.
            "NVPRESENT_SM86"
            | "NVPRESENT_SM86_TOGGLE"
            | "NVPRESENT_QUEUE_FAMILY"
            | "DISABLE_LAYER_NV_PRESENT_1"
            | "NVCUDA_LITE_CC"
            | "DXVK_NVAPI_CUBIN_RETARGET_SM"
            | "LSFGVK_MULTIPLIER"
            | "PROTON_OPTISCALER_NAME"
            | "DXVK_NO_HDR" => {}
            "PROTON_ENABLE_NVAPI" if has("PROTON_FORCE_NVAPI") => {}
            _ => {
                let wanted = match key {
                    "DXVK_CONFIG" => value.rsplit('=').next().unwrap_or(value).into(),
                    "WINEDLLOVERRIDES" => {
                        format!("{}.dll", value.split('=').next().unwrap_or(value))
                    }
                    "PROTON_DLSS_UPGRADE" if value == "1" => "Version automatisch".into(),
                    "LSFGVK_ENV" => match self.record.requested.get("LSFGVK_MULTIPLIER") {
                        Some(factor) => format!("Faktor {factor}"),
                        None => on(),
                    },
                    "LSFGVK_PROFILE" => format!("Profil „{value}“"),
                    "NVK_EXPERIMENTAL" | "DXVK_HDR" | "__NGX_SHOW_INDICATOR" => on(),
                    _ if value == "1" => on(),
                    _ => value.into(),
                };
                let what = match (key, value) {
                    ("DXVK_HDR", "0") => "HDR deaktivieren".into(),
                    _ => label(key),
                };
                out.push(open(what, wanted, no_log(help(key, value))))
            }
        }
    }
    fn wrappers(&self, out: &mut Vec<Check>) {
        let list = &self.record.wrappers;
        let after = |flag: &str| {
            let at = list.iter().position(|w| w == flag)?;
            list.get(at + 1)
        };
        let text = "Das Spiel wurde damit gestartet. Ein Protokoll dazu wertet die App nicht aus.";
        for (program, what, help) in [
            (
                "gamemoderun",
                "GameMode",
                "Bei laufendem Spiel zeigt „gamemoded -s“ im Terminal, ob der Spielemodus an ist.",
            ),
            (
                "gamescope",
                "Gamescope",
                "Das Spiel läuft dann in einem eigenen Fenster von Gamescope.",
            ),
            ("--hdr-enabled", "HDR-Ausgabe von Gamescope", SCREEN),
            ("mangohud", "MangoHud", OVERLAY),
            ("--mangoapp", "MangoHud", OVERLAY),
        ] {
            if list.iter().any(|w| w == program) {
                out.push(open(what.into(), "an".into(), reason(text, help)))
            }
        }
        if let Some(limit) = after("-r") {
            let what = "FPS-Limit durch Gamescope".into();
            out.push(open(what, limit.clone(), reason(text, FRAMES)))
        }
    }

    /// Why DXVK-NVAPI's log says nothing about an option.
    fn nvapi_gap(&self) -> Reason {
        let level = self.record.kept.get(NVAPI_LEVEL);
        let silent = level.filter(|v| !["info", "trace"].contains(&v.as_str()));
        let path = self.record.kept.get(NVAPI_PATH);
        if let Some(key) = silent.map(|_| NVAPI_LEVEL).or(path.map(|_| NVAPI_PATH)) {
            let text = format!(
                "„{key}“ war beim Start schon gesetzt und blieb unverändert. Hier liegt deshalb kein Protokoll."
            );
            let help = "Die Variable aus den Startoptionen oder der Umgebung entfernen und das Spiel neu starten.";
            return reason(text, help);
        }
        match self.state("DXVK-NVAPI") {
            None => no_log(COMPARE),
            Some(SourceState::Read) => reason(NOTHING, REPEAT),
            Some(SourceState::Partly) => reason(
                "Das Protokoll ist sehr groß. Im Anfang und im Ende steht dazu nichts.",
                REPEAT,
            ),
            Some(SourceState::Unreadable) => reason(
                "Das Protokoll ist nicht lesbar.",
                "Das Spiel neu starten, dabei entsteht ein neues Protokoll.",
            ),
            Some(_) => reason(
                "DXVK-NVAPI hat zu diesem Lauf nichts protokolliert.",
                "Im Spiel DLSS einschalten, eine Szene laden und danach neu auswerten. Bleibt das Protokoll leer, hat das Spiel DXVK-NVAPI vermutlich nicht geladen.",
            ),
        }
    }
    fn layer_gap(&self, layer: &Layer) -> Reason {
        let help = format!(
            "Unter „System“ mit „{} testen“ prüfen, ob der Layer eingerichtet ist.",
            layer.label
        );
        match self.state(layer.name) {
            Some(SourceState::Read | SourceState::Partly) => reason(
                "Im Protokoll des Layers steht zu diesem Lauf kein Eintrag dazu.",
                help,
            ),
            Some(SourceState::Unreadable) => {
                reason("Das Protokoll des Layers ist nicht lesbar.", help)
            }
            _ => reason("Der Layer hat zu diesem Lauf nichts protokolliert.", help),
        }
    }
    /// The last source with a name is the one that a running game writes to.
    fn state(&self, name: &str) -> Option<SourceState> {
        let mut of = self.sources.iter().rev().filter(|s| s.name == name);
        of.next().map(|s| s.state)
    }
    fn nothing(&self, unclear: bool, layer: Option<&Layer>) -> Reason {
        match layer {
            _ if unclear => reason(
                "Ein Eintrag lässt sich diesem Spiel nicht sicher zuordnen.",
                "Das Spiel neu starten, während kein anderes Spiel diesen Layer nutzt, und dann neu auswerten.",
            ),
            Some(layer) => self.layer_gap(layer),
            None => self.nvapi_gap(),
        }
    }

    fn driver_setting(&self, id: u32, number: u32) -> Check {
        let (what, wanted) = (logs::name(id), logs::text(id, number));
        let find = |test: &dyn Fn(&Fact) -> bool| self.findings.iter().find(|f| test(&f.fact));
        let other = |asked: bool| {
            find(
                &|f| matches!(f, Fact::Drs { id: i, value, asked: a } if *i == id && *value != number && *a == asked),
            )
        };
        let same = |asked: bool| {
            find(
                &|f| matches!(f, Fact::Drs { id: i, value, asked: a } if *i == id && *value == number && *a == asked),
            )
        };
        if let Some(f) = other(true) {
            let text = format!("Das Spiel oder DLSS bekam stattdessen: {}.", f.value);
            from(what, wanted, State::Contradicted, reason(text, ""), f)
        } else if let Some(f) = same(true) {
            let text = "Vom Spiel oder von DLSS abgefragt und mit diesem Wert beantwortet.";
            from(what, wanted, State::Confirmed, reason(text, ""), f)
        } else if let Some(f) = other(false) {
            let text = format!("DXVK-NVAPI hat stattdessen geladen: {}.", f.value);
            from(what, wanted, State::Contradicted, reason(text, ""), f)
        } else if let Some(f) = same(false) {
            let text = "Von DXVK-NVAPI geladen. Dass Spiel oder DLSS den Wert abfragen, steht nicht im Protokoll.";
            from(what, wanted, State::NoEvidence, reason(text, REPEAT), f)
        } else if let Some(f) = find(&|f| *f == Fact::DrsRefused(id)) {
            let text = "Abgefragt, aber DXVK-NVAPI hatte dafür keinen Wert.";
            from(what, wanted, State::Contradicted, reason(text, ""), f)
        } else if let Some(f) = find(&|f| matches!(f, Fact::DrsList(ids) if !ids.contains(&id))) {
            let text = "DXVK-NVAPI hat die Vorgabe nicht übernommen. Vermutlich kennt diese Fassung sie nicht.";
            from(what, wanted, State::Contradicted, reason(text, ""), f)
        } else {
            open(what, wanted, self.nvapi_gap())
        }
    }

    /// A function that at least one process of the game reports as working was active.
    fn switch(&self, key: &str, layer: Option<&Layer>) -> Check {
        let (what, on) = (label(key), "an".to_owned());
        let clear = || {
            self.findings
                .iter()
                .filter(|f| f.confidence != Confidence::Unclear)
        };
        let state = |wanted: bool| {
            clear().find(|f| matches!(f.fact, Fact::Switch(k, on) if k == key && on == wanted))
        };
        let said = |f: &Finding| format!("Im Protokoll steht: {}.", f.value);
        if let Some(f) = state(true) {
            from(what, on, State::Confirmed, reason(said(f), ""), f)
        } else if let Some(f) = state(false) {
            from(what, on, State::Contradicted, reason(said(f), ""), f)
        } else if let Some(f) = clear().find(|f| matches!(f.fact, Fact::Partly(k) if k == key)) {
            let help = "Einige Minuten spielen, das Spiel normal beenden und dann neu auswerten.";
            from(what, on, State::NoEvidence, reason(said(f), help), f)
        } else {
            let unclear = self
                .findings
                .iter()
                .any(|f| matches!(f.fact, Fact::Switch(k, _) | Fact::Partly(k) if k == key));
            open(what, on, self.nothing(unclear, layer))
        }
    }
    /// A value counts as contradicted as soon as one entry shows another one.
    fn judge(
        &self,
        what: String,
        wanted: String,
        layer: Option<&Layer>,
        matches: impl Fn(&Fact) -> Option<bool>,
    ) -> Check {
        let mut unclear = false;
        let mut same = None;
        for f in self.findings {
            match matches(&f.fact) {
                Some(_) if f.confidence == Confidence::Unclear => unclear = true,
                Some(false) => {
                    let text = format!("Im Protokoll steht stattdessen: {}.", f.value);
                    return from(what, wanted, State::Contradicted, reason(text, ""), f);
                }
                Some(true) => same = same.or(Some(f)),
                None => {}
            }
        }
        match same {
            Some(f) => {
                let text = "Laut Protokoll mit diesem Wert übernommen.";
                from(what, wanted, State::Confirmed, reason(text, ""), f)
            }
            None => open(what, wanted, self.nothing(unclear, layer)),
        }
    }
}

const NOTHING: &str = "Im Protokoll steht dazu kein Eintrag.";
const COMPARE: &str = "Im Spiel mit und ohne diese Option vergleichen.";
const SCREEN: &str =
    "Viele Bildschirme zeigen in ihrem Menü an, ob sie gerade ein HDR-Signal bekommen.";
const OVERLAY: &str = "Die Einblendung ist im Spiel selbst zu sehen.";
const FRAMES: &str = "MangoHud zeigt im Spiel die Bildrate an.";

/// Help for options that no log mentions.
fn help(key: &str, value: &str) -> &'static str {
    match key {
        "PROTON_DLSS_UPGRADE" | "PROTON_ENABLE_NGX_UPDATER" | "PROTON_STREAMLINE_UPGRADE" => {
            "Bei laufendem Spiel „Geladene Bibliotheken prüfen“ wählen. Dort stehen die geladenen Dateien und ihre Versionen, soweit sie lesbar sind."
        }
        "LSFGVK_ENV" | "LSFGVK_PROFILE" => {
            "Bei laufendem Spiel „Geladene Bibliotheken prüfen“ wählen. Steht dort „liblsfg“, ist der Layer geladen."
        }
        "PROTON_ENABLE_WAYLAND" => {
            "Bei laufendem Spiel im Terminal „xlsclients“ ausführen. Steht das Spiel in der Liste, läuft es doch über XWayland."
        }
        "DXVK_HDR" if value == "0" => {
            "Im Grafikmenü des Spiels nachsehen, ob es HDR noch anbietet."
        }
        "DXVK_HDR" | "PROTON_ENABLE_HDR" => SCREEN,
        "DXVK_CONFIG" | "VKD3D_FRAME_RATE" => FRAMES,
        "__NGX_SHOW_INDICATOR" => OVERLAY,
        "PROTON_LOG" => "Im Benutzerverzeichnis nach einer neuen Datei „steam-….log“ suchen.",
        "PROTON_USE_OPTISCALER" | "WINEDLLOVERRIDES" => {
            "Im Spiel nachsehen, ob sich das Menü des Mods öffnen lässt."
        }
        _ => COMPARE,
    }
}

fn reason(text: impl Into<String>, help: impl Into<String>) -> Reason {
    Reason {
        text: text.into(),
        help: help.into(),
    }
}
fn no_log(help: &str) -> Reason {
    reason(
        "Dafür gibt es kein Protokoll, das die App auswerten kann.",
        help,
    )
}
fn open(what: String, wanted: String, reason: Reason) -> Check {
    Check {
        what,
        wanted,
        state: State::NoEvidence,
        reason,
        source: None,
        time: None,
    }
}
fn from(what: String, wanted: String, state: State, reason: Reason, finding: &Finding) -> Check {
    Check {
        state,
        source: Some(finding.source.clone()),
        time: finding.time,
        ..open(what, wanted, reason)
    }
}

fn label(key: &str) -> String {
    match key {
        "NV_VFG_VK" => "Video FG",
        "NV_VFG_VK_MULTIPLIER" => "Video FG, Faktor",
        "NV_VFG_VK_QUALITY" => "Video FG, Qualität",
        "NV_HDR_VK" => "TrueHDR",
        "NV_HDR_VK_PEAK_NITS" => "TrueHDR, Spitzenhelligkeit in Nits",
        "NV_HDR_VK_SATURATION" => "TrueHDR, Sättigung",
        "NV_HDR_VK_CONTRAST" => "TrueHDR, Kontrast",
        "NV_HDR_VK_MIDDLE_GREY" => "TrueHDR, Mittelgrau",
        "DXVK_NVAPI_VKREFLEX" => "Reflex-Layer für Vulkan-Spiele",
        "DXVK_NVAPI_GPU_ARCH" => "dlssg-open, gemeldete Architektur",
        "NVPRESENT_ENABLE_SMOOTH_MOTION" => "Smooth Motion",
        "PROTON_DLSS_UPGRADE" => "GE / CachyOS Upgrade",
        "PROTON_ENABLE_NGX_UPDATER" => "NVIDIA NGX Updater",
        "PROTON_STREAMLINE_UPGRADE" => "Streamline-Upgrade",
        "PROTON_ENABLE_WAYLAND" => "Wine Wayland",
        "LSFGVK_ENV" | "LSFGVK_PROFILE" => "Lossless Scaling",
        "DXVK_CONFIG" => "FPS-Limit für DirectX 9 bis 11",
        "VKD3D_FRAME_RATE" => "FPS-Limit für DirectX 12",
        "PROTON_ENABLE_NVAPI" | "PROTON_FORCE_NVAPI" => "NVAPI erzwingen",
        "PROTON_LOG" => "Proton-Log",
        "PROTON_ENABLE_HDR" | "DXVK_HDR" => "Natives HDR",
        "PROTON_USE_OPTISCALER" => "OptiScaler über Proton",
        "PROTON_NVIDIA_NVCUDA" => "Mehrfach-FG von DLSS Unlocked",
        "WINEHAGS" => "Wine HAGS",
        "WINEDLLOVERRIDES" => "Proxy-DLL eines Mods",
        "DXVK_NVAPI_D3D12_NV_SHADER_EXTN" => "Shader Execution Reordering",
        "NVK_EXPERIMENTAL" => "DLSS mit Mesa NVK",
        "__NGX_SHOW_INDICATOR" => "DLSS-Anzeige im Spiel",
        _ => key,
    }
    .into()
}
