//! apple-magic-battery-windows library crate root.

pub mod device;
pub mod hardware;
pub mod parser;

pub use hardware::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};

use device::{dump_all_interfaces, query_all_devices, PhysicalDeviceResult};
use std::collections::HashMap;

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

fn is_recognized_argument(arg: &str) -> bool {
    matches!(arg, "-h" | "--help" | "-d" | "--dump" | "-j" | "--json")
}

fn validate_arguments(args: &[String]) -> Result<(), String> {
    for arg in args {
        if !is_recognized_argument(arg) {
            return Err(format!(
                "unrecognized argument '{arg}'\n\nFor more information, try '--help'."
            ));
        }
    }
    Ok(())
}

fn help_message() -> &'static str {
    "Apple Magic Accessories Battery Monitor for Windows 10\n\n\
USAGE:\n    \
apple-magic-battery-windows.exe [OPTIONS]\n\n\
OPTIONS:\n    \
-h, --help    Print help information\n    \
-d, --dump    Print diagnostic HID communication dump\n    \
-j, --json    Output results in JSON format\n"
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

pub fn run_app<B: HidBackend>(backend: B, args: &[String]) -> Result<(String, i32), String> {
    if is_help_requested(args) {
        return Ok((help_message().to_string(), 0));
    }

    validate_arguments(args)?;

    if is_dump_requested(args) {
        let dump_out = dump_all_interfaces(&backend)?;
        return Ok((dump_out, 0));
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
