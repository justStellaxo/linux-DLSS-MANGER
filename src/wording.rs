//! German wording on top of the texts of `gpu-unlocker`.
use chrono::TimeZone;
use gpu_unlocker::text::{Lang, Text};
use gpu_unlocker::*;

pub fn de(text: &impl Text) -> String {
    text.text(Lang::De)
}

/// A report of kernel or driver is no proof of an effect, so the page does not
/// use the word "aktiv" that the library has for it.
pub fn state(id: UnlockId, state: &State) -> String {
    match (id, state) {
        (UnlockId::ResizableBar, State::Reported) => {
            "eingeschaltet, der Kernel meldet ein ausreichend großes Speicherfenster".into()
        }
        (_, State::Reported) => "von Kernel oder Treiber gemeldet, Wirkung nicht gemessen".into(),
        _ => de(state),
    }
}

pub fn driver(kind: &DriverKind) -> String {
    match kind {
        DriverKind::NvidiaOpen => "NVIDIA, offene Kernelmodule",
        DriverKind::NvidiaProprietary => "NVIDIA, proprietäre Kernelmodule",
        DriverKind::NvidiaUnknown => "NVIDIA, Bauart nicht erkennbar",
        DriverKind::Nvdriver => "nvdriver (Community-Treiber)",
        DriverKind::Nouveau => "Nouveau",
        DriverKind::Nova => "Nova",
        DriverKind::Vfio => "vfio-pci (an eine virtuelle Maschine durchgereicht)",
        DriverKind::Amdgpu => "amdgpu",
        DriverKind::Xe => "xe",
        DriverKind::I915 => "i915",
        DriverKind::Other { name } => name,
        DriverKind::None => "kein Treiber gebunden",
    }
    .into()
}

pub fn bytes(value: u64) -> String {
    let mib = value as f64 / f64::from(1 << 20);
    if mib < 1024. {
        format!("{mib:.0} MiB")
    } else {
        format!("{:.1} GiB", mib / 1024.).replace('.', ",")
    }
}

pub fn time(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|s| chrono::Local.timestamp_opt(s, 0).single())
        .map_or("Zeit unbekannt".into(), |t| {
            t.format("%d.%m.%Y %H:%M:%S").to_string()
        })
}

pub fn evidence(item: &Evidence) -> String {
    let time = item.time.map_or("ohne Zeitangabe".into(), time);
    format!("{} · {time} · {}", de(&item.source), item.raw)
}

pub fn card(card: &Card) -> String {
    card.name
        .clone()
        .unwrap_or_else(|| match (card.vendor, &card.chip) {
            (0x10de, Some(chip)) => format!("NVIDIA {chip}"),
            (0x10de, None) => format!("NVIDIA-Karte {:04x}", card.device),
            (0x1002, _) => "AMD-Grafik".into(),
            (0x8086, _) => "Intel-Grafik".into(),
            (vendor, _) => format!("Grafikgerät {vendor:04x}:{:04x}", card.device),
        })
}

/// What an unlock is good for, and what it does not do.
pub fn about(id: UnlockId, generation: Generation) -> (&'static str, &'static str) {
    match id {
        UnlockId::GpuUnlock | UnlockId::TuringUnlock | UnlockId::NvdriverTensor => {
            let brings = if generation == Generation::Turing {
                "Hebt die halbierte Rate der Tensor-Kerne auf. Das beschleunigt KI-Berechnungen und Bildgenerierung in FP16. BF16 rechnet diese Kartengeneration nicht selbst."
            } else {
                "Hebt die halbierte Rate der Tensor-Kerne auf. Das beschleunigt KI-Berechnungen und Bildgenerierung in FP16 und BF16."
            };
            (
                brings,
                "Kein Gewinn in Spielen. Bei GGUF-Modellen in Q4 ändert sich fast nichts.",
            )
        }
        UnlockId::ResizableBar | UnlockId::NvdriverResizableBar => (
            "Der Prozessor erreicht den ganzen Grafikspeicher auf einmal statt in kleinen Fenstern. Direkter Datenaustausch zwischen zwei Karten (P2P) setzt das voraus.",
            "Ob ein Spiel davon profitiert, hängt vom Spiel ab. Es kann auch langsamer werden.",
        ),
        UnlockId::NvdriverNvenc => (
            "Hebt die Grenze für gleichzeitige Video-Encoder-Sitzungen auf, etwa für viele parallele Aufnahmen oder Streams.",
            "Eine einzelne Aufnahme wird weder schneller noch besser.",
        ),
        UnlockId::NvdriverTpc => (
            "Versucht, ab Werk abgeschaltete Recheneinheiten (TPCs) auf Ada-Karten einzuschalten. Sehr experimentell.",
            "Abgeschaltete Einheiten können fehlerhaft sein. Ein Nutzen ist nicht belegt.",
        ),
        UnlockId::NvdriverP2p => (
            "Zwei Karten tauschen Daten direkt aus, ohne Umweg über den Arbeitsspeicher. Nützlich für KI-Modelle, die auf mehrere Karten verteilt sind.",
            "Kein Gewinn in Spielen und ohne Nutzen mit nur einer Karte.",
        ),
    }
}

pub fn secure_boot(value: SecureBoot) -> &'static str {
    match value {
        SecureBoot::On => "an",
        SecureBoot::Off => "aus",
        SecureBoot::NoUefi => "nicht vorhanden, Start ohne UEFI",
        SecureBoot::Unknown => "nicht feststellbar",
    }
}

pub fn iommu(value: Iommu) -> &'static str {
    match value {
        Iommu::Off => "aus",
        Iommu::Passthrough => "an, ohne Übersetzung (iommu=pt)",
        Iommu::Translated => "an, übersetzt Adressen",
        Iommu::Unknown => "nicht feststellbar",
    }
}

pub fn log_access(value: LogAccess) -> &'static str {
    match value {
        LogAccess::Readable => "lesbar",
        LogAccess::NoPermission => "keine Leseberechtigung",
        LogAccess::NotAvailable => "nicht verfügbar",
    }
}
