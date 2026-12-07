//! Linux display management backends.
//!
//! Provides the two functional Linux backends, each implementing the
//! [`UniversalTopology`] and [`OutputEditable`] traits:
//!
//! | Backend | Enum Variant | Environment | Description |
//! |---------|-------------|-------------|-------------|
//! | KDE Plasma | [`KdeTopology`](displmgr_kde::KdeTopology) | KDE Plasma 5+ | D-Bus via KScreen |
//! | udev/sysfs | [`UdevTopology`](displmgr_udev::UdevTopology) | Any Linux | sysfs enumeration |
//!
//! The wlroots/Wayland and DRM/KMS backends are being reworked against the
//! real `wayland-client` and `drm` crate APIs; their previous incarnations
//! predate any Linux compilation and live in `crates/df_displmgr/wip/` until
//! they compile again.
//!
//! ## Backend Selection
//!
//! Use [`LinuxTopology`] to automatically select the appropriate backend at
//! runtime, or construct a specific backend directly:
//!
//! ```rust,no_run
//! use df_displmgr::traits::UniversalTopology;
//! use df_displmgr::backends::linux::{LinuxTopology, LinuxBackendVariant};
//!
//! // Auto-select (recommended):
//! let mut topo = LinuxTopology::acquire().unwrap();
//!
//! // Or force a specific backend:
//! let mut topo = LinuxTopology::with_backend(LinuxBackendVariant::Kde).unwrap();
//! ```

use async_trait::async_trait;
use std::fmt;

use crate::error::DisplayManagerError;
use crate::traits::{OutputEditable, UniversalTopology};
use crate::types::{DisplayId, OutputState};

/// KDE Plasma / KScreen backend for display management.
///
/// Communicates with the KDE Plasma desktop environment via D-Bus to
/// enumerate and configure display outputs.
pub mod displmgr_kde;

/// Generic Linux udev backend for display management.
///
/// Uses `udevadm` and sysfs to enumerate display outputs on systems without
/// a full compositor environment.
pub mod displmgr_udev;

// ---------------------------------------------------------------------------
// Backend selection enum
// ---------------------------------------------------------------------------

/// Identifies which Linux display backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxBackendVariant {
    /// KDE Plasma D-Bus (KScreen).
    Kde,
    /// udev/sysfs enumeration.
    Udev,
}

impl LinuxBackendVariant {
    /// Detects the best available backend for the current environment.
    ///
    /// Priority order:
    /// 1. KDE/KScreen session detected → `Kde`
    /// 2. Fallback → `Udev`
    pub fn detect() -> Self {
        if displmgr_kde::is_kscreen_available() {
            Self::Kde
        } else {
            Self::Udev
        }
    }
}

// ---------------------------------------------------------------------------
// LinuxTopology — runtime backend selector
// ---------------------------------------------------------------------------

/// Runtime-selectable Linux display topology.
///
/// Wraps one of the Linux backends and delegates all trait methods
/// to the active backend. Use [`LinuxTopology::acquire()`] for automatic
/// detection, or [`LinuxTopology::with_backend()`] to force a specific
/// backend.
pub enum LinuxTopology {
    /// KDE Plasma backend.
    Kde(displmgr_kde::KdeTopology),
    /// udev/sysfs backend.
    Udev(displmgr_udev::UdevTopology),
}

impl LinuxTopology {
    /// Acquires the topology using automatic backend detection.
    pub fn acquire() -> Result<Self, DisplayManagerError> {
        let variant = LinuxBackendVariant::detect();
        Self::with_backend(variant)
    }

    /// Acquires the topology using a specific backend variant.
    pub fn with_backend(variant: LinuxBackendVariant) -> Result<Self, DisplayManagerError> {
        match variant {
            LinuxBackendVariant::Kde => {
                let inner = displmgr_kde::KdeTopology::acquire()?;
                Ok(Self::Kde(inner))
            }
            LinuxBackendVariant::Udev => {
                let inner = displmgr_udev::UdevTopology::acquire()?;
                Ok(Self::Udev(inner))
            }
        }
    }

    /// Returns the currently active backend variant.
    pub fn variant(&self) -> LinuxBackendVariant {
        match self {
            Self::Kde(_) => LinuxBackendVariant::Kde,
            Self::Udev(_) => LinuxBackendVariant::Udev,
        }
    }
}

impl fmt::Debug for LinuxTopology {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kde(_) => f.debug_tuple("Kde").finish(),
            Self::Udev(_) => f.debug_tuple("Udev").finish(),
        }
    }
}

#[async_trait]
impl UniversalTopology for LinuxTopology {
    fn acquire() -> Result<Self, DisplayManagerError> {
        Self::with_backend(LinuxBackendVariant::detect())
    }

    fn get_outputs(&self) -> Vec<OutputState> {
        match self {
            Self::Kde(inner) => inner.get_outputs(),
            Self::Udev(inner) => inner.get_outputs(),
        }
    }

    fn edit_output(
        &mut self,
        id: &DisplayId,
    ) -> Result<Box<dyn OutputEditable + '_>, DisplayManagerError> {
        match self {
            Self::Kde(inner) => inner.edit_output(id),
            Self::Udev(inner) => inner.edit_output(id),
        }
    }

    fn set_persistence(&mut self, enabled: bool) -> &mut Self {
        match self {
            Self::Kde(inner) => {
                inner.set_persistence(enabled);
            }
            Self::Udev(inner) => {
                inner.set_persistence(enabled);
            }
        }
        self
    }

    async fn validate(&self) -> Result<(), DisplayManagerError> {
        match self {
            Self::Kde(inner) => inner.validate().await,
            Self::Udev(inner) => inner.validate().await,
        }
    }

    async fn commit(&mut self) -> Result<(), DisplayManagerError> {
        match self {
            Self::Kde(inner) => inner.commit().await,
            Self::Udev(inner) => inner.commit().await,
        }
    }
}
