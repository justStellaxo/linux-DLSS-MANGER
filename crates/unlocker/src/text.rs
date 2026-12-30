//! Wording for people, German and English. The rest of the crate only knows
//! enums.

use crate::measure::Rejection;
use crate::pci::Generation;
use crate::plan::{PlanError, Step, StepKind};
use crate::report::*;
use crate::script::Phase;
use crate::upstream::{P2P_CHIPS_URL, Proof, TURING_INPUTS_URL};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    De,
    En,
}

pub trait Text {
    fn text(&self, lang: Lang) -> String;
}

/// Picks the language; the arguments are format strings.
macro_rules! say {
    ($lang:expr, $de:literal, $en:literal $(,)?) => {
        match $lang {
            Lang::De => format!($de),
            Lang::En => format!($en),
        }
    };
}

/// Whole MiB below 1 GiB, otherwise GiB with one decimal.
pub fn format_bytes(bytes: u64, lang: Lang) -> String {
    let mib = bytes as f64 / (1u64 << 20) as f64;
    if mib < 1024. {
        format!("{mib:.0} MiB")
    } else {
        format!("{} GiB", decimal(mib / 1024., 1, lang))
    }
}

fn decimal(value: f64, places: usize, lang: Lang) -> String {
    let text = format!("{value:.places$}");
    match lang {
        Lang::De => text.replace('.', ","),
        Lang::En => text,
    }
}

impl Text for Generation {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Turing => "Turing".into(),
            Self::Ampere => "Ampere".into(),
            Self::Ada => "Ada Lovelace".into(),
            Self::Blackwell => "Blackwell".into(),
            Self::Other => say!(lang, "andere", "other"),
        }
    }
}

impl Text for UnlockId {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::GpuUnlock => say!(
                lang,
                "Tensor-Durchsatz (gpu-unlock)",
                "Tensor throughput (gpu-unlock)"
            ),
            Self::TuringUnlock => say!(
                lang,
                "Tensor-Durchsatz (turing-unlock)",
                "Tensor throughput (turing-unlock)"
            ),
            Self::ResizableBar => "Resizable BAR".into(),
            Self::NvdriverTensor => say!(
                lang,
                "Tensor-Durchsatz (nvdriver)",
                "Tensor throughput (nvdriver)"
            ),
            Self::NvdriverNvenc => say!(
                lang,
                "NVENC-Sitzungen (nvdriver)",
                "NVENC sessions (nvdriver)"
            ),
            Self::NvdriverTpc => say!(
                lang,
                "Abgeschaltete TPCs (nvdriver)",
                "Disabled TPCs (nvdriver)"
            ),
            Self::NvdriverP2p => "P2P (nvdriver)".into(),
            Self::NvdriverResizableBar => "Resizable BAR (nvdriver)".into(),
        }
    }
}

impl Text for P2pRouteId {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::PatchedOpenModules => say!(
                lang,
                "Gepatchte offene NVIDIA-Module",
                "Patched open NVIDIA modules"
            ),
            Self::Nvdriver => "nvdriver".into(),
        }
    }
}

impl Text for Availability {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Yes {
                maturity: Maturity::Stable,
            } => say!(lang, "verfügbar", "available"),
            Self::Yes {
                maturity: Maturity::Experimental,
            } => say!(lang, "verfügbar, experimentell", "available, experimental"),
            Self::No { reason } => {
                let why = reason.text(lang);
                say!(lang, "nicht verfügbar: {why}", "not available: {why}")
            }
            Self::Unknown { reason } => {
                let why = reason.text(lang);
                say!(lang, "unbekannt: {why}", "unknown: {why}")
            }
        }
    }
}

impl Text for NoReason {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::GenerationUnsupported => say!(
                lang,
                "Diese Kartengeneration wird nicht unterstützt.",
                "This card generation is not supported."
            ),
            Self::NotInTable => say!(
                lang,
                "Die Geräte-ID fehlt in der Kartentabelle des Projekts.",
                "The device id is missing from the project's card table."
            ),
            Self::BarNotResizable => say!(
                lang,
                "Die Karte bietet kein größeres Speicherfenster an.",
                "The card offers no larger memory window."
            ),
            Self::NvdriverNotBound => say!(
                lang,
                "nvdriver steuert die Karte nicht.",
                "nvdriver does not drive the card."
            ),
            Self::NvdriverBound => say!(
                lang,
                "nvdriver steuert die Karte, dieser Weg braucht NVIDIAs offene Module.",
                "nvdriver drives the card, this route needs NVIDIA's open modules."
            ),
        }
    }
}

