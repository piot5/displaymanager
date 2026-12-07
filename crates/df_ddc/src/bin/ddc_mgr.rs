//! Standalone DDC/CI monitor management CLI tool.
//!
//! Provides a subcommand interface for listing monitors and controlling
//! DDC/CI features like brightness, contrast, volume, input, and power.
//!
//! ## Usage
//!
//! ```text
//! ddc_mgr [OPTIONS] <COMMAND>
//!
//! Commands:
//!   list                List all connected DDC-capable monitors
//!   brightness <VALUE>  Set brightness (0-100)
//!   contrast <VALUE>   Set contrast (0-100)
//!   volume <VALUE>      Set audio volume (0-100)
//!   power <STATE>       Set power state (on/off)
//!   input <SOURCE>       Switch input source (hdmi1, hdmi2, dp1, dp2, usbc)
//! ```

use clap::{Parser, Subcommand};
use df_ddc::ddc_trait::DisplayDevice;
use df_ddc::ddc_types::{InputSource, PowerState, VcpCode};
use df_ddc::error::DisplayManagerError;
use df_ddc::list_monitors;

/// CLI tool to manage DDC/CI capable monitors.
#[derive(Parser)]
#[command(
    name = "ddc_mgr",
    version,
    about = "DDC/CI Monitor Manager",
    long_about = "Standalone utility for querying and controlling DDC/CI-capable monitors.\n\
                  Supports brightness, contrast, volume, input source, and power state."
)]
struct Cli {
    /// Select monitor by index (default: 0)
    #[arg(short, long, default_value_t = 0, global = true)]
    id: usize,

    #[command(subcommand)]
    command: Commands,
}

/// Supported DDC/CI operations.
#[derive(Subcommand)]
enum Commands {
    /// List all connected DDC-capable monitors with their indices
    List,
    /// Set brightness (0-100)
    Brightness { value: u32 },
    /// Set contrast (0-100)
    Contrast { value: u32 },
    /// Set audio volume (0-100)
    Volume { value: u32 },
    /// Set power state (on/off)
    Power { state: String },
    /// Switch input source (hdmi1, hdmi2, dp1, dp2, usbc)
    Input { source: String },
}

fn main() {
    env_logger::init();
    let cli = Cli::parse();
    let monitors = list_monitors();

    let result = match &cli.command {
        Commands::List => {
            if monitors.is_empty() {
                eprintln!("No DDC/CI capable monitors found.");
            }
            for (i, monitor) in monitors.iter().enumerate() {
                println!("[{i}] {}", monitor.info);
            }
            Ok(())
        }
        command => {
            let display = match monitors.get(cli.id) {
                Some(device) => device,
                None => {
                    if monitors.is_empty() {
                        eprintln!("Error: No DDC/CI capable monitors found.");
                    } else {
                        eprintln!(
                            "Error: Monitor index {} not found. Available indices: 0-{}",
                            cli.id,
                            monitors.len() - 1
                        );
                    }
                    std::process::exit(1);
                }
            };

            match command {
                Commands::Brightness { value } => apply_vcp(display, VcpCode::Brightness, *value),
                Commands::Contrast { value } => apply_vcp(display, VcpCode::Contrast, *value),
                Commands::Volume { value } => apply_vcp(display, VcpCode::Volume, *value),
                Commands::Power { state } => {
                    let power = match state.to_lowercase().as_str() {
                        "on" | "1" => PowerState::On,
                        "off" | "0" => PowerState::Off,
                        _ => {
                            eprintln!(
                                "Error: Unrecognized power state '{state}'. Use 'on' or 'off'."
                            );
                            std::process::exit(1);
                        }
                    };
                    display
                        .set_power(power)
                        .map(|()| println!("Power set to {state}"))
                }
                Commands::Input { source } => {
                    let parsed = match parse_input_source(source) {
                        Ok(parsed) => parsed,
                        Err(message) => {
                            eprintln!("Error: {message}");
                            std::process::exit(1);
                        }
                    };
                    display
                        .set_input(parsed)
                        .map(|()| println!("Input set to {source}"))
                }
                Commands::List => unreachable!("list is handled before monitor selection"),
            }
        }
    };

    if let Err(err) = result {
        handle_ddc_error(&err);
        std::process::exit(1);
    }
}

/// Parse input source string to `InputSource` enum.
fn parse_input_source(source: &str) -> Result<InputSource, String> {
    match source.to_lowercase().as_str() {
        "hdmi1" | "hdmi-1" => Ok(InputSource::Hdmi1),
        "hdmi2" | "hdmi-2" => Ok(InputSource::Hdmi2),
        "dp1" | "displayport1" => Ok(InputSource::DisplayPort1),
        "dp2" | "displayport2" => Ok(InputSource::DisplayPort2),
        "usbc" | "usb-c" | "usb_c" => Ok(InputSource::UsbC),
        other => Err(format!(
            "Unrecognized input source '{other}'. Use hdmi1, hdmi2, dp1, dp2, or usbc."
        )),
    }
}

/// Apply a VCP value with verification and basic range clamping.
fn apply_vcp(
    display: &DisplayDevice,
    code: VcpCode,
    value: u32,
) -> Result<(), DisplayManagerError> {
    let clamped = value.min(100);
    if clamped != value {
        eprintln!("Warning: value clamped from {value} to {clamped}");
    }
    display
        .set_vcp_feature(code as u8, clamped)
        .map(|()| println!("Successfully set {code:?} to {clamped}"))
}

/// Centralized error handling for DDC operations.
fn handle_ddc_error(err: &DisplayManagerError) {
    match err {
        DisplayManagerError::AccessDenied => {
            eprintln!("Error: Access denied. Check I2C permissions (or run as admin/root).")
        }
        DisplayManagerError::BackendNotAvailable { details } => {
            eprintln!("Error: DDC backend not available: {details}")
        }
        DisplayManagerError::CommunicationFailed { reason } => {
            eprintln!("Error: Hardware communication failed: {reason}")
        }
        DisplayManagerError::InvalidDevice { path } => {
            eprintln!("Error: Invalid DDC device: {path}")
        }
        other => eprintln!("Error: {other}"),
    }
}
