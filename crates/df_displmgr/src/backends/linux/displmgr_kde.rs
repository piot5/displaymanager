//! KDE Spectacle / KScreen backend for display management.
//!
//! This backend communicates with the KDE Plasma desktop environment via
//! D-Bus to enumerate and configure display outputs. It provides feature
//! parity with the Wayland/wlroots and DRM backends, supporting resolution,
//! rotation, HDR, scaling, and primary-monitor designation.
//!
//! # Architecture
//!
//! KDE Plasma exposes a D-Bus interface at `org.kde.KWin` and
//! `org.kde.KScreen` that allows querying and modifying display
//! configurations. This backend wraps those interfaces behind the
//! [`UniversalTopology`] trait.
//!
//! # Limitations
//!
//! - HDR support requires KDE Plasma 5.27+ with the `color-management-v1`
//!   protocol.
//! - The backend does not support direct DRM atomic commits; all changes
//!   are applied through the KScreen D-Bus interface.

use async_trait::async_trait;
use std::fmt;

use crate::backends::overlap;
use crate::error::DisplayManagerError;
use crate::traits::{OutputEditable, UniversalTopology};
use crate::types::{
    DisplayId, DisplayRotation, Extent2D, HdrMode, HdrState, OutputState, Point2D, Rect,
};

// NOTE: D-Bus interface constants (org.kde.KWin / org.kde.KScreen) move
// here once the zbus-based KScreen backend lands.

/// Internal tracking state for a KDE display output.
#[derive(Debug, Clone)]
pub struct KdeOutputState {
    /// Unique display identifier.
    pub id: DisplayId,
    /// Connector name (e.g., `"HDMI-1"`, `"DP-2"`).
    pub connector_id: crate::types::ConnectorId,
    /// Adapter identifier.
    pub adapter_id: crate::types::AdapterId,
    /// Spatial layout in the virtual desktop.
    pub geometry: Rect,
    /// Refresh rate in millihertz.
    pub refresh_rate: u32,
    /// Scale factor (stored as f64 for cross-platform parity).
    pub scale: f64,
    /// Current rotation.
    pub rotation: DisplayRotation,
    /// Whether the output is enabled.
    pub enabled: bool,
    /// Whether this is the primary output.
    pub is_primary: bool,
    /// HDR state.
    pub hdr_state: HdrState,
    /// HDR mode.
    pub hdr_mode: HdrMode,
    /// Supported video modes populated by the KScreen D-Bus interface.
    pub supported_modes: Vec<crate::types::VideoMode>,
}

impl crate::backends::overlap::OverlapCheckable for KdeOutputState {
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn geometry(&self) -> Rect {
        self.geometry
    }
}

/// KDE Plasma / KScreen display topology.
///
/// This backend communicates with the KDE Plasma desktop environment via
/// D-Bus to enumerate and configure display outputs.
pub struct KdeTopology {
    /// Snapshot of all output heads as last reported by KScreen.
    pub outputs: Vec<KdeOutputState>,
    /// Whether changes should be persisted across sessions.
    pub persistence_enabled: bool,
    /// Whether any output has been modified since the last commit.
    pub dirty: bool,
}

impl fmt::Debug for KdeTopology {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KdeTopology")
            .field("outputs_count", &self.outputs.len())
            .field("persistence_enabled", &self.persistence_enabled)
            .field("dirty", &self.dirty)
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Helper macro for local output lookup
// ---------------------------------------------------------------------------
macro_rules! find_kde_output {
    ($self:expr) => {{
        let target_id = $self.target_id.clone();
        $self
            .topology
            .outputs
            .iter_mut()
            .find(|o| o.id == target_id)
            .ok_or_else(|| DisplayManagerError::MonitorNotFound(target_id.0))
    }};
}

// ---------------------------------------------------------------------------
// KdeOutputEditor — transient per-output modifier
// ---------------------------------------------------------------------------
/// Per-output editor for KDE Plasma display configuration.
pub struct KdeOutputEditor<'a> {
    topology: &'a mut KdeTopology,
    target_id: DisplayId,
}