impl Text for UnknownReason {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::LogUnreadable => say!(
                lang,
                "Das Kernel-Protokoll ist nicht lesbar.",
                "The kernel log is not readable."
            ),
            Self::NotConfirmedAfterSuspend => say!(
                lang,
                "Nach dem letzten Standby nicht bestätigt.",
                "Not confirmed since the last suspend."
            ),
            Self::ParameterUnreadable { name } => say!(
                lang,
                "Der Parameter {name} ist nicht lesbar.",
                "The parameter {name} is not readable."
            ),
            Self::NoResizeInformation => say!(
                lang,
                "Der Kernel nennt keine möglichen BAR-Größen.",
                "The kernel lists no possible BAR sizes."
            ),
            Self::VramSizeUnknown => say!(
                lang,
                "Die Größe des Grafikspeichers ist nicht bekannt.",
                "The size of the video memory is not known."
            ),
            Self::BarSizeUnknown => say!(
                lang,
                "Die Größe von BAR1 ist nicht lesbar.",
                "The size of BAR1 is not readable."
            ),
            Self::NvidiaSmiMissing => say!(
                lang,
                "nvidia-smi liefert für diese Karten keine Angaben.",
                "nvidia-smi has no data for these cards."
            ),
            Self::MatrixIncomplete => say!(
                lang,
                "Die P2P-Tabelle von nvidia-smi ist unvollständig.",
                "The P2P table of nvidia-smi is incomplete."
            ),
            Self::DriverReportsUnknown => say!(
                lang,
                "Der Treiber meldet selbst „unbekannt“.",
                "The driver itself reports \"unknown\"."
            ),
        }
    }
}

impl Text for Rate {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Throttled => say!(lang, "gedrosselt", "throttled"),
            Self::Unclear => say!(lang, "unklar", "unclear"),
            Self::Full => say!(lang, "volle Rate", "full rate"),
        }
    }
}

fn errno_meaning(errno: i32, lang: Lang) -> Option<String> {
    Some(match errno.checked_abs()? {
        2 => say!(lang, "Datei fehlt", "file missing"),
        5 => say!(lang, "Ein-/Ausgabefehler", "input/output error"),
        12 => say!(lang, "kein Speicher", "out of memory"),
        16 => say!(
            lang,
            "ein Treiber war schon gebunden",
            "a driver was already bound"
        ),
        19 => say!(
            lang,
            "Gerät antwortet nicht wie erwartet",
            "device did not respond as expected"
        ),
        110 => say!(lang, "Zeit abgelaufen", "timed out"),
        _ => return None,
    })
}

impl Text for State {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::NotPresent => say!(lang, "nicht vorhanden", "not present"),
            Self::InstalledNotRequested => say!(
                lang,
                "installiert, für diese Karte nicht angefordert",
                "installed, not requested for this card"
            ),
            Self::Requested => say!(
                lang,
                "angefordert, Wirkung nicht belegt",
                "requested, effect not proven"
            ),
            Self::Reported => say!(
                lang,
                "von Kernel oder Treiber gemeldet, Wirkung nicht gemessen",
                "reported by kernel or driver, effect not measured"
            ),
            Self::Measured { ratio, rate } => {
                let (rate, ratio) = (rate.text(lang), decimal(*ratio, 2, lang));
                say!(
                    lang,
                    "gemessen: {rate} (Verhältnis {ratio}, Grenzwerte nicht kalibriert)",
                    "measured: {rate} (ratio {ratio}, thresholds not calibrated)"
                )
            }
            Self::Failed { errno: None } => say!(lang, "fehlgeschlagen", "failed"),
            Self::Failed { errno: Some(errno) } => {
                let meaning = errno_meaning(*errno, lang)
                    .map(|m| format!(", {m}"))
                    .unwrap_or_default();
                say!(
                    lang,
                    "fehlgeschlagen (Fehler {errno}{meaning})",
                    "failed (error {errno}{meaning})"
                )
            }
            Self::LostAfterResume => say!(
                lang,
                "nach Standby oder Ruhezustand verloren",
                "lost after suspend or hibernation"
            ),
            Self::Unknown { reason } => {
                let why = reason.text(lang);
                say!(lang, "unbekannt: {why}", "unknown: {why}")
            }
        }
    }
}

impl Unlock {
    /// Like the text of the state. For Resizable BAR it says what the kernel
    /// sees, because there the size of the window is the effect itself.
    pub fn state_text(&self, lang: Lang) -> String {
        match (self.id, &self.state) {
            (UnlockId::ResizableBar, State::Reported) => say!(
                lang,
                "eingeschaltet, das Speicherfenster ist mindestens so groß wie der Grafikspeicher",
                "switched on, the memory window is at least as large as the video memory"
            ),
            (UnlockId::ResizableBar, State::NotPresent) => say!(
                lang,
                "nicht eingeschaltet, das Speicherfenster ist kleiner als der Grafikspeicher",
                "not switched on, the memory window is smaller than the video memory"
            ),
            (_, state) => state.text(lang),
        }
    }
}

impl Text for DriverKind {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::NvidiaOpen => say!(
                lang,
                "NVIDIA, offene Kernelmodule",
                "NVIDIA, open kernel modules"
            ),
            Self::NvidiaProprietary => say!(
                lang,
                "NVIDIA, proprietäre Kernelmodule",
                "NVIDIA, proprietary kernel modules"
            ),
            Self::NvidiaUnknown => say!(
                lang,
                "NVIDIA, Bauart nicht erkennbar",
                "NVIDIA, unknown flavour"
            ),
            Self::Nvdriver => say!(
                lang,
                "nvdriver (Community-Treiber)",
                "nvdriver (community driver)"
            ),
            Self::Nouveau => "Nouveau".into(),
            Self::Nova => "Nova".into(),
            Self::Vfio => say!(
                lang,
                "vfio-pci (für eine virtuelle Maschine reserviert)",
                "vfio-pci (reserved for a virtual machine)"
            ),
            Self::Amdgpu => "amdgpu".into(),
            Self::Xe => "xe".into(),
            Self::I915 => "i915".into(),
            Self::Other { name } => name.clone(),
            Self::None => say!(lang, "kein Treiber gebunden", "no driver bound"),
        }
    }
}

