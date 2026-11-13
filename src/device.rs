//! Device enumeration, collection grouping, and battery read strategy.

use crate::hardware::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};
use crate::parser::{
    device_name, is_bluetooth_hid_path, is_supported_device, parse_battery_level,
    parse_battery_strength,
};
use std::time::{Duration, Instant};

const USAGE_PAGE_APPLE_BATTERY: u16 = 0xFF00;
const REPORT_ID_BATTERY_INPUT: u8 = 0x90;
const REPORT_ID_BATTERY_FEATURE_FALLBACK: u8 = 0x47;
const PUSH_REPORT_WAIT_LIMIT: Duration = Duration::from_millis(2000);

#[derive(Debug, Clone)]
pub struct PhysicalDevice {
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub interfaces: Vec<InterfaceInfo>,
}

#[derive(Debug, Clone)]
pub struct PhysicalDeviceResult {
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub battery: Option<u8>,
}

fn strip_collection_identifier(hardware_id_segment: &str) -> String {
    let Some(col_start) = hardware_id_segment.find("&col") else {
        return hardware_id_segment.to_string();
    };
    let col_end = hardware_id_segment[col_start + 1..]
        .find('&')
        .map(|offset| col_start + 1 + offset)
        .unwrap_or(hardware_id_segment.len());
    format!("{}{}", &hardware_id_segment[..col_start], &hardware_id_segment[col_end..])
}

fn strip_instance_collection_index(instance_segment: &mut String) {
    if let Some(last_amp) = instance_segment.rfind('&') {
        instance_segment.truncate(last_amp);
    }
}

fn strip_interface_reference_string(segment: &mut String) {
    if let Some(slash) = segment.find('\\') {
        segment.truncate(slash);
    }
}

fn normalize_multi_collection_segments(segments: &mut [String]) {
    let collection_index = segments.iter().position(|s| s.contains("&col"));
    if let Some(hardware_id_index) = collection_index {
        segments[hardware_id_index] = strip_collection_identifier(&segments[hardware_id_index]);
        if let Some(instance_segment) = segments.get_mut(hardware_id_index + 1) {
            strip_instance_collection_index(instance_segment);
        }
    }
    if let Some(last_segment) = segments.last_mut() {
        strip_interface_reference_string(last_segment);
    }
}

pub fn extract_device_group_key(path: &str, vendor_id: u16, product_id: u16) -> String {
    let lower = path.to_ascii_lowercase();
    let mut segments: Vec<String> = lower.split('#').map(str::to_string).collect();

    normalize_multi_collection_segments(&mut segments);

    format!(
        "vid_{:04x}&pid_{:04x}#{}",
        vendor_id,
        product_id,
        segments.join("#")
    )
}

pub fn is_bluetooth_interface(info: &InterfaceInfo) -> bool {
    info.bus_type == BusType::Bluetooth || is_bluetooth_hid_path(&info.path)
}

fn is_apple_battery_collection(info: &InterfaceInfo) -> bool {
    info.usage_page == USAGE_PAGE_APPLE_BATTERY
}

fn prioritize_battery_collection(info: &InterfaceInfo) -> u8 {
    if is_apple_battery_collection(info) {
        0
    } else {
        1
    }
}

pub fn enumerate_devices<B: HidBackend>(backend: &B) -> Result<Vec<PhysicalDevice>, String> {
    let interfaces = backend.enumerate()?;
    let mut groups: Vec<(String, PhysicalDevice)> = Vec::new();

    for info in interfaces {
        if !is_supported_device(info.vendor_id, info.product_id) || !is_bluetooth_interface(&info) {
            continue;
        }

        let key = extract_device_group_key(&info.path, info.vendor_id, info.product_id);
        if let Some((_, group)) = groups.iter_mut().find(|(k, _)| k == &key) {
            group.interfaces.push(info);
        } else {
            let name = device_name(info.product_id).to_string();
            groups.push((
                key,
                PhysicalDevice {
                    name,
                    vendor_id: info.vendor_id,
                    product_id: info.product_id,
                    interfaces: vec![info],
                },
            ));
        }
    }

    for (_, dev) in &mut groups {
        dev.interfaces.sort_by_key(prioritize_battery_collection);
    }

    Ok(groups.into_iter().map(|(_, dev)| dev).collect())
}

