//! The result of a scan. Plain data, stable under serde.

use crate::pci::Generation;
use crate::upstream::Unlocker;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    /// Seconds since the Unix epoch, taken from [`crate::Sources::taken_at`].
    pub taken_at: u64,
    pub host: Host,
    pub cards: Vec<Card>,
    pub pairs: Vec<Pair>,
}

impl Report {
    /// Accepts every address form that [`crate::normalize_pci`] knows.
    pub fn card(&self, pci: &str) -> Option<&Card> {
        let pci = crate::normalize_pci(pci)?;
        self.cards.iter().find(|c| c.pci == pci)
    }

    /// The order of the two addresses does not matter.
    pub fn pair(&self, a: &str, b: &str) -> Option<&Pair> {
        let at = self.pair_index(a, b)?;
        self.pairs.get(at)
    }

    pub(crate) fn pair_index(&self, a: &str, b: &str) -> Option<usize> {
        let (a, b) = (crate::normalize_pci(a)?, crate::normalize_pci(b)?);
        self.pairs
            .iter()
            .position(|p| (p.a == a && p.b == b) || (p.a == b && p.b == a))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub kernel: String,
    pub distribution: Distribution,
    pub boot_method: BootMethod,
    pub secure_boot: SecureBoot,
    pub iommu: Iommu,
    pub kernel_log: LogAccess,
    pub boot_id: Option<String>,
    /// Successful suspends of this boot as counted by the kernel.
    pub suspend_count: Option<u64>,
    /// Last suspend or hibernation found in the kernel log.
    pub last_sleep: Option<Sleep>,
    /// Whether the build directory for the running kernel exists.
    pub kernel_headers: bool,
    pub modules: Vec<Module>,
    /// Every place that names cards for an unlock module.
    pub targets: Vec<TargetSetting>,
    /// Entries the unlock modules ignore, such as short addresses.
    pub invalid_targets: Vec<InvalidTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distribution {
    /// `ID` from os-release.
    pub id: String,
    pub family: Family,
    /// ostree based systems have a read-only `/usr`; packages install differently.
    pub image_based: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Debian,
    Fedora,
    Arch,
    Other,
}

/// How kernel options are set on this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BootMethod {
    /// Own file in `/etc/default/grub.d`.
    GrubDropIn,
    Grubby,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecureBoot {
    On,
    Off,
    NoUefi,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Iommu {
    Off,
    Passthrough,
    Translated,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogAccess {
    Readable,
    /// The log came back without a single kernel line, which means missing
    /// permission: a running kernel always has some.
    NoPermission,
    NotAvailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sleep {
    pub kind: SleepKind,
    pub time: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SleepKind {
    Suspend,
    Hibernation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    pub name: String,
    pub loaded: bool,
    /// A module file for the running kernel exists.
    pub built: bool,
    pub version: Option<String>,
    pub parameters: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSetting {
    pub unlocker: Unlocker,
    pub place: TargetPlace,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetPlace {
    /// `/sys/module/<module>/parameters/targets`, in effect for this boot.
    ModuleParameter,
    /// `/proc/cmdline`, in effect for this boot.
    CommandLine,
    /// A boot configuration file, in effect from the next boot.
    File { path: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvalidTarget {
    pub unlocker: Unlocker,
    pub entry: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// sysfs form, for example `0000:01:00.0`.
    pub pci: String,
    pub vendor: u16,
    pub device: u16,
    pub name: Option<String>,
    pub chip: Option<String>,
    pub generation: Generation,
    pub mobile: bool,
    pub boot_display: bool,
    /// Kernel module behind the bound driver.
    pub module: Option<String>,
    pub driver: DriverKind,
    pub driver_version: Option<String>,
    pub bar1_bytes: Option<u64>,
    pub bar1_max_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
    /// Last measurement accepted by [`crate::apply_tensor_measurement`], also
    /// for cards without any unlock.
    pub tensor_rate: Option<TensorRate>,
    /// Empty for cards of other vendors.
    pub unlocks: Vec<Unlock>,
}

impl Card {
    pub fn unlock(&self, id: UnlockId) -> Option<&Unlock> {
        self.unlocks.iter().find(|u| u.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriverKind {
    NvidiaOpen,
    NvidiaProprietary,
    /// The `nvidia` module is bound but does not say which flavour it is.
    NvidiaUnknown,
    /// nvdriver, module `nvidia_rs`.
    Nvdriver,
    Nouveau,
    Nova,
    Vfio,
    Amdgpu,
    Xe,
    I915,
    Other {
        name: String,
    },
    None,
}

impl DriverKind {
    pub fn is_nvidia(&self) -> bool {
        matches!(
            self,
            Self::NvidiaOpen | Self::NvidiaProprietary | Self::NvidiaUnknown
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TensorRate {
    pub ratio: f64,
    pub rate: Rate,
    pub time: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    Throttled,
    Unclear,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnlockId {
    GpuUnlock,
    TuringUnlock,
    ResizableBar,
    NvdriverTensor,
    NvdriverNvenc,
    NvdriverTpc,
    NvdriverP2p,
    NvdriverResizableBar,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unlock {
    pub id: UnlockId,
    pub availability: Availability,
    pub state: State,
    pub evidence: Vec<Evidence>,
    pub after_suspend: AfterSuspend,
    pub hurdles: Vec<Hurdle>,
    pub cautions: Vec<Caution>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Availability {
    Yes { maturity: Maturity },
    No { reason: NoReason },
    Unknown { reason: UnknownReason },
}

impl Availability {
    pub fn is_yes(&self) -> bool {
        matches!(self, Self::Yes { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Maturity {
    Stable,
    Experimental,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoReason {
    GenerationUnsupported,
    NotInTable,
    BarNotResizable,
    /// Needs nvdriver bound to the card.
    NvdriverNotBound,
    /// The route is for NVIDIA's open modules, but nvdriver is bound.
    NvdriverBound,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum UnknownReason {
    LogUnreadable,
    NotConfirmedAfterSuspend,
    ParameterUnreadable { name: String },
    NoResizeInformation,
    VramSizeUnknown,
    BarSizeUnknown,
    NvidiaSmiMissing,
    MatrixIncomplete,
    DriverReportsUnknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum State {
    NotPresent,
    InstalledNotRequested,
    /// A parameter asks for it. Says nothing about success.
    Requested,
    /// Kernel or driver reported success for this boot.
    Reported,
    Measured {
        ratio: f64,
        rate: Rate,
    },
    /// `errno` as logged, so usually negative.
    Failed {
        errno: Option<i32>,
    },
    LostAfterResume,
    Unknown {
        reason: UnknownReason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AfterSuspend {
    NoSuspendSeen,
    Confirmed,
    NotConfirmed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub source: Source,
    /// Seconds since the Unix epoch, where the source has a time.
    pub time: Option<u64>,
    /// Shortened, without control characters and without the host name.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    KernelLog,
    ModuleParameter { module: String },
    CommandLine,
    BootFile { path: String },
    PciResource,
    NvdriverInformation,
    NvidiaSmi,
    Measurement,
}

/// Something to fix before the unlock can work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Hurdle {
    ConflictingUnlock {
        other: UnlockId,
    },
    SecureBootOn,
    KernelHeadersMissing,
    /// Upstream has open reports of failing builds from this version on.
    KernelTooNew {
        kernel: String,
    },
    DistributionWithoutPackage,
    ImageBasedSystem,
    /// The Debian package of turing-unlock has no dracut configuration.
    DracutNotCovered,
    NotBoundToNvidia,
    ModuleNotBuiltForKernel,
    ModuleNotLoaded,
    RebootPending,
    InvalidTarget {
        entry: String,
    },
    LogUnreadable,
    /// nvdriver only opens the rate if the registers are already unlocked.
    TensorRegistersLocked,
    BarTooSmall {
        pci: String,
        bar1_bytes: u64,
        vram_bytes: u64,
    },
    BarSizeUnknown {
        pci: String,
    },
    IommuTranslates,
    IommuUnknown,
    DriverNotOpen {
        pci: String,
    },
    DriverVersionMismatch {
        found: Option<String>,
        needed: String,
    },
    MixedGenerations,
}

/// A known risk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caution {
    pub kind: CautionKind,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CautionKind {
    HardCrashes,
    HardRebootWithTwoCards,
    SilentWrongResults,
    SlowerAfterUnlock,
    CardLostAfterSuspend,
    BlankScreenAtBoot,
    HibernationNotCovered,
    LaptopPowersCardOff,
    DownloadsNotChecked,
    HardwareDamageWarning,
    NoSuspendHandling,
    CardNotTestedUpstream,
    P2pLosesDataSilently,
    PassthroughWeakensDmaProtection,
    NvdriverNotForDesktop,
    NvdriverFreeze,
    DriverLicense,
}

impl From<CautionKind> for Caution {
    fn from(kind: CautionKind) -> Self {
        Self {
            kind,
            url: kind.url().into(),
        }
    }
}

impl CautionKind {
    pub fn url(self) -> &'static str {
        match self {
            Self::HardCrashes => "https://github.com/Zagitta/gpu-unlock/issues/137",
            Self::HardRebootWithTwoCards => "https://github.com/Zagitta/gpu-unlock/issues/407",
            Self::SilentWrongResults => "https://github.com/Zagitta/gpu-unlock/issues/397",
            Self::SlowerAfterUnlock => "https://github.com/Zagitta/gpu-unlock/issues/382",
            Self::CardLostAfterSuspend => "https://github.com/Zagitta/gpu-unlock/issues/311",
            Self::BlankScreenAtBoot => "https://github.com/Zagitta/gpu-unlock/issues/400",
            Self::HibernationNotCovered => {
                "https://github.com/Zagitta/gpu-unlock#boot-flow-and-opt-in"
            }
            Self::LaptopPowersCardOff => "https://github.com/Zagitta/gpu-unlock#supported-gpus",
            Self::DownloadsNotChecked => "https://github.com/Zagitta/gpu-unlock/pull/406",
            Self::HardwareDamageWarning | Self::NoSuspendHandling | Self::CardNotTestedUpstream => {
                "https://github.com/nlzy/turing-unlock"
            }
            Self::P2pLosesDataSilently => {
                "https://github.com/Cinderella-Man/how-to-enable-p2p-on-nvidia-gpus/blob/main/docs/compatibility.md#ok-is-not-proof"
            }
            Self::PassthroughWeakensDmaProtection => crate::upstream::P2P_URL,
            Self::NvdriverNotForDesktop => crate::upstream::NVDRIVER_URL,
            Self::NvdriverFreeze => "https://github.com/nvdriver/nvdriver/issues/164",
            Self::DriverLicense => "https://www.nvidia.com/en-us/drivers/geforce-license/",
        }
    }
}

impl Hurdle {
    /// Like [`Hurdle::url`], for a hurdle found on an unlock of a card. A small
    /// memory window is a different matter there than between two cards.
    pub fn url_for(&self, id: UnlockId) -> Option<&'static str> {
        match (self, id) {
            (Self::BarTooSmall { .. }, UnlockId::ResizableBar | UnlockId::NvdriverResizableBar) => {
                Some(crate::upstream::BAR_URL)
            }
            _ => self.url(),
        }
    }

    /// Where upstream describes the problem, if it does. A small memory window
    /// counts as a problem of P2P here, see [`Hurdle::url_for`].
    pub fn url(&self) -> Option<&'static str> {
        Some(match self {
            Self::KernelTooNew { .. } => "https://github.com/Zagitta/gpu-unlock/issues/417",
            Self::SecureBootOn => {
                "https://github.com/Zagitta/gpu-unlock/discussions/238#discussioncomment-19325047"
            }
            Self::InvalidTarget { .. } => {
                "https://github.com/Zagitta/gpu-unlock#boot-flow-and-opt-in"
            }
            Self::TensorRegistersLocked => "https://github.com/nvdriver/nvdriver/issues/449",
            Self::BarTooSmall { .. }
            | Self::IommuTranslates
            | Self::DriverVersionMismatch { .. } => crate::upstream::P2P_URL,
            Self::MixedGenerations => crate::upstream::P2P_GUIDE_URL,
            _ => return None,
        })
    }
}

/// Two NVIDIA cards, `a` before `b` in address order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub a: String,
    pub b: String,
    pub state: P2pState,
    pub evidence: Vec<Evidence>,
    pub routes: Vec<P2pRoute>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum P2pState {
    /// `code` as printed by the driver, for example `GNS` or `CNS`.
    NotOffered {
        code: String,
    },
    /// The driver says OK. That is not a proof that data arrives.
    OfferedUnverified,
    Verified {
        gb_per_s: f64,
    },
    DataMismatch,
    Unknown {
        reason: UnknownReason,
    },
}

/// One way to get P2P between the two cards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct P2pRoute {
    pub id: P2pRouteId,
    pub availability: Availability,
    /// Driver options ask for P2P. Says nothing about success.
    pub requested: bool,
    pub hurdles: Vec<Hurdle>,
    pub cautions: Vec<Caution>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum P2pRouteId {
    PatchedOpenModules,
    Nvdriver,
}