impl Text for SecureBoot {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::On => say!(lang, "an", "on"),
            Self::Off => say!(lang, "aus", "off"),
            Self::NoUefi => say!(
                lang,
                "nicht vorhanden, Start ohne UEFI",
                "not present, booted without UEFI"
            ),
            Self::Unknown => say!(lang, "nicht feststellbar", "could not be determined"),
        }
    }
}

impl Text for Iommu {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Off => say!(lang, "aus", "off"),
            Self::Passthrough => say!(
                lang,
                "an, ohne Übersetzung (iommu=pt)",
                "on, without translation (iommu=pt)"
            ),
            Self::Translated => say!(lang, "an, übersetzt Adressen", "on, translates addresses"),
            Self::Unknown => say!(lang, "nicht feststellbar", "could not be determined"),
        }
    }
}

impl Text for LogAccess {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Readable => say!(lang, "lesbar", "readable"),
            Self::NoPermission => say!(lang, "keine Leseberechtigung", "no permission to read"),
            Self::NotAvailable => say!(lang, "nicht verfügbar", "not available"),
        }
    }
}

impl Text for P2pState {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::NotOffered { code } => {
                let meaning = match code.as_str() {
                    "GNS" => say!(lang, "Karte nicht unterstützt", "GPU not supported"),
                    "CNS" => say!(lang, "Chipsatz nicht unterstützt", "chipset not supported"),
                    "TNS" => say!(lang, "Aufbau nicht unterstützt", "topology not supported"),
                    "NS" => say!(lang, "nicht unterstützt", "not supported"),
                    "DR" => say!(
                        lang,
                        "per Treiberschlüssel abgeschaltet",
                        "disabled by a driver setting"
                    ),
                    _ => say!(lang, "unbekannter Code", "unknown code"),
                };
                say!(
                    lang,
                    "vom Treiber nicht angeboten ({code}: {meaning})",
                    "not offered by the driver ({code}: {meaning})"
                )
            }
            Self::OfferedUnverified => say!(lang, "angeboten, ungeprüft", "offered, unverified"),
            Self::Verified { gb_per_s } => {
                let speed = decimal(*gb_per_s, 1, lang);
                say!(
                    lang,
                    "Daten geprüft, {speed} GB/s",
                    "data verified, {speed} GB/s"
                )
            }
            Self::DataMismatch => say!(
                lang,
                "Daten kommen falsch an, nicht benutzen",
                "data arrives corrupted, do not use"
            ),
            Self::Unknown { reason } => {
                let why = reason.text(lang);
                say!(lang, "unbekannt: {why}", "unknown: {why}")
            }
        }
    }
}

impl Text for AfterSuspend {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::NoSuspendSeen => say!(
                lang,
                "seit dem Start kein Standby gesehen",
                "no suspend seen since boot"
            ),
            Self::Confirmed => say!(
                lang,
                "nach dem letzten Standby bestätigt",
                "confirmed after the last suspend"
            ),
            Self::NotConfirmed => say!(
                lang,
                "nach dem letzten Standby nicht bestätigt",
                "not confirmed after the last suspend"
            ),
        }
    }
}

impl Text for Source {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::KernelLog => say!(lang, "Kernel-Protokoll", "kernel log"),
            Self::ModuleParameter { module } => say!(
                lang,
                "Parameter des Moduls {module}",
                "parameter of module {module}"
            ),
            Self::CommandLine => say!(lang, "Kernel-Startzeile", "kernel command line"),
            Self::BootFile { path } => say!(
                lang,
                "Startkonfiguration {path}",
                "boot configuration {path}"
            ),
            Self::PciResource => say!(lang, "PCI-Angaben des Kernels", "PCI data of the kernel"),
            Self::NvdriverInformation => say!(lang, "Angabe von nvdriver", "reported by nvdriver"),
            Self::NvidiaSmi => "nvidia-smi".into(),
            Self::Measurement => say!(lang, "eigene Messung", "own measurement"),
        }
    }
}