fn try_read_input_battery<D: HidDeviceHandle>(dev: &D) -> Option<u8> {
    let mut buf = [0u8; 64];
    buf[0] = REPORT_ID_BATTERY_INPUT;
    let bytes_read = dev.get_input_report(&mut buf).ok()?;
    parse_battery_level(&buf[..bytes_read])
}

fn pull_battery_input_report<B: HidBackend>(
    backend: &B,
    device: &PhysicalDevice,
) -> Option<u8> {
    for info in &device.interfaces {
        if let Ok(dev) = backend.open_path(&info.path)
            && let Some(pct) = try_read_input_battery(&dev)
        {
            return Some(pct);
        }
    }
    None
}

fn calculate_remaining_chunk_timeout(limit: Duration, start: Instant) -> i32 {
    let remaining = limit.saturating_sub(start.elapsed()).as_millis() as i32;
    remaining.clamp(1, 200)
}

fn extract_pushed_battery_level(buf: &[u8], bytes_read: usize) -> Option<u8> {
    if bytes_read > 0 && buf[0] == REPORT_ID_BATTERY_INPUT {
        parse_battery_level(&buf[..bytes_read])
    } else {
        None
    }
}

fn wait_for_pushed_battery_report<B: HidBackend>(
    backend: &B,
    device: &PhysicalDevice,
    limit: Duration,
) -> Option<u8> {
    let start = Instant::now();
    for info in &device.interfaces {
        if start.elapsed() >= limit {
            break;
        }
        let Ok(dev) = backend.open_path(&info.path) else {
            continue;
        };
        while start.elapsed() < limit {
            let mut buf = [0u8; 64];
            let chunk_timeout = calculate_remaining_chunk_timeout(limit, start);
            match dev.read_timeout(&mut buf, chunk_timeout) {
                Ok(0) => continue,
                Ok(n) => {
                    if let Some(pct) = extract_pushed_battery_level(&buf, n) {
                        return Some(pct);
                    }
                }
                Err(_) => break,
            }
        }
    }
    None
}

fn try_read_feature_battery<D: HidDeviceHandle>(dev: &D) -> Option<u8> {
    let mut buf2 = [0u8; 2];
    buf2[0] = REPORT_ID_BATTERY_FEATURE_FALLBACK;
    if let Ok(bytes_read) = dev.get_feature_report(&mut buf2)
        && let Some(pct) = parse_battery_strength(&buf2[..bytes_read])
    {
        return Some(pct);
    }

    let mut buf3 = [0u8; 3];
    buf3[0] = REPORT_ID_BATTERY_FEATURE_FALLBACK;
    if let Ok(bytes_read) = dev.get_feature_report(&mut buf3)
        && let Some(pct) = parse_battery_strength(&buf3[..bytes_read])
    {
        return Some(pct);
    }

    let mut buf65 = [0u8; 65];
    buf65[0] = REPORT_ID_BATTERY_FEATURE_FALLBACK;
    if let Ok(bytes_read) = dev.get_feature_report(&mut buf65)
        && let Some(pct) = parse_battery_strength(&buf65[..bytes_read])
    {
        return Some(pct);
    }

    let mut buf64 = [0u8; 64];
    buf64[0] = REPORT_ID_BATTERY_FEATURE_FALLBACK;
    let bytes_read = dev.get_feature_report(&mut buf64).ok()?;
    parse_battery_strength(&buf64[..bytes_read])
}

fn read_fallback_feature_report<B: HidBackend>(
    backend: &B,
    device: &PhysicalDevice,
) -> Option<u8> {
    for info in &device.interfaces {
        if let Ok(dev) = backend.open_path(&info.path)
            && let Some(pct) = try_read_feature_battery(&dev)
        {
            return Some(pct);
        }
    }
    None
}

fn has_apple_battery_collection(device: &PhysicalDevice) -> bool {
    device
        .interfaces
        .iter()
        .any(is_apple_battery_collection)
}

pub fn read_device_battery<B: HidBackend>(
    backend: &B,
    device: &PhysicalDevice,
) -> Option<u8> {
    if !has_apple_battery_collection(device) {
        return pull_battery_input_report(backend, device)
            .or_else(|| read_fallback_feature_report(backend, device))
            .or_else(|| backend.probe_filtered_battery(device.vendor_id, device.product_id));
    }

    pull_battery_input_report(backend, device)
        .or_else(|| wait_for_pushed_battery_report(backend, device, PUSH_REPORT_WAIT_LIMIT))
        .or_else(|| read_fallback_feature_report(backend, device))
}