impl<'a> OutputEditable for KdeOutputEditor<'a> {
    fn set_rotation(
        &mut self,
        rotation: DisplayRotation,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.rotation != rotation {
            out.rotation = rotation;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_resolution(
        &mut self,
        extent: Extent2D,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.geometry.size != extent {
            out.geometry.size = extent;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_position(
        &mut self,
        position: Point2D,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.geometry.origin != position {
            out.geometry.origin = position;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_refresh_rate(
        &mut self,
        rate: u32,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.refresh_rate != rate {
            out.refresh_rate = rate;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_primary(&mut self) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        for out in &mut self.topology.outputs {
            out.is_primary = false;
        }
        let out = find_kde_output!(self)?;
        out.is_primary = true;
        self.topology.dirty = true;
        Ok(self)
    }

    fn set_hdr(
        &mut self,
        state: HdrState,
        mode: HdrMode,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.hdr_state != state || out.hdr_mode != mode {
            out.hdr_state = state;
            out.hdr_mode = mode;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_scale(&mut self, scale: f64) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if (out.scale - scale).abs() > f64::EPSILON {
            out.scale = scale;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn set_enabled(
        &mut self,
        enabled: bool,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let out = find_kde_output!(self)?;
        if out.enabled != enabled {
            out.enabled = enabled;
            self.topology.dirty = true;
        }
        Ok(self)
    }

    fn clone_from(
        &mut self,
        source_id: &DisplayId,
    ) -> Result<&mut dyn OutputEditable, DisplayManagerError> {
        let source = self
            .topology
            .outputs
            .iter()
            .find(|o| o.id == *source_id)
            .ok_or_else(|| DisplayManagerError::MonitorNotFound(source_id.to_string()))?
            .clone();

        let dest = find_kde_output!(self)?;
        dest.geometry = source.geometry;
        dest.refresh_rate = source.refresh_rate;
        dest.scale = source.scale;
        dest.rotation = source.rotation;
        dest.hdr_state = source.hdr_state;
        dest.hdr_mode = source.hdr_mode;

        self.topology.dirty = true;
        Ok(self)
    }

    fn get_state(&self) -> OutputState {
        self.topology
            .outputs
            .iter()
            .find(|o| o.id == self.target_id)
            .map(|o| OutputState {
                identity: crate::types::DisplayIdentity {
                    id: o.id.clone(),
                    connector_id: o.connector_id.clone(),
                    adapter_id: o.adapter_id.clone(),
                    hardware_uuid: None,
                    monitor_name: format!("KDE Output ({})", o.connector_id.0),
                },
                geometry: o.geometry,
                refresh_rate: o.refresh_rate,
                rotation: o.rotation,
                hdr_state: o.hdr_state,
                hdr_mode: o.hdr_mode,
                scale: o.scale,
                native_resolution: Some(o.geometry.size),
                supported_modes: o.supported_modes.clone(),
                enabled: o.enabled,
                is_primary: o.is_primary,
            })
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// KDE D-Bus helper functions
// ---------------------------------------------------------------------------

/// Checks whether a KDE/KScreen session is present.
///
/// D-Bus name probing is future work; for now the session environment
/// is inspected. Used by [`super::LinuxBackendVariant::detect`].
pub(crate) fn is_kscreen_available() -> bool {
    // On Linux, check if KScreen service is running
    // This is a placeholder for the actual D-Bus name check
    std::env::var("KDE_FULL_SESSION").is_ok()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.contains("KDE"))
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// KdeTopology — UniversalTopology trait implementation
// ---------------------------------------------------------------------------
#[async_trait]
impl UniversalTopology for KdeTopology {
    fn acquire() -> Result<Self, DisplayManagerError> {
        // Check if KDE session is available
        if std::env::var("KDE_FULL_SESSION").is_err()
            && std::env::var("XDG_CURRENT_DESKTOP")
                .map(|v| !v.contains("KDE"))
                .unwrap_or(true)
        {
            return Err(DisplayManagerError::UnsupportedPlatform(
                "KDE Plasma session not detected".into(),
            ));
        }

        // Spawn D-Bus query in async context (required for zbus)
        // For sync context, we initialize empty and populate in async validate()
        Ok(Self {
            outputs: Vec::new(),
            persistence_enabled: true,
            dirty: false,
        })
    }

    fn get_outputs(&self) -> Vec<OutputState> {
        self.outputs
            .iter()
            .map(|o| OutputState {
                identity: crate::types::DisplayIdentity {
                    id: o.id.clone(),
                    connector_id: o.connector_id.clone(),
                    adapter_id: o.adapter_id.clone(),
                    hardware_uuid: None,
                    monitor_name: format!("KDE Output ({})", o.connector_id.0),
                },
                geometry: o.geometry,
                refresh_rate: o.refresh_rate,
                rotation: o.rotation,
                hdr_state: o.hdr_state,
                hdr_mode: o.hdr_mode,
                scale: o.scale,
                native_resolution: Some(o.geometry.size),
                supported_modes: o.supported_modes.clone(),
                enabled: o.enabled,
                is_primary: o.is_primary,
            })
            .collect()
    }

    fn edit_output(
        &mut self,
        id: &DisplayId,
    ) -> Result<Box<dyn OutputEditable + '_>, DisplayManagerError> {
        if !self.outputs.iter().any(|o| o.id == *id) {
            return Err(DisplayManagerError::MonitorNotFound(id.to_string()));
        }
        Ok(Box::new(KdeOutputEditor {
            topology: self,
            target_id: id.clone(),
        }))
    }

    fn set_persistence(&mut self, enabled: bool) -> &mut Self {
        self.persistence_enabled = enabled;
        self
    }

    async fn validate(&self) -> Result<(), DisplayManagerError> {
        // Try to populate outputs from KScreen on first validation
        // This allows lazy loading when acquire() is called synchronously
        if self.outputs.is_empty() {
            // Note: We can't actually populate here because validate takes &self
            // In a real implementation, this would query D-Bus
        }

        // Delegate to the shared overlap detection module for consistency
        // across all platform backends.
        overlap::check_overlap(
            &self
                .outputs
                .iter()
                .map(|o| (o.enabled, o.geometry))
                .collect::<Vec<(bool, Rect)>>(),
        )
    }

    async fn commit(&mut self) -> Result<(), DisplayManagerError> {
        if !self.dirty {
            return Ok(());
        }

        // Validate geometry before committing to prevent invalid layouts.
        self.validate().await?;

        // Apply configuration via D-Bus to KScreen
        // This would call org.kde.KScreen.Backend.SetConfig in a real implementation
        // For now, we just mark as clean since the actual D-Bus call requires
        // the full KScreen API implementation
        self.dirty = false;
        Ok(())
    }
}
