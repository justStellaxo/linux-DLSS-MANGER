//! Compares what a profile requested with what the logs show.
use super::{
    Env,
    logs::{self, Confidence, Fact, Finding},
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Contradicted,
    Confirmed,
    /// Nothing was found. This does not mean that the option had no effect.
    NoEvidence,
}
#[derive(Clone, Debug)]
pub struct Check {
    pub what: String,
    pub wanted: String,
    pub state: State,
    pub note: String,
    pub source: Option<PathBuf>,
    pub time: Option<i64>,
}

const NOTHING: &str = "kein Eintrag gefunden";
const NO_LOG: &str = "dafür gibt es kein auswertbares Protokoll";
const VFG_FIRST: &str = "VK_INSTANCE_LAYERS";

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
pub fn compare(requested: &Env, findings: &[Finding]) -> Vec<Check> {
    let mut out = Vec::new();
    let on = || "an".to_owned();
    for (key, value) in requested {
        match key.as_str() {
            "DXVK_NVAPI_DRS_SETTINGS" => {
                for (key, value) in value.split(',').filter_map(|s| s.split_once('=')) {
                    out.push(match logs::drs(key, value) {
                        Some((id, number)) => driver_setting(id, number, findings),
                        None => check(key.into(), value.into(), State::NoEvidence, NO_LOG),
                    });
                }
            }
            "DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS" => {
                for (key, value) in value.split(',').filter_map(|s| s.split_once('=')) {
                    let what = match logs::indicator(key) {
                        Some("ShowDlssIndicator") => "DLSS-Anzeige im Spiel",
                        Some(_) => "Frame-Generation-Anzeige im Spiel",
                        None => key,
                    };
                    let fact = |f: &Fact| match f {
                        Fact::Value(k, v) if Some(*k) == logs::indicator(key) => Some(v == value),
                        _ => None,
                    };
                    out.push(judge(what.into(), on(), findings, fact));
                }
            }
            "NV_VFG_VK_MULTIPLIER"
            | "NV_HDR_VK_PEAK_NITS"
            | "NV_HDR_VK_SATURATION"
            | "DXVK_NVAPI_GPU_ARCH" => {
                let fact = |f: &Fact| match f {
                    Fact::Value(k, v) if k == key => Some(v == value),
                    _ => None,
                };
                out.push(judge(label(key), value.clone(), findings, fact));
            }
            "NV_VFG_VK" | "NV_HDR_VK" | "DXVK_NVAPI_VKREFLEX" => {
                out.push(switch(key, findings));
            }
            VFG_FIRST if ordered_hdr(requested) => {
                out.push(switch(logs::HDR.switch, findings));
            }
            "NVPRESENT_ENABLE_SMOOTH_MOTION" => {
                let note =
                    "NVIDIA beschreibt den Aufbau dieses Protokolls nicht, es wird nur aufbewahrt";
                out.push(check(label(key), on(), State::NoEvidence, note));
            }
            // These only support an option that has an entry of its own.
            "NVPRESENT_SM86"
            | "NVPRESENT_QUEUE_FAMILY"
            | "DISABLE_LAYER_NV_PRESENT_1"
            | "NVCUDA_LITE_CC"
            | "DXVK_NVAPI_CUBIN_RETARGET_SM"
            | "LSFGVK_MULTIPLIER" => {}
            _ => {
                let value = if value == "1" { on() } else { value.clone() };
                out.push(check(label(key), value, State::NoEvidence, NO_LOG));
            }
        }
    }
    // The order of the options is kept within a state.
    out.sort_by_key(|c| c.state);
    out
}

fn check(what: String, wanted: String, state: State, note: &str) -> Check {
    Check {
        what,
        wanted,
        state,
        note: note.into(),
        source: None,
        time: None,
    }
}
fn from(what: String, wanted: String, state: State, note: String, finding: &Finding) -> Check {
    Check {
        source: Some(finding.source.clone()),
        time: finding.time,
        ..check(what, wanted, state, &note)
    }
}

fn driver_setting(id: u32, number: u32, findings: &[Finding]) -> Check {
    let (what, wanted) = (logs::name(id), logs::text(id, number));
    let find = |test: &dyn Fn(&Fact) -> bool| findings.iter().find(|f| test(&f.fact));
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
        let note = format!("übergeben wurde {}", f.value);
        from(what, wanted, State::Contradicted, note, f)
    } else if let Some(f) = same(true) {
        let note = "vom Spiel oder von DLSS abgefragt und mit diesem Wert beantwortet";
        from(what, wanted, State::Confirmed, note.into(), f)
    } else if let Some(f) = other(false) {
        let note = format!("DXVK-NVAPI hat stattdessen {} geladen", f.value);
        from(what, wanted, State::Contradicted, note, f)
    } else if let Some(f) = same(false) {
        let note =
            "von DXVK-NVAPI geladen, eine Abfrage durch Spiel oder DLSS steht nicht im Protokoll";
        from(what, wanted, State::NoEvidence, note.into(), f)
    } else if let Some(f) = find(&|f| *f == Fact::DrsRefused(id)) {
        let note = "abgefragt, DXVK-NVAPI hatte dafür keinen Wert";
        from(what, wanted, State::Contradicted, note.into(), f)
    } else if let Some(f) = find(&|f| matches!(f, Fact::DrsList(ids) if !ids.contains(&id))) {
        let note =
            "DXVK-NVAPI hat die Vorgabe nicht übernommen, vermutlich kennt diese Fassung sie nicht";
        from(what, wanted, State::Contradicted, note.into(), f)
    } else {
        check(what, wanted, State::NoEvidence, NOTHING)
    }
}

