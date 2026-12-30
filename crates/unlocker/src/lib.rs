//! Detects NVIDIA GPU unlocks per card on Linux and describes how to install or
//! undo them.
//!
//! [`scan`] reads [`Sources`] and returns a [`Report`]. [`plan`] returns steps
//! as data, [`render_script`] turns them into a shell script. Nothing in this
//! crate changes the system.

mod klog;
mod measure;
mod p2p;
mod pci;
mod plan;
mod report;
mod scan;
mod script;
mod sources;
mod targets;
pub mod text;
pub mod upstream;

pub use measure::*;
pub use pci::{Chip, Generation, chip_of, normalize_pci};
pub use plan::*;
pub use report::*;
pub use scan::scan;
pub use script::{Phase, quote, render_command, render_script, render_steps};
pub use sources::{JOURNAL, SMI_P2P_READ, SMI_P2P_WRITE, SMI_QUERY, Sources};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