impl Text for Hurdle {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::ConflictingUnlock { other } => {
                let other = other.text(lang);
                say!(
                    lang,
                    "Dieselbe Karte ist auch für „{other}“ eingetragen. Nur eines der beiden Module benutzen.",
                    "The same card is also set for \"{other}\". Use only one of the two modules."
                )
            }
            Self::SecureBootOn => say!(
                lang,
                "Secure Boot ist an. Das Modul lädt nur, wenn es mit einem eingetragenen Schlüssel signiert ist.",
                "Secure Boot is on. The module only loads if it is signed with an enrolled key."
            ),
            Self::KernelHeadersMissing => say!(
                lang,
                "Die Header für den laufenden Kernel fehlen. Ohne sie lässt sich kein Modul bauen.",
                "The headers for the running kernel are missing. No module can be built without them."
            ),
            Self::KernelTooNew { kernel } => say!(
                lang,
                "Für Kernel ab 7.4 gibt es offene Berichte, dass der Bau scheitert (hier läuft {kernel}).",
                "There are open reports that the build fails on kernels from 7.4 on (running here: {kernel})."
            ),
            Self::DistributionWithoutPackage => say!(
                lang,
                "Das Projekt liefert für diese Distribution kein Paket.",
                "The project has no package for this distribution."
            ),
            Self::ImageBasedSystem => say!(
                lang,
                "Das System wird als festes Abbild verwaltet. Die Pakete des Projekts passen dafür nicht ohne Weiteres.",
                "The system is managed as a fixed image. The project's packages do not simply fit."
            ),
            Self::DracutNotCovered => say!(
                lang,
                "Dieses System baut sein Startabbild mit dracut. Das Debian-Paket von turing-unlock bringt dafür keine Einstellung mit, das Modul lädt dann zu spät.",
                "This system builds its initramfs with dracut. The Debian package of turing-unlock has no setting for it, so the module loads too late."
            ),
            Self::NotBoundToNvidia => say!(
                lang,
                "Die Karte wird nicht vom NVIDIA-Originaltreiber gesteuert.",
                "The card is not driven by the original NVIDIA driver."
            ),
            Self::ModuleNotBuiltForKernel => say!(
                lang,
                "Für den laufenden Kernel ist das Modul nicht gebaut.",
                "The module is not built for the running kernel."
            ),
            Self::ModuleNotLoaded => say!(
                lang,
                "Die Karte ist eingetragen, das Modul aber nicht geladen. Wahrscheinlich fehlt es im Startabbild.",
                "The card is set, but the module is not loaded. It is probably missing from the initramfs."
            ),
            Self::RebootPending => say!(
                lang,
                "Die Einstellung wirkt erst nach einem Neustart.",
                "The setting takes effect after a restart."
            ),
            Self::InvalidTarget { entry } => say!(
                lang,
                "Der Eintrag „{entry}“ wirkt nicht. Nötig ist die volle PCI-Adresse einer unterstützten Karte, zum Beispiel 0000:01:00.0.",
                "The entry \"{entry}\" has no effect. It must be the full PCI address of a supported card, for example 0000:01:00.0."
            ),
            Self::LogUnreadable => say!(
                lang,
                "Dieser Benutzer darf das Kernel-Protokoll nicht lesen. Mitglieder der Gruppen systemd-journal oder adm dürfen es.",
                "This user may not read the kernel log. Members of the groups systemd-journal or adm may."
            ),
            Self::TensorRegistersLocked => say!(
                lang,
                "nvdriver ist dafür eingestellt, meldet aber halbe Rate. Er öffnet die Registersperre nicht selbst.",
                "nvdriver is set to do it but reports half rate. It does not open the register lock itself."
            ),
            Self::BarTooSmall {
                pci,
                bar1_bytes,
                vram_bytes,
            } => {
                let [bar, vram] = [bar1_bytes, vram_bytes].map(|bytes| format_bytes(*bytes, lang));
                say!(
                    lang,
                    "{pci}: Das Speicherfenster BAR1 ist mit {bar} kleiner als der Grafikspeicher mit {vram}.",
                    "{pci}: the memory window BAR1 ({bar}) is smaller than the video memory ({vram})."
                )
            }
            Self::BarSizeUnknown { pci } => say!(
                lang,
                "{pci}: Ob BAR1 so groß wie der Grafikspeicher ist, ließ sich nicht feststellen.",
                "{pci}: could not determine whether BAR1 is as large as the video memory."
            ),
            Self::IommuTranslates => say!(
                lang,
                "Die IOMMU übersetzt Adressen. P2P braucht iommu=pt.",
                "The IOMMU translates addresses. P2P needs iommu=pt."
            ),
            Self::IommuUnknown => say!(
                lang,
                "Die Betriebsart der IOMMU ist nicht bekannt. P2P braucht iommu=pt.",
                "The IOMMU mode is not known. P2P needs iommu=pt."
            ),
            Self::DriverNotOpen { pci } => say!(
                lang,
                "{pci}: Es läuft nicht nachweisbar das offene NVIDIA-Kernelmodul.",
                "{pci}: the open NVIDIA kernel module is not shown to be running."
            ),
            Self::DriverVersionMismatch { found, needed } => {
                let found = found.as_deref().unwrap_or("?");
                say!(
                    lang,
                    "Der Patch passt nur zu Treiber {needed}, installiert ist {found}.",
                    "The patch only fits driver {needed}, installed is {found}."
                )
            }
            Self::MixedGenerations => say!(
                lang,
                "Die Karten haben verschiedene Generationen. Dafür muss zusätzlich libcuda gepatcht werden.",
                "The cards are of different generations. This also needs a patched libcuda."
            ),
        }
    }
}

