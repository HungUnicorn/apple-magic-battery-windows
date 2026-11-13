//! Standalone background daemon for scrolling and battery monitoring.

use crate::hardware::{HidBackend, HidDeviceHandle, InterfaceInfo};
use crate::parser::{
    device_name, is_apple_vendor, is_target_product, parse_battery_level, parse_battery_strength,
    parse_magic_mouse_touch_points, REPORT_ID_MOUSE2_TOUCH,
};
use crate::scroll::{ScrollConfiguration, ScrollEmitter, ScrollTracker};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const DEFAULT_READ_TIMEOUT_MS: i32 = 10;
pub const DEFAULT_BATTERY_POLL_INTERVAL: Duration = Duration::from_secs(60);
pub const DEVICE_REDISCOVERY_INTERVAL: Duration = Duration::from_secs(2);
pub const TOUCH_INACTIVITY_TIMEOUT: Duration = Duration::from_millis(300);
pub const PRODUCT_ID_MAGIC_MOUSE_2: u16 = 0x0269;
pub const USAGE_PAGE_APPLE_VENDOR: u16 = 0xFF00;

#[derive(Debug, Clone)]
pub struct DaemonConfiguration {
    pub scroll: ScrollConfiguration,
    pub battery_poll_interval: Duration,
    pub read_timeout_ms: i32,
    pub verbose: bool,
}

