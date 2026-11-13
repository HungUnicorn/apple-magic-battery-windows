//! apple-magic-battery-windows library crate root.

pub mod daemon;
pub mod device;
pub mod hardware;
pub mod parser;
pub mod scroll;

pub use hardware::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};

use crate::daemon::{run_standalone_daemon, DaemonConfiguration};
use crate::scroll::{MockScrollEmitter, ScrollConfiguration, ScrollEmitter};
use device::{dump_all_interfaces, query_all_devices, PhysicalDeviceResult};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

fn disambiguate_device_names(results: &[PhysicalDeviceResult]) -> Vec<String> {
    let mut total_counts = HashMap::new();
    for dev in results {
        *total_counts.entry(&dev.name).or_insert(0) += 1;
    }

    let mut current_indices = HashMap::new();
    let mut display_names = Vec::with_capacity(results.len());

    for dev in results {
        let total = total_counts.get(&dev.name).copied().unwrap_or(1);
        if total > 1 {
            let index = current_indices.entry(&dev.name).or_insert(0);
            *index += 1;
            display_names.push(format!("{} #{}", dev.name, index));
        } else {
            display_names.push(dev.name.clone());
        }
    }

    display_names
}

fn is_help_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

fn is_dump_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--dump" || arg == "-d")
}

fn is_json_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--json" || arg == "-j")
}

fn is_daemon_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--daemon")
}

fn is_natural_scroll_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--natural-scroll")
}

fn is_verbose_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--verbose" || arg == "-v")
}

fn parse_scroll_speed_argument(args: &[String]) -> Result<f64, String> {
    for (index, arg) in args.iter().enumerate() {
        if arg == "--scroll-speed" {
            let speed_str = args.get(index + 1).ok_or_else(|| {
                "missing value for argument '--scroll-speed'\n\nFor more information, try '--help'."
                    .to_string()
            })?;
            return speed_str.parse::<f64>().map_err(|_| {
                format!("invalid float value for '--scroll-speed': '{speed_str}'")
            });
        }
        if let Some(stripped) = arg.strip_prefix("--scroll-speed=") {
            return stripped
                .parse::<f64>()
                .map_err(|_| format!("invalid float value for '--scroll-speed': '{stripped}'"));
        }
    }
    Ok(1.0)
}

fn parse_scroll_step_argument(args: &[String]) -> Result<f64, String> {
    for (index, arg) in args.iter().enumerate() {
        if arg == "--scroll-step" {
            let step_str = args.get(index + 1).ok_or_else(|| {
                "missing value for argument '--scroll-step'\n\nFor more information, try '--help'."
                    .to_string()
            })?;
            return step_str.parse::<f64>().map_err(|_| {
                format!("invalid float value for '--scroll-step': '{step_str}'")
            });
        }
        if let Some(stripped) = arg.strip_prefix("--scroll-step=") {
            return stripped
                .parse::<f64>()
                .map_err(|_| format!("invalid float value for '--scroll-step': '{stripped}'"));
        }
    }
    Ok(10.0)
}

fn validate_cli_arguments(args: &[String]) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "-h" | "--help" | "-d" | "--dump" | "-j" | "--json" | "--daemon"
            | "--natural-scroll" | "-v" | "--verbose" => {
                index += 1;
            }
            "--scroll-speed" => {
                let speed_str = args.get(index + 1).ok_or_else(|| {
                    "missing value for argument '--scroll-speed'\n\nFor more information, try '--help'."
                        .to_string()
                })?;
                speed_str.parse::<f64>().map_err(|_| {
                    format!("invalid float value for '--scroll-speed': '{speed_str}'")
                })?;
                index += 2;
            }
            "--scroll-step" => {
                let step_str = args.get(index + 1).ok_or_else(|| {
                    "missing value for argument '--scroll-step'\n\nFor more information, try '--help'."
                        .to_string()
                })?;
                step_str.parse::<f64>().map_err(|_| {
                    format!("invalid float value for '--scroll-step': '{step_str}'")
                })?;
                index += 2;
            }
            s if s.starts_with("--scroll-speed=") => {
                let speed_str = s.strip_prefix("--scroll-speed=").unwrap();
                speed_str.parse::<f64>().map_err(|_| {
                    format!("invalid float value for '--scroll-speed': '{speed_str}'")
                })?;
                index += 1;
            }
            s if s.starts_with("--scroll-step=") => {
                let step_str = s.strip_prefix("--scroll-step=").unwrap();
                step_str.parse::<f64>().map_err(|_| {
                    format!("invalid float value for '--scroll-step': '{step_str}'")
                })?;
                index += 1;
            }
            _ => {
                return Err(format!(
                    "unrecognized argument '{arg}'\n\nFor more information, try '--help'."
                ));
            }
        }
    }
    Ok(())
}