impl Text for CautionKind {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::HardCrashes => say!(
                lang,
                "Einzelne Berichte über harte Abstürze beim Start mit RTX-30-Karten.",
                "Single reports of hard crashes at boot with RTX 30 cards."
            ),
            Self::HardRebootWithTwoCards => say!(
                lang,
                "Ein Bericht über wiederholbare harte Neustarts mit zwei freigeschalteten Karten. Zuerst nur eine Karte freischalten.",
                "One report of repeatable hard reboots with two unlocked cards. Unlock only one card first."
            ),
            Self::SilentWrongResults => say!(
                lang,
                "Ein Bericht über seltene falsche Rechenergebnisse ohne Fehlermeldung auf einer RTX 4080.",
                "One report of rare wrong results without any error on an RTX 4080."
            ),
            Self::SlowerAfterUnlock => say!(
                lang,
                "Ein Bericht über eine RTX 4080, die danach langsamer war.",
                "One report of an RTX 4080 that was slower afterwards."
            ),
            Self::CardLostAfterSuspend => say!(
                lang,
                "Ein Bericht über eine Karte, die nach dem Standby ausfiel.",
                "One report of a card that failed after suspend."
            ),
            Self::BlankScreenAtBoot => say!(
                lang,
                "Berichte über fehlendes Bild oder Hänger beim Start.",
                "Reports of a blank screen or a hang at boot."
            ),
            Self::HibernationNotCovered => say!(
                lang,
                "Nach dem Ruhezustand (Hibernation) ist der Unlock weg.",
                "The unlock is gone after hibernation."
            ),
            Self::LaptopPowersCardOff => say!(
                lang,
                "Laptops schalten die Karte oft ganz ab. Dabei geht der Unlock ohne Meldung verloren.",
                "Laptops often power the card off. The unlock is then lost without a message."
            ),
            Self::DownloadsNotChecked => say!(
                lang,
                "Das Projekt prüft seine NVIDIA-Downloads hier nicht. Der Plan für Debian und Ubuntu prüft sie selbst mit den Prüfsummen aus den Arch- und RPM-Paketdateien des Projekts.",
                "The project does not check its NVIDIA downloads here. The plan for Debian and Ubuntu checks them itself with the sums from the project's Arch and RPM packaging."
            ),
            Self::HardwareDamageWarning => say!(
                lang,
                "Das Projekt warnt vor möglichen Hardwareschäden durch höhere Leistungsaufnahme.",
                "The project warns of possible hardware damage from higher power draw."
            ),
            Self::NoSuspendHandling => say!(
                lang,
                "Das Modul schaltet nach dem Standby nicht erneut frei.",
                "The module does not unlock again after suspend."
            ),
            Self::CardNotTestedUpstream => say!(
                lang,
                "Dieser Chip steht in der Tabelle, wurde vom Projekt aber nie getestet.",
                "This chip is in the table but was never tested by the project."
            ),
            Self::P2pLosesDataSilently => say!(
                lang,
                "Falsch eingerichtetes P2P kann Daten verlieren, obwohl der Treiber OK meldet. Nur nach einer Datenprüfung benutzen.",
                "P2P set up wrongly can lose data although the driver says OK. Use it only after a data check."
            ),
            Self::PassthroughWeakensDmaProtection => say!(
                lang,
                "iommu=pt schwächt den Schutz vor fremden DMA-Zugriffen.",
                "iommu=pt weakens the protection against foreign DMA access."
            ),
            Self::NvdriverNotForDesktop => say!(
                lang,
                "Das Projekt rät selbst vom täglichen Desktop-Einsatz ab.",
                "The project itself advises against daily desktop use."
            ),
            Self::NvdriverFreeze => say!(
                lang,
                "Ein Bericht über ein eingefrorenes System beim Laden (RTX 3060).",
                "One report of a frozen system on load (RTX 3060)."
            ),
            Self::DriverLicense => say!(
                lang,
                "NVIDIAs Treiberlizenz verbietet das Umgehen technischer Beschränkungen. Folgen für die Garantie sind ungeklärt.",
                "NVIDIA's driver license forbids bypassing technical limitations. Effects on the warranty are unclear."
            ),
        }
    }
}

impl Text for Proof {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::ReadFromUpstreamSources => say!(
                lang,
                "Diese Befehle stammen aus den Quellen der Projekte. Sie wurden nur gelesen und noch nie ausprobiert, weder auf einem Testrechner noch mit einer Karte.",
                "These commands come from the projects' sources. They were only read and never tried, neither on a test machine nor with a card."
            ),
            Self::BuiltOnTestMachine => say!(
                lang,
                "Auf einem Testrechner wurde nur der Bau geprüft: Die Pakete entstehen und das Modul lässt sich übersetzen. Installation, Start, Rückweg und Wirkung auf einer Karte wurden noch nie ausprobiert.",
                "Only the build was checked on a test machine: the packages are produced and the module compiles. Installation, boot, the way back and the effect on a card were never tried."
            ),
            Self::ConfirmedOnHardware => say!(
                lang,
                "Die Befehle wurden mit einer echten Karte ausprobiert.",
                "The commands were tried with a real card."
            ),
        }
    }
}