pub fn query_all_devices<B: HidBackend>(
    backend: &B,
) -> Result<Vec<PhysicalDeviceResult>, String> {
    let devices = enumerate_devices(backend)?;
    let mut results = Vec::new();
    for dev in devices {
        let battery = read_device_battery(backend, &dev);
        results.push(PhysicalDeviceResult {
            name: dev.name,
            vendor_id: dev.vendor_id,
            product_id: dev.product_id,
            battery,
        });
    }
    Ok(results)
}

fn format_hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("0x{:02X}", b))
        .collect::<Vec<_>>()
        .join(", ")
}

fn dump_input_report<D: HidDeviceHandle>(dev: &D, report_id: u8) -> String {
    for size in [3usize, 6, 47, 64] {
        let mut sized_buf = vec![0u8; size];
        sized_buf[0] = report_id;
        if let Ok(n) = dev.get_input_report(&mut sized_buf) {
            let mut s = format!(
                "  get_input_report(0x{:02X}, len={size}): [{}]\n",
                report_id,
                format_hex_bytes(&sized_buf[..n])
            );
            if n >= 2 && sized_buf[0] == report_id {
                let flags = sized_buf[1];
                s.push_str(&format!(
                    "    status byte buf[1]: 0x{:02X} (bin: {:08b})\n",
                    flags, flags
                ));
            }
            return s;
        }
    }

    let mut buf = [0u8; 256];
    buf[0] = report_id;
    match dev.get_input_report(&mut buf) {
        Ok(n) => {
            let mut s = format!(
                "  get_input_report(0x{:02X}): [{}]\n",
                report_id,
                format_hex_bytes(&buf[..n])
            );
            if n >= 2 && buf[0] == report_id {
                let flags = buf[1];
                s.push_str(&format!(
                    "    status byte buf[1]: 0x{:02X} (bin: {:08b})\n",
                    flags, flags
                ));
            }
            s
        }
        Err(e) => format!("  get_input_report(0x{:02X}): Err({})\n", report_id, e),
    }
}

fn dump_feature_report<D: HidDeviceHandle>(dev: &D, report_id: u8) -> String {
    let mut buf2 = [0u8; 2];
    buf2[0] = report_id;
    if let Ok(n) = dev.get_feature_report(&mut buf2) {
        return format!(
            "  get_feature_report(0x{:02X}, len=2): [{}]\n",
            report_id,
            format_hex_bytes(&buf2[..n])
        );
    }

    let mut buf3 = [0u8; 3];
    buf3[0] = report_id;
    if let Ok(n) = dev.get_feature_report(&mut buf3) {
        return format!(
            "  get_feature_report(0x{:02X}, len=3): [{}]\n",
            report_id,
            format_hex_bytes(&buf3[..n])
        );
    }

    let mut buf65 = [0u8; 65];
    buf65[0] = report_id;
    if let Ok(n) = dev.get_feature_report(&mut buf65) {
        return format!(
            "  get_feature_report(0x{:02X}, len=65): [{}]\n",
            report_id,
            format_hex_bytes(&buf65[..n])
        );
    }

    let mut buf = [0u8; 256];
    buf[0] = report_id;
    match dev.get_feature_report(&mut buf) {
        Ok(n) => format!(
            "  get_feature_report(0x{:02X}): [{}]\n",
            report_id,
            format_hex_bytes(&buf[..n])
        ),
        Err(e) => format!("  get_feature_report(0x{:02X}): Err({})\n", report_id, e),
    }
}

fn dump_pushed_reports<D: HidDeviceHandle>(dev: &D) -> String {
    let mut out = String::new();
    let mut count = 0;
    let start = Instant::now();
    while start.elapsed() < PUSH_REPORT_WAIT_LIMIT {
        let mut buf = [0u8; 64];
        let chunk_timeout = calculate_remaining_chunk_timeout(PUSH_REPORT_WAIT_LIMIT, start);
        match dev.read_timeout(&mut buf, chunk_timeout) {
            Ok(0) => continue,
            Ok(n) => {
                count += 1;
                out.push_str(&format!(
                    "  pushed report #{}: [{}]\n",
                    count,
                    format_hex_bytes(&buf[..n])
                ));
                if n >= 2 && buf[0] == REPORT_ID_BATTERY_INPUT {
                    let flags = buf[1];
                    out.push_str(&format!(
                        "    status byte buf[1]: 0x{:02X} (bin: {:08b})\n",
                        flags, flags
                    ));
                }
            }
            Err(e) => {
                out.push_str(&format!("  read_timeout: Err({})\n", e));
                break;
            }
        }
    }
    if count == 0 {
        out.push_str("  pushed reports (2000ms): none received\n");
    }
    out
}