impl Default for DaemonConfiguration {
    fn default() -> Self {
        Self {
            scroll: ScrollConfiguration::default(),
            battery_poll_interval: DEFAULT_BATTERY_POLL_INTERVAL,
            read_timeout_ms: DEFAULT_READ_TIMEOUT_MS,
            verbose: false,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeviceBatteryStatus {
    pub name: String,
    pub battery_percentage: Option<u8>,
    pub last_updated: Option<Instant>,
}

pub fn is_magic_mouse_vendor_interface(info: &InterfaceInfo) -> bool {
    is_apple_vendor(info.vendor_id)
        && info.product_id == PRODUCT_ID_MAGIC_MOUSE_2
        && info.usage_page == USAGE_PAGE_APPLE_VENDOR
}

pub fn is_magic_mouse_interface(info: &InterfaceInfo) -> bool {
    is_apple_vendor(info.vendor_id) && info.product_id == PRODUCT_ID_MAGIC_MOUSE_2
}

pub fn find_all_magic_mouse_interfaces(interfaces: &[InterfaceInfo]) -> Vec<&InterfaceInfo> {
    interfaces
        .iter()
        .filter(|info| is_magic_mouse_interface(info))
        .collect()
}

pub fn find_magic_mouse_touch_interface(interfaces: &[InterfaceInfo]) -> Option<&InterfaceInfo> {
    interfaces.iter().find(|info| is_magic_mouse_vendor_interface(info))
}

pub fn find_battery_capable_interfaces(interfaces: &[InterfaceInfo]) -> Vec<&InterfaceInfo> {
    interfaces
        .iter()
        .filter(|info| {
            is_apple_vendor(info.vendor_id)
                && is_target_product(info.product_id)
                && (info.usage_page == USAGE_PAGE_APPLE_VENDOR || info.usage_page == 0x0001)
        })
        .collect()
}

pub fn query_interface_battery_level(handle: &dyn HidDeviceHandle) -> Option<u8> {
    let mut pull_buffer = [0u8; 64];
    pull_buffer[0] = 0x90;
    if handle.get_input_report(&mut pull_buffer).is_ok()
        && let Some(pct) = parse_battery_level(&pull_buffer)
    {
        return Some(pct);
    }

    let mut strength_buffer = [0u8; 64];
    strength_buffer[0] = 0x47;
    if handle.get_feature_report(&mut strength_buffer).is_ok()
        && let Some(pct) = parse_battery_strength(&strength_buffer)
    {
        return Some(pct);
    }

    None
}

pub fn attempt_multitouch_handshake_on_handle(
    handle: &dyn HidDeviceHandle,
    interface_label: &str,
    verbose: bool,
) -> bool {
    let handshake_3byte = [0xF1, 0x02, 0x01];
    let handshake_4byte = [0xF1, 0x06, 0x01, 0x37];
    let handshake_legacy = [0xD7, 0x01];

    match handle.send_feature_report(&handshake_3byte) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via feature report [0xF1, 0x02, 0x01].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Feature report [0xF1, 0x02, 0x01] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    match handle.send_feature_report(&handshake_4byte) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via feature report [0xF1, 0x06, 0x01, 0x37].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Feature report [0xF1, 0x06, 0x01, 0x37] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    match handle.send_feature_report(&handshake_legacy) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via feature report [0xD7, 0x01].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Feature report [0xD7, 0x01] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    let mut handshake_65byte_f1 = [0u8; 65];
    handshake_65byte_f1[0] = 0xF1;
    handshake_65byte_f1[1] = 0x02;
    handshake_65byte_f1[2] = 0x01;
    match handle.send_feature_report(&handshake_65byte_f1) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via 65-byte feature report [0xF1, 0x02, 0x01, ...].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("65-byte feature report [0xF1, 0x02, 0x01, ...] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    let mut handshake_65byte_55_f1 = [0u8; 65];
    handshake_65byte_55_f1[0] = 0x55;
    handshake_65byte_55_f1[1] = 0xF1;
    handshake_65byte_55_f1[2] = 0x02;
    handshake_65byte_55_f1[3] = 0x01;
    match handle.send_feature_report(&handshake_65byte_55_f1) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via 65-byte feature report [0x55, 0xF1, 0x02, 0x01, ...].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("65-byte feature report [0x55, 0xF1, 0x02, 0x01, ...] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    let mut handshake_65byte_55_direct = [0u8; 65];
    handshake_65byte_55_direct[0] = 0x55;
    handshake_65byte_55_direct[1] = 0x02;
    handshake_65byte_55_direct[2] = 0x01;
    match handle.send_feature_report(&handshake_65byte_55_direct) {
        Ok(()) => {
            println!("Multi-touch activated on {interface_label} via 65-byte feature report [0x55, 0x02, 0x01, ...].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("65-byte feature report [0x55, 0x02, 0x01, ...] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    let mut input_buffer = [0u8; 64];
    input_buffer[0] = 0xF1;
    input_buffer[1] = 0x02;
    input_buffer[2] = 0x01;
    match handle.get_input_report(&mut input_buffer) {
        Ok(_) => {
            println!("Multi-touch activated on {interface_label} via input report (0xF1).");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Input report (0xF1) rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    match handle.write_output_report(&handshake_3byte) {
        Ok(_) => {
            println!("Multi-touch activated on {interface_label} via output report [0xF1, 0x02, 0x01].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Output report [0xF1, 0x02, 0x01] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    match handle.write_output_report(&handshake_4byte) {
        Ok(_) => {
            println!("Multi-touch activated on {interface_label} via output report [0xF1, 0x06, 0x01, 0x37].");
            return true;
        }
        Err(err) if verbose => {
            eprintln!("Output report [0xF1, 0x06, 0x01, 0x37] rejected on {interface_label}: {err}");
        }
        Err(_) => {}
    }

    false
}

pub fn initialize_magic_mouse_multitouch(
    handle: &dyn HidDeviceHandle,
) -> Result<(), String> {
    let handshake_primary = [0xF1, 0x02, 0x01];
    let handshake_secondary = [0xF1, 0x06, 0x01, 0x37];

    let primary_result = handle.send_feature_report(&handshake_primary);
    if primary_result.is_ok() {
        return Ok(());
    }
    handle.send_feature_report(&handshake_secondary)
}

pub fn process_incoming_hid_packet(
    packet: &[u8],
    scroll_tracker: &mut ScrollTracker,
    scroll_emitter: &mut impl ScrollEmitter,
) -> Option<u8> {
    if packet.is_empty() {
        return None;
    }

    match packet[0] {
        REPORT_ID_MOUSE2_TOUCH => {
            let touch_points = parse_magic_mouse_touch_points(packet);
            scroll_tracker.process_touch_frame(&touch_points, scroll_emitter);
            None
        }
        0x90 => parse_battery_level(packet),
        _ => None,
    }
}

pub fn update_battery_status_cache(
    cache: &mut HashMap<String, DeviceBatteryStatus>,
    device_name_str: &str,
    battery_level: Option<u8>,
) {
    let entry = cache
        .entry(device_name_str.to_string())
        .or_insert_with(|| DeviceBatteryStatus {
            name: device_name_str.to_string(),
            battery_percentage: None,
            last_updated: None,
        });

    if battery_level.is_some() {
        entry.battery_percentage = battery_level;
        entry.last_updated = Some(Instant::now());
    }
}

pub fn run_standalone_daemon<B: HidBackend, S: ScrollEmitter>(
    backend: &B,
    scroll_emitter: &mut S,
    config: DaemonConfiguration,
    cancellation_token: &AtomicBool,
) -> Result<(), String> {
    println!("=== Apple Magic Battery & Touch Scrolling Daemon ===");
    println!(
        "Scroll Direction: {}",
        if config.scroll.natural_scrolling {
            "Natural (macOS)"
        } else {
            "Standard (Windows)"
        }
    );
    println!("Scroll Sensitivity: {:.1}x", config.scroll.sensitivity);

    let mut scroll_tracker = ScrollTracker::new(config.scroll);
    let mut battery_cache: HashMap<String, DeviceBatteryStatus> = HashMap::new();
    let mut last_battery_poll = Instant::now() - config.battery_poll_interval;
    let mut last_touch_activity = Instant::now();

    while !cancellation_token.load(Ordering::Relaxed) {
        let enumerated_interfaces = match backend.enumerate() {
            Ok(interfaces) => interfaces,
            Err(_) => {
                std::thread::sleep(DEVICE_REDISCOVERY_INTERVAL);
                continue;
            }
        };

        let all_mouse_interfaces = find_all_magic_mouse_interfaces(&enumerated_interfaces);
        if all_mouse_interfaces.is_empty() {
            std::thread::sleep(DEVICE_REDISCOVERY_INTERVAL);
            continue;
        }

        let maybe_col01 = all_mouse_interfaces
            .iter()
            .copied()
            .find(|info| info.usage_page == 0x0001);

        let maybe_col02 = all_mouse_interfaces
            .iter()
            .copied()
            .find(|info| info.usage_page == USAGE_PAGE_APPLE_VENDOR);

        let mut multitouch_activated = false;

        if let Some(col01_info) = maybe_col01 {
            match backend.open_path(&col01_info.path) {
                Ok(col01_handle) => {
                    if attempt_multitouch_handshake_on_handle(
                        &col01_handle,
                        "Col01 (Usage Page 0x0001)",
                        config.verbose,
                    ) {
                        multitouch_activated = true;
                    }
                }
                Err(err) if config.verbose => {
                    eprintln!("Could not open Col01 interface for handshake: {err}");
                }
                Err(_) => {}
            }
        }

        let Some(touch_info) = maybe_col02.or(maybe_col01) else {
            std::thread::sleep(DEVICE_REDISCOVERY_INTERVAL);
            continue;
        };

        let touch_handle = match backend.open_path(&touch_info.path) {
            Ok(handle) => handle,
            Err(err) => {
                if config.verbose {
                    eprintln!("Could not open touch interface ({}): {err}", touch_info.path);
                }
                std::thread::sleep(DEVICE_REDISCOVERY_INTERVAL);
                continue;
            }
        };

        if !multitouch_activated
            && attempt_multitouch_handshake_on_handle(
                &touch_handle,
                "Col02 (Usage Page 0xFF00)",
                config.verbose,
            )
        {
            multitouch_activated = true;
        }

        if !multitouch_activated {
            eprintln!("Warning: Failed to activate multi-touch mode on any interface.");
        }

        let initial_mouse_battery = query_interface_battery_level(&touch_handle);
        update_battery_status_cache(
            &mut battery_cache,
            device_name(touch_info.product_id),
            initial_mouse_battery,
        );
        if let Some(pct) = initial_mouse_battery {
            println!("Initial battery level: {pct}%");
        }
        println!("Listening for touch scrolling events...");

        let mut read_buffer = [0u8; 128];

        while !cancellation_token.load(Ordering::Relaxed) {
            let should_poll_battery =
                last_battery_poll.elapsed() >= config.battery_poll_interval;
            if should_poll_battery {
                let polled_battery = query_interface_battery_level(&touch_handle);
                update_battery_status_cache(
                    &mut battery_cache,
                    device_name(touch_info.product_id),
                    polled_battery,
                );
                last_battery_poll = Instant::now();
            }

            match touch_handle.read_timeout(&mut read_buffer, config.read_timeout_ms) {
                Ok(bytes_read) if bytes_read > 0 => {
                    last_touch_activity = Instant::now();
                    let packet = &read_buffer[..bytes_read];
                    if config.verbose {
                        if packet[0] == REPORT_ID_MOUSE2_TOUCH {
                            let points = parse_magic_mouse_touch_points(packet);
                            println!(
                                "Received touch report 0x{:02X} ({} bytes, {} points: {:?})",
                                packet[0],
                                bytes_read,
                                points.len(),
                                points.first()
                            );
                        } else {
                            println!("Received report 0x{:02X} ({} bytes)", packet[0], bytes_read);
                        }
                    }
                    let maybe_battery = process_incoming_hid_packet(
                        packet,
                        &mut scroll_tracker,
                        scroll_emitter,
                    );
                    if let Some(battery_pct) = maybe_battery {
                        update_battery_status_cache(
                            &mut battery_cache,
                            device_name(touch_info.product_id),
                            Some(battery_pct),
                        );
                        println!("Battery level updated: {battery_pct}%");
                    }
                }
                Ok(_) => {
                    if last_touch_activity.elapsed() >= TOUCH_INACTIVITY_TIMEOUT {
                        scroll_tracker.reset_tracking_state();
                    }
                }
                Err(err) => {
                    println!("Magic Mouse 2 read error ({err}). Reconnecting...");
                    std::thread::sleep(DEVICE_REDISCOVERY_INTERVAL);
                    break;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::mock::MockBackend;
    use crate::hardware::BusType;
    use crate::parser::MAGIC_MOUSE_2_MULTITOUCH_HANDSHAKE;
    use crate::scroll::MockScrollEmitter;
    use std::sync::atomic::AtomicBool;

    fn build_magic_mouse_interface_info() -> InterfaceInfo {
        InterfaceInfo {
            path: r"\\?\HID#VID_004C&PID_0269&Col02".to_string(),
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: USAGE_PAGE_APPLE_VENDOR,
            usage: 0x0014,
            bus_type: BusType::Bluetooth,
        }
    }

    #[test]
    fn test_recognize_magic_mouse_vendor_interface() {
        let mouse_info = build_magic_mouse_interface_info();
        assert!(is_magic_mouse_vendor_interface(&mouse_info));
    }

    #[test]
    fn test_reject_magic_mouse_standard_desktop_interface() {
        let standard_info = InterfaceInfo {
            path: r"\\?\HID#VID_004C&PID_0269&Col01".to_string(),
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0x0001,
            usage: 0x0002,
            bus_type: BusType::Bluetooth,
        };
        assert!(!is_magic_mouse_vendor_interface(&standard_info));
    }

    #[test]
    fn test_initialize_handshake_sent_to_device() {
        let mouse_info = build_magic_mouse_interface_info();
        let mut backend = MockBackend::new();
        backend.add_interface(crate::hardware::MockDeviceConfig {
            path: mouse_info.path.clone(),
            vendor_id: mouse_info.vendor_id,
            product_id: mouse_info.product_id,
            usage_page: mouse_info.usage_page,
            usage: mouse_info.usage,
            bus_type: mouse_info.bus_type,
            ..Default::default()
        });

        let handle = backend.open_path(&mouse_info.path).unwrap();
        initialize_magic_mouse_multitouch(&handle).unwrap();

        assert_eq!(
            backend.get_sent_feature_reports_for_path(&mouse_info.path),
            vec![MAGIC_MOUSE_2_MULTITOUCH_HANDSHAKE.to_vec()]
        );
    }

    #[test]
    fn test_daemon_terminates_on_cancellation_token() {
        let backend = MockBackend::new();
        let mut emitter = MockScrollEmitter::new();
        let cancellation_token = AtomicBool::new(true);

        let result = run_standalone_daemon(
            &backend,
            &mut emitter,
            DaemonConfiguration::default(),
            &cancellation_token,
        );

        assert!(result.is_ok());
    }

    #[test]
    fn test_incoming_touch_packet_triggers_scroll_emission() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        let mut initial_packet = vec![0u8; 14];
        initial_packet[0] = REPORT_ID_MOUSE2_TOUCH;
        let mut initial_tdata = [0u8; 8];
        initial_tdata[1] = 0x00;
        initial_tdata[2] = 0x00;
        initial_tdata[7] = 0x40;
        initial_packet.extend_from_slice(&initial_tdata);
        process_incoming_hid_packet(&initial_packet, &mut tracker, &mut emitter);

        let mut moving_packet = vec![0u8; 14];
        moving_packet[0] = REPORT_ID_MOUSE2_TOUCH;
        let mut moving_tdata = [0u8; 8];
        let inverted_y = (-20i32) as u32 & 0x0FFF;
        moving_tdata[1] = ((inverted_y & 0x0F) as u8) << 4;
        moving_tdata[2] = ((inverted_y >> 4) & 0xFF) as u8;
        moving_tdata[7] = 0x40;
        moving_packet.extend_from_slice(&moving_tdata);
        process_incoming_hid_packet(&moving_packet, &mut tracker, &mut emitter);

        assert_eq!(emitter.vertical_events, vec![240]);
    }

    #[test]
    fn test_incoming_push_battery_report() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration::default());
        let mut emitter = MockScrollEmitter::new();

        let battery_packet = [0x90, 0x00, 75];
        let parsed_battery =
            process_incoming_hid_packet(&battery_packet, &mut tracker, &mut emitter);

        assert_eq!(parsed_battery, Some(75));
        assert_eq!(emitter.vertical_events, vec![]);
    }
}