impl Text for StepKind {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::InstallBuildTools => say!(
                lang,
                "Werkzeuge zum Bauen installieren",
                "Install the build tools"
            ),
            Self::InstallKernelHeaders => say!(
                lang,
                "Die Header für den laufenden Kernel über die Paketverwaltung installieren",
                "Install the headers for the running kernel with the package manager"
            ),
            Self::EnrollSigningKey => say!(
                lang,
                "Secure Boot ist an: Den Schlüssel, mit dem DKMS Module signiert, mit mokutil eintragen und beim nächsten Start bestätigen. Ist er für den NVIDIA-Treiber schon eingetragen, ist nichts zu tun",
                "Secure Boot is on: enroll the key that DKMS signs modules with using mokutil and confirm it at the next boot. Nothing to do if it is already enrolled for the NVIDIA driver"
            ),
            Self::CreateSourceDir => say!(
                lang,
                "Ordner für den Quelltext anlegen",
                "Create the folder for the source"
            ),
            Self::FetchSource => say!(
                lang,
                "Quelltext des Projekts holen",
                "Fetch the project's source"
            ),
            Self::CheckoutPinnedCommit => say!(
                lang,
                "Den festgelegten Stand auswählen",
                "Select the pinned revision"
            ),
            Self::FetchInputs => say!(
                lang,
                "NVIDIA-Dateien herunterladen, die der Bau braucht (rund 370 MB). Daraus wird nur Firmware für den Unlock entnommen, der installierte Treiber bleibt und darf eine andere Version haben",
                "Download the NVIDIA files the build needs (about 370 MB). Only firmware for the unlock is taken from them, the installed driver stays and may have another version"
            ),
            Self::CheckInputs { dir } => say!(
                lang,
                "Prüfsummen der NVIDIA-Dateien vergleichen. Passt eine nicht, den Ordner {dir} löschen und von vorn beginnen, sonst wird die falsche Datei wieder benutzt",
                "Compare the checksums of the NVIDIA files. If one does not match, delete the folder {dir} and start over, otherwise the wrong file is used again"
            ),
            Self::BuildAndInstall => say!(
                lang,
                "Pakete bauen und installieren (fragt selbst nach dem Passwort). Dabei entstehen auch die Startabbilder neu. Modul und Firmware kommen hinein, deshalb sollten in /boot je Kernel gut 100 MB frei sein",
                "Build and install the packages (asks for the password itself). This also rebuilds the initramfs images. Module and firmware go into them, so /boot should have a good 100 MB free per kernel"
            ),
            Self::BuildByHand { url } => say!(
                lang,
                "Für diese Distribution gibt es kein fertiges Bauziel. Modul, Firmware und Startabbild nach der Anleitung einrichten: {url}",
                "There is no ready build target for this distribution. Set up module, firmware and initramfs following the instructions: {url}"
            ),
            Self::CheckModuleBuilt => say!(
                lang,
                "Prüfen, ob das Modul für den laufenden Kernel vorhanden ist",
                "Check that the module exists for the running kernel"
            ),
            Self::CreateBootDirectory => say!(
                lang,
                "Ordner für GRUB-Einstellungen anlegen, falls er fehlt",
                "Create the folder for GRUB settings if it is missing"
            ),
            Self::WriteBootFile { path } => say!(
                lang,
                "Startoption in {path} schreiben",
                "Write the boot option to {path}"
            ),
            Self::DeleteBootFile { path } => say!(
                lang,
                "Startoption löschen: {path}",
                "Delete the boot option: {path}"
            ),
            Self::UpdateBootLoader => {
                say!(lang, "Startmenü neu erzeugen", "Regenerate the boot menu")
            }
            Self::SetKernelOption { option } => say!(
                lang,
                "Kerneloption setzen: {option}",
                "Set the kernel option: {option}"
            ),
            Self::RemoveKernelOption { option } => say!(
                lang,
                "Kerneloption entfernen: {option}",
                "Remove the kernel option: {option}"
            ),
            Self::SetKernelOptionByHand { option } => say!(
                lang,
                "Im Bootloader genau diese Kerneloption eintragen und eine ältere mit demselben Namen ersetzen: {option}",
                "Set exactly this kernel option in the boot loader, replacing an older one of the same name: {option}"
            ),
            Self::RemoveKernelOptionByHand {
                option,
                path: Some(path),
            } => say!(
                lang,
                "Die Kerneloption {option} aus {path} entfernen",
                "Remove the kernel option {option} from {path}"
            ),
            Self::RemoveKernelOptionByHand { option, path: None } => say!(
                lang,
                "Die Kerneloption {option} aus der Konfiguration des Bootloaders entfernen, falls sie dort steht",
                "Remove the kernel option {option} from the boot loader configuration if it is there"
            ),
            Self::Reboot => say!(lang, "Rechner neu starten", "Restart the machine"),
            Self::RebootOnceWithOption { option } => say!(
                lang,
                "Neu starten, im Startmenü den Eintrag bearbeiten (bei GRUB mit der Taste e) und für diesen einen Start an die Kernelzeile anhängen: {option}",
                "Restart, edit the entry in the boot menu (key e in GRUB) and append this to the kernel line for this one boot: {option}"
            ),
            Self::RemovePackages => say!(
                lang,
                "Pakete des Projekts entfernen",
                "Remove the project's packages"
            ),
            Self::RecoverInBootMenu { option } => say!(
                lang,
                "Nur falls der Rechner nicht mehr startet: im Startmenü den Eintrag bearbeiten und {option}=… aus der Kernelzeile löschen",
                "Only if the machine no longer starts: edit the entry in the boot menu and delete {option}=… from the kernel line"
            ),
            Self::PowerOffFully => say!(
                lang,
                "Falls sich die Karte danach noch ungewöhnlich verhält: Rechner ganz ausschalten und vom Strom trennen. Der Unlock steht nur in Registern",
                "If the card still behaves oddly afterwards: power the machine off completely and unplug it. The unlock only lives in registers"
            ),
            Self::CheckKernelLog => say!(
                lang,
                "Meldungen des Unlock-Moduls ansehen",
                "Look at the messages of the unlock module"
            ),
            Self::CheckBoundDriver { pci } => say!(
                lang,
                "Prüfen, ob der Treiber an {pci} gebunden ist",
                "Check that the driver is bound to {pci}"
            ),
            Self::CheckAllCards => say!(
                lang,
                "Prüfen, ob alle Karten da sind",
                "Check that all cards are there"
            ),
            Self::CheckGpuErrors => say!(
                lang,
                "Nach Fehlern der Karte suchen. Hier soll nichts gefunden werden",
                "Search for card errors. This should find nothing"
            ),
            Self::ScanAgain => say!(
                lang,
                "Zustand im Programm neu einlesen",
                "Read the state again in the program"
            ),
            Self::MeasureTensorRate => say!(
                lang,
                "Tensor-Durchsatz messen. Erst das zeigt, ob der Unlock wirkt",
                "Measure the tensor throughput. Only this shows whether the unlock works"
            ),
            Self::EnableBarInFirmware => say!(
                lang,
                "Im BIOS/UEFI „Above 4G Decoding“ und „Resizable BAR“ einschalten",
                "Enable \"Above 4G Decoding\" and \"Resizable BAR\" in the BIOS/UEFI"
            ),
            Self::DisableBarInFirmware => say!(
                lang,
                "Im BIOS/UEFI „Resizable BAR“ ausschalten",
                "Disable \"Resizable BAR\" in the BIOS/UEFI"
            ),
            Self::CheckBarSize { pci } => say!(
                lang,
                "BAR1 von {pci} ansehen: zweite Zeile, Ende minus Anfang plus 1",
                "Look at BAR1 of {pci}: second line, end minus start plus 1"
            ),
            Self::InstallDriverVersion { version } => say!(
                lang,
                "Genau den NVIDIA-Treiber {version} installieren",
                "Install exactly the NVIDIA driver {version}"
            ),
            Self::BuildPatchedModules { url } => say!(
                lang,
                "Die gepatchten Kernelmodule nach der Anleitung bauen und installieren: {url} Sie landen unter kernel/drivers/video. Bei Ubuntu haben Module unter updates/dkms Vorrang, also auch die aus den Treiberpaketen. Die Anleitung nimmt NVIDIAs eigenen Installer. Danach das Startabbild neu erzeugen und mit „modinfo -F filename nvidia“ prüfen, welches Modul gilt. Bei Secure Boot müssen die Module zusätzlich signiert sein",
                "Build and install the patched kernel modules following the instructions: {url} They go to kernel/drivers/video. On Ubuntu, modules in updates/dkms take precedence, including those of the driver packages. The instructions use NVIDIA's own installer. Afterwards rebuild the initramfs and check with \"modinfo -F filename nvidia\" which module counts. With Secure Boot the modules must be signed as well"
            ),
            Self::RestoreStockModules => say!(
                lang,
                "Die gepatchten Module entfernen und den NVIDIA-Treiber der Distribution neu installieren",
                "Remove the patched modules and reinstall the distribution's NVIDIA driver"
            ),
            Self::PatchLibcuda { url } => say!(
                lang,
                "libcuda sichern und nach der Anleitung patchen: {url}",
                "Back up libcuda and patch it following the instructions: {url}"
            ),
            Self::RestoreLibcuda => say!(
                lang,
                "Die gesicherte libcuda zurückspielen, falls sie gepatcht wurde",
                "Restore the saved libcuda if it was patched"
            ),
            Self::CheckP2pMatrix => say!(
                lang,
                "P2P-Tabelle des Treibers ansehen. OK heißt nur angeboten",
                "Look at the driver's P2P table. OK only means offered"
            ),
            Self::CheckP2pData => say!(
                lang,
                "Ein Muster in beide Richtungen direkt kopieren und jedes Byte vergleichen. Vorher P2P nicht benutzen",
                "Copy a pattern directly in both directions and compare every byte. Do not use P2P before that"
            ),
            Self::FollowProjectDocs { url } if url == TURING_INPUTS_URL => say!(
                lang,
                "Achtung, der Bau von turing-unlock scheitert zurzeit: Eine festgelegte NVIDIA-Datei liegt nicht mehr im Archiv von CachyOS (Stand 30.12.2026). gpu-unlock deckt dieselben Karten ab. Nur weitermachen, wenn die Datei wieder abrufbar ist: {url}",
                "Note that building turing-unlock currently fails: a pinned NVIDIA file is no longer in the CachyOS archive (as of 2026-12-30). gpu-unlock covers the same cards. Only go on if the file is available again: {url}"
            ),
            Self::FollowProjectDocs { url } if url == P2P_CHIPS_URL => say!(
                lang,
                "Die Karten haben verschiedene Chips derselben Generation. Laut Berichten lehnt CUDA P2P dann ab, obwohl der Treiber OK meldet. Abhilfe je Programm: {url}",
                "The cards have different chips of the same generation. According to reports CUDA then refuses P2P although the driver says OK. Workaround per program: {url}"
            ),
            Self::FollowProjectDocs { url } => say!(
                lang,
                "Der Anleitung des Projekts folgen: {url}",
                "Follow the project's documentation: {url}"
            ),
        }
    }
}