fn format_interface_metadata(index: usize, info: &InterfaceInfo) -> String {
    format!(
        "\nInterface #{}:\n  Device: {}\n  VID: 0x{:04X}, PID: 0x{:04X}\n  Bus Type: {:?}\n  Usage Page: 0x{:04X}, Usage: 0x{:04X}\n  Path: {}\n",
        index,
        device_name(info.product_id),
        info.vendor_id,
        info.product_id,
        info.bus_type,
        info.usage_page,
        info.usage,
        info.path
    )
}

fn extract_report_ids_from_descriptor(descriptor: &[u8]) -> Vec<u8> {
    let mut report_ids = Vec::new();
    let mut index = 0;
    while index + 1 < descriptor.len() {
        if descriptor[index] == 0x85 {
            let report_id = descriptor[index + 1];
            if !report_ids.contains(&report_id) {
                report_ids.push(report_id);
            }
            index += 2;
        } else {
            index += 1;
        }
    }
    report_ids
}

fn dump_report_descriptor_and_extract_ids<D: HidDeviceHandle>(dev: &D) -> (String, Vec<u8>) {
    let mut buf = [0u8; 4096];
    match dev.get_report_descriptor(&mut buf) {
        Ok(n) if n > 0 => {
            let ids = extract_report_ids_from_descriptor(&buf[..n]);
            let formatted = format!(
                "  report_descriptor ({n} bytes): [{}]\n",
                format_hex_bytes(&buf[..n])
            );
            (formatted, ids)
        }
        Ok(_) => ("  report_descriptor: empty\n".to_string(), Vec::new()),
        Err(e) => (format!("  report_descriptor: Err({})\n", e), Vec::new()),
    }
}

fn dump_opened_interface_reports<D: HidDeviceHandle>(dev: &D) -> String {
    let mut out = String::new();
    let (descriptor_str, descriptor_ids) = dump_report_descriptor_and_extract_ids(dev);
    out.push_str(&descriptor_str);
    out.push_str(&dump_input_report(dev, REPORT_ID_BATTERY_INPUT));
    out.push_str(&dump_input_report(dev, 0x12));
    out.push_str(&dump_feature_report(dev, REPORT_ID_BATTERY_INPUT));
    out.push_str(&dump_feature_report(dev, REPORT_ID_BATTERY_FEATURE_FALLBACK));
    out.push_str(&dump_feature_report(dev, 0x55));
    out.push_str(&dump_feature_report(dev, 0xF1));
    for report_id in descriptor_ids {
        if !matches!(
            report_id,
            REPORT_ID_BATTERY_INPUT | 0x12 | REPORT_ID_BATTERY_FEATURE_FALLBACK | 0x55 | 0xF1
        ) {
            out.push_str(&dump_input_report(dev, report_id));
            out.push_str(&dump_feature_report(dev, report_id));
        }
    }
    out.push_str(&dump_pushed_reports(dev));
    out
}