fn help_message() -> &'static str {
    "Apple Magic Accessories Battery Monitor and Touch Scrolling Daemon for Windows 10 (v0.2.0)\n\n\
USAGE:\n    \
apple-magic-battery-windows.exe [OPTIONS]\n\n\
OPTIONS:\n    \
-h, --help                 Print help information\n    \
-d, --dump                 Print diagnostic HID communication dump\n    \
-j, --json                 Output results in JSON format\n        \
--daemon               Run background daemon for touch scrolling and battery monitoring\n        \
--natural-scroll       Enable natural (macOS-style) scroll direction\n        \
--scroll-speed <float> Scroll speed multiplier (default: 1.0)\n        \
--scroll-step <float>  Touch distance per scroll notch (default: 10.0)\n    \
-v, --verbose              Print verbose packet and event diagnostic logs\n"
}

fn format_battery_json_value(battery: Option<u8>) -> String {
    match battery {
        Some(pct) => pct.to_string(),
        None => "null".to_string(),
    }
}

fn format_device_json_entry(dev: &PhysicalDeviceResult, display_name: &str) -> String {
    format!(
        r#"{{"name":"{}","vendor_id":"0x{:04x}","product_id":"0x{:04x}","battery":{}}}"#,
        display_name,
        dev.vendor_id,
        dev.product_id,
        format_battery_json_value(dev.battery)
    )
}

fn format_json_output(results: &[PhysicalDeviceResult], display_names: &[String]) -> String {
    let entries: Vec<String> = results
        .iter()
        .zip(display_names)
        .map(|(dev, name)| format_device_json_entry(dev, name))
        .collect();
    format!("[{}]\n", entries.join(","))
}

fn format_standard_output(results: &[PhysicalDeviceResult], display_names: &[String]) -> String {
    let mut output = String::new();
    for (dev, display_name) in results.iter().zip(display_names) {
        match dev.battery {
            Some(pct) => output.push_str(&format!("{}: {}%\n", display_name, pct)),
            None => output.push_str(&format!("{}: Battery unavailable\n", display_name)),
        }
    }
    output
}

pub fn run_app_with_emitter<B: HidBackend, S: ScrollEmitter>(
    backend: B,
    mut emitter: S,
    args: &[String],
    cancellation_token: &AtomicBool,
) -> Result<(String, i32), String> {
    if is_help_requested(args) {
        return Ok((help_message().to_string(), 0));
    }

    validate_cli_arguments(args)?;

    if is_dump_requested(args) {
        let dump_out = dump_all_interfaces(&backend)?;
        return Ok((dump_out, 0));
    }

    if is_daemon_requested(args) {
        let sensitivity = parse_scroll_speed_argument(args)?;
        let step_threshold = parse_scroll_step_argument(args)?;
        let natural_scrolling = is_natural_scroll_requested(args);
        let verbose = is_verbose_requested(args);

        let daemon_config = DaemonConfiguration {
            scroll: ScrollConfiguration {
                natural_scrolling,
                sensitivity,
                step_threshold,
            },
            verbose,
            ..Default::default()
        };

        run_standalone_daemon(&backend, &mut emitter, daemon_config, cancellation_token)?;
        return Ok(("Daemon stopped.\n".to_string(), 0));
    }

    let results = query_all_devices(&backend)?;

    if results.is_empty() {
        if is_json_requested(args) {
            return Ok(("[]\n".to_string(), 0));
        }
        return Ok(("No Apple Magic accessories found.\n".to_string(), 0));
    }

    let display_names = disambiguate_device_names(&results);

    if is_json_requested(args) {
        return Ok((format_json_output(&results, &display_names), 0));
    }

    Ok((format_standard_output(&results, &display_names), 0))
}

pub fn run_app<B: HidBackend>(backend: B, args: &[String]) -> Result<(String, i32), String> {
    let cancellation_token = AtomicBool::new(false);
    let mock_emitter = MockScrollEmitter::new();
    run_app_with_emitter(backend, mock_emitter, args, &cancellation_token)
}