/// The text of the kind, and what the command adds to it.
impl Text for Step {
    fn text(&self, lang: Lang) -> String {
        let last = self.command.as_ref().and_then(|c| c.argv.last());
        match (&self.kind, last.map(String::as_str)) {
            (StepKind::CheckP2pMatrix, Some("r")) => say!(
                lang,
                "P2P-Tabelle des Treibers für Lesezugriffe ansehen. OK heißt nur angeboten",
                "Look at the driver's P2P table for read access. OK only means offered"
            ),
            (StepKind::CheckP2pMatrix, Some("w")) => say!(
                lang,
                "P2P-Tabelle des Treibers für Schreibzugriffe ansehen. OK heißt nur angeboten",
                "Look at the driver's P2P table for write access. OK only means offered"
            ),
            (kind, _) => kind.text(lang),
        }
    }
}

impl Text for PlanError {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::UnknownCard => say!(
                lang,
                "Diese Karte steht nicht im Bericht.",
                "This card is not in the report."
            ),
            Self::UnknownPair => say!(
                lang,
                "Dieses Kartenpaar steht nicht im Bericht.",
                "This pair of cards is not in the report."
            ),
            Self::UnknownUnlock => say!(
                lang,
                "Diesen Unlock gibt es für die Karte nicht.",
                "The card has no such unlock."
            ),
            Self::NotAvailable { reason } => {
                let why = reason.text(lang);
                say!(lang, "Nicht verfügbar: {why}", "Not available: {why}")
            }
            Self::Conflict { other } => {
                let other = other.text(lang);
                say!(
                    lang,
                    "Für diese Karte ist schon „{other}“ eingetragen. Das zuerst ausschalten.",
                    "\"{other}\" is already set for this card. Switch that off first."
                )
            }
            Self::NothingToDo => say!(
                lang,
                "Es ist nichts zu ändern.",
                "There is nothing to change."
            ),
            Self::BadSourceDir => say!(
                lang,
                "Der Ordner für den Quelltext muss ein absoluter Pfad ohne Leer- und Sonderzeichen sein.",
                "The source folder must be an absolute path without spaces or special characters."
            ),
        }
    }
}