pub fn dump_all_interfaces<B: HidBackend>(backend: &B) -> Result<String, String> {
    let interfaces = backend.enumerate()?;
    let mut out = String::from("=== Apple Magic Accessories HID Diagnostic Dump ===\n");

    let mut matched_count = 0;
    for info in interfaces {
        if !is_supported_device(info.vendor_id, info.product_id) || !is_bluetooth_interface(&info) {
            continue;
        }

        matched_count += 1;
        out.push_str(&format_interface_metadata(matched_count, &info));

        match backend.open_path(&info.path) {
            Ok(dev) => out.push_str(&dump_opened_interface_reports(&dev)),
            Err(e) => out.push_str(&format!("  Failed to open device handle: {}\n", e)),
        }
    }

    if matched_count == 0 {
        out.push_str("\nNo matching Apple Bluetooth accessories found.\n");
    }

    let pnp_diagnostics = backend.dump_pnp_diagnostics();
    if !pnp_diagnostics.is_empty() {
        out.push_str(&pnp_diagnostics);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::mock::{MockBackend, MockDeviceConfig};

    // Instance IDs as measured on real Windows: Col01 ends in &0000, Col02 in &0001.
    const MOUSE_COL01: &str = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0001004c_pid&0269&col01#a&31e5d054&2a&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const MOUSE_COL02: &str = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0001004c_pid&0269&col02#a&31e5d054&2a&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const OTHER_MOUSE_COL02: &str = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0001004c_pid&0269&col02#a&7f00aa11&2b&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    #[test]
    fn test_group_key_merges_collections_of_one_device() {
        assert_eq!(
            extract_device_group_key(MOUSE_COL01, 0x004C, 0x0269),
            extract_device_group_key(MOUSE_COL02, 0x004C, 0x0269)
        );
    }

    #[test]
    fn test_group_key_strips_reference_string_like_kbd() {
        let kbd_col01 = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&026c&Col01#8&3b21ebbd&2&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}\KBD";
        let kbd_col02 = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&026c&Col02#8&3b21ebbd&2&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(
            extract_device_group_key(kbd_col01, 0x004C, 0x026C),
            extract_device_group_key(kbd_col02, 0x004C, 0x026C)
        );
    }

    #[test]
    fn test_group_key_separates_different_devices() {
        assert_ne!(
            extract_device_group_key(MOUSE_COL02, 0x004C, 0x0269),
            extract_device_group_key(OTHER_MOUSE_COL02, 0x004C, 0x0269)
        );
    }

    #[test]
    fn test_group_key_is_case_insensitive() {
        assert_eq!(
            extract_device_group_key(MOUSE_COL01, 0x004C, 0x0269),
            extract_device_group_key(&MOUSE_COL02.to_uppercase(), 0x004C, 0x0269)
        );
    }

    #[test]
    fn test_group_key_keeps_single_collection_path() {
        // No &col suffix: the instance id must not be shortened.
        let single = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&000205ac_pid&0269#9&2c1d3e4f&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let key = extract_device_group_key(single, 0x05AC, 0x0269);
        assert!(key.contains("#9&2c1d3e4f&0&0000#"), "{key}");
    }

    fn single_interface_device(mock: &MockBackend) -> PhysicalDevice {
        let mut devices = enumerate_devices(mock).unwrap();
        assert_eq!(devices.len(), 1);
        devices.remove(0)
    }

    #[test]
    fn test_push_wait_continues_after_empty_chunks() {
        // Regression: Ok(0) means "chunk timed out", not "stop waiting".
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            product_id: 0x0269,
            path: MOUSE_COL02.to_string(),
            pushed_reports: vec![vec![], vec![], vec![], vec![0x90, 0x04, 46]],
            ..Default::default()
        });
        let dev = single_interface_device(&mock);
        assert_eq!(
            wait_for_pushed_battery_report(&mock, &dev, Duration::from_millis(500)),
            Some(46)
        );
    }

    #[test]
    fn test_push_wait_ignores_other_report_ids() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            product_id: 0x0269,
            path: MOUSE_COL02.to_string(),
            pushed_reports: vec![vec![0x29, 0x01, 0x02, 0x03], vec![0x90, 0x00, 77]],
            ..Default::default()
        });
        let dev = single_interface_device(&mock);
        assert_eq!(
            wait_for_pushed_battery_report(&mock, &dev, Duration::from_millis(500)),
            Some(77)
        );
    }

    #[test]
    fn test_push_wait_stops_at_deadline_shared_by_all_interfaces() {
        // Two interfaces that never send anything: the total wait must stay near the
        // limit, not limit x number of interfaces.
        let mut mock = MockBackend::new();
        for path in [MOUSE_COL01, MOUSE_COL02] {
            mock.add_interface(MockDeviceConfig {
                product_id: 0x0269,
                path: path.to_string(),
                endless_timeouts: true,
                ..Default::default()
            });
        }
        let dev = single_interface_device(&mock);
        assert_eq!(dev.interfaces.len(), 2);

        let limit = Duration::from_millis(100);
        let start = Instant::now();
        assert_eq!(wait_for_pushed_battery_report(&mock, &dev, limit), None);
        let elapsed = start.elapsed();
        assert!(elapsed >= limit, "stopped too early: {elapsed:?}");
        assert!(elapsed < limit * 2, "deadline not shared: {elapsed:?}");
    }

    #[test]
    fn test_read_device_battery_uses_filtered_battery_probe_when_col02_hidden() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            product_id: 0x0269,
            usage_page: 0x0001,
            usage: 0x0002,
            path: MOUSE_COL01.to_string(),
            filtered_battery_override: Some(68),
            ..Default::default()
        });
        let dev = single_interface_device(&mock);
        assert_eq!(read_device_battery(&mock, &dev), Some(68));
    }
}