/// A function that at least one process of the game reports as working was active.
fn switch(key: &str, findings: &[Finding]) -> Check {
    let (what, on) = (label(key), "an".to_owned());
    let clear = || {
        findings
            .iter()
            .filter(|f| f.confidence != Confidence::Unclear)
    };
    let state = |wanted: bool| {
        clear().find(|f| matches!(f.fact, Fact::Switch(k, on) if k == key && on == wanted))
    };
    if let Some(f) = state(true) {
        from(what, on, State::Confirmed, f.value.clone(), f)
    } else if let Some(f) = state(false) {
        from(what, on, State::Contradicted, f.value.clone(), f)
    } else if let Some(f) = clear().find(|f| matches!(f.fact, Fact::Partly(k) if k == key)) {
        from(what, on, State::NoEvidence, f.value.clone(), f)
    } else {
        let unclear = findings
            .iter()
            .any(|f| matches!(f.fact, Fact::Switch(k, _) | Fact::Partly(k) if k == key));
        check(what, on, State::NoEvidence, nothing(unclear))
    }
}
/// A value counts as contradicted as soon as one entry shows another one.
fn judge(
    what: String,
    wanted: String,
    findings: &[Finding],
    matches: impl Fn(&Fact) -> Option<bool>,
) -> Check {
    let mut unclear = false;
    let mut same = None;
    for f in findings {
        match matches(&f.fact) {
            Some(_) if f.confidence == Confidence::Unclear => unclear = true,
            Some(false) => {
                let note = format!("im Protokoll steht {}", f.value);
                return from(what, wanted, State::Contradicted, note, f);
            }
            Some(true) => same = same.or(Some(f)),
            None => {}
        }
    }
    match same {
        Some(f) => {
            let note = "mit diesem Wert übernommen".into();
            from(what, wanted, State::Confirmed, note, f)
        }
        None => check(what, wanted, State::NoEvidence, nothing(unclear)),
    }
}
fn nothing(unclear: bool) -> &'static str {
    if unclear {
        "ein Eintrag lässt sich diesem Spiel nicht sicher zuordnen"
    } else {
        NOTHING
    }
}

fn label(key: &str) -> String {
    match key {
        "NV_VFG_VK" => "Video FG",
        "NV_VFG_VK_MULTIPLIER" => "Video FG, Faktor",
        "NV_HDR_VK" => "TrueHDR",
        "NV_HDR_VK_PEAK_NITS" => "TrueHDR, Spitzenhelligkeit in Nits",
        "NV_HDR_VK_SATURATION" => "TrueHDR, Sättigung",
        "DXVK_NVAPI_VKREFLEX" => "Reflex-Layer für Vulkan-Spiele",
        "DXVK_NVAPI_GPU_ARCH" => "Vorgetäuschte Architektur",
        "NVPRESENT_ENABLE_SMOOTH_MOTION" => "Smooth Motion",
        "PROTON_DLSS_UPGRADE" => "DLSS-Upgrade durch Proton",
        "PROTON_ENABLE_NGX_UPDATER" => "NVIDIA NGX Updater",
        "PROTON_STREAMLINE_UPGRADE" => "Streamline-Upgrade durch Proton",
        "PROTON_ENABLE_WAYLAND" => "Wine Wayland",
        "LSFGVK_ENV" => "Lossless Scaling",
        "DXVK_FRAME_RATE" => "FPS-Limit für DirectX 9 bis 11",
        "VKD3D_FRAME_RATE" => "FPS-Limit für DirectX 12",
        "PROTON_ENABLE_NVAPI" => "NVAPI durch Proton",
        "PROTON_LOG" => "Proton-Log",
        "WINEHAGS" => "Wine HAGS",
        "WINEDLLOVERRIDES" => "Proxy-DLL",
        "DXVK_NO_HDR" => "HDR deaktivieren",
        "DXVK_NVAPI_D3D12_NV_SHADER_EXTN" => "Shader-Erweiterungen (SER)",
        "NVK_EXPERIMENTAL" => "DLSS mit Mesa NVK",
        _ => key,
    }
    .into()
}