impl Text for Rejection {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::UnknownCard => say!(
                lang,
                "Diese Karte steht nicht im Bericht.",
                "This card is not in the report."
            ),
            Self::UnknownPair => say!(
                lang,
                "Dieses Kartenpaar steht nicht im Bericht.",
                "This pair of cards is not in the report."
            ),
            Self::InvalidValue => say!(
                lang,
                "Der Messwert ist ungültig.",
                "The measured value is invalid."
            ),
            Self::OtherBoot => say!(
                lang,
                "Die Messung stammt nicht aus dem laufenden Systemstart.",
                "The measurement is not from the current boot."
            ),
            Self::BeforeLastSuspend => say!(
                lang,
                "Die Messung ist älter als der letzte Standby.",
                "The measurement is older than the last suspend."
            ),
            Self::SuspendUnknown => say!(
                lang,
                "Es lässt sich nicht feststellen, ob der Rechner seit der Messung im Standby war.",
                "It cannot be determined whether the machine was suspended since the measurement."
            ),
            Self::PairNotOffered => say!(
                lang,
                "Der Treiber bietet für dieses Paar kein P2P an. Die Kopie lief also über einen anderen Weg.",
                "The driver offers no P2P for this pair, so the copy took another way."
            ),
        }
    }
}

impl Text for Phase {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Apply => say!(lang, "Einrichten", "Set up"),
            Self::Verify => say!(lang, "Nach dem Neustart prüfen", "Check after the restart"),
            Self::Undo => say!(lang, "Rückweg", "Way back"),
        }
    }
}

pub(crate) enum Label {
    Hurdles,
    Cautions,
    Continue,
    NotAsRoot,
}

impl Text for Label {
    fn text(&self, lang: Lang) -> String {
        match self {
            Self::Hurdles => say!(lang, "Vorher zu klären:", "To be cleared first:"),
            Self::Cautions => say!(lang, "Bekannte Risiken:", "Known risks:"),
            Self::Continue => say!(
                lang,
                "Weiter mit Enter, Abbruch mit Strg+C:",
                "Enter to continue, Ctrl+C to abort:"
            ),
            Self::NotAsRoot => say!(
                lang,
                "Bitte als normaler Benutzer starten, sudo wird bei Bedarf aufgerufen.",
                "Please start as a normal user, sudo is called where needed."
            ),
        }
    }
}
