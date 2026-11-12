//! Pure logic and parsing functions for Apple Magic Accessories.

/// Apple's vendor ID assigned by Bluetooth SIG.
pub const VENDOR_ID_APPLE_BLUETOOTH: u16 = 0x004C;

/// Apple's vendor ID assigned by USB-IF.
pub const VENDOR_ID_APPLE_USB: u16 = 0x05AC;

/// Target Product IDs supported by this tool (Lightning-era Magic Keyboards and Magic Mouse 2).
pub const TARGET_PRODUCT_IDS: [u16; 6] = [
    0x0267, // Magic Keyboard (2015)
    0x026C, // Magic Keyboard with Numeric Keypad (2015)
    0x029C, // Magic Keyboard (2021)
    0x029A, // Magic Keyboard with Touch ID (2021)
    0x029F, // Magic Keyboard with Touch ID and Numeric Keypad (2021)
    0x0269, // Magic Mouse 2
];

/// Windows Bluetooth HID Service UUID for Bluetooth accessories: {00001124-0000-1000-8000-00805F9B34FB}
pub const BLUETOOTH_HID_SERVICE_UUID: &str = "00001124-0000-1000-8000-00805f9b34fb";

pub fn is_apple_vendor(vendor_id: u16) -> bool {
    vendor_id == VENDOR_ID_APPLE_BLUETOOTH || vendor_id == VENDOR_ID_APPLE_USB
}

pub fn is_target_product(product_id: u16) -> bool {
    TARGET_PRODUCT_IDS.contains(&product_id)
}

pub fn is_valid_battery_percentage(pct: u8) -> bool {
    (1..=100).contains(&pct)
}

fn has_valid_battery_input_header(buf: &[u8]) -> bool {
    buf.len() >= 3 && buf[0] == 0x90
}

fn has_valid_battery_feature_header(buf: &[u8]) -> bool {
    buf.len() >= 2 && buf[0] == 0x47
}

pub fn parse_battery_level(buf: &[u8]) -> Option<u8> {
    if !has_valid_battery_input_header(buf) {
        return None;
    }
    let percentage = buf[2];
    is_valid_battery_percentage(percentage).then_some(percentage)
}

pub fn parse_battery_strength(buf: &[u8]) -> Option<u8> {
    if !has_valid_battery_feature_header(buf) {
        return None;
    }
    let percentage = buf[1];
    is_valid_battery_percentage(percentage).then_some(percentage)
}

pub fn is_supported_device(vendor_id: u16, product_id: u16) -> bool {
    is_apple_vendor(vendor_id) && is_target_product(product_id)
}

pub fn is_bluetooth_hid_path(path: &str) -> bool {
    path.to_ascii_lowercase()
        .contains(BLUETOOTH_HID_SERVICE_UUID)
}

pub fn device_name(product_id: u16) -> &'static str {
    match product_id {
        0x0267 => "Magic Keyboard (2015)",
        0x026C => "Magic Keyboard with Numeric Keypad (2015)",
        0x029C => "Magic Keyboard (2021)",
        0x029A => "Magic Keyboard with Touch ID (2021)",
        0x029F => "Magic Keyboard with Touch ID and Numeric Keypad (2021)",
        0x0269 => "Magic Mouse 2",
        _ => "Unknown Apple Accessory",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_valid_report() {
        let report = [0x90, 0x00, 85];
        assert_eq!(parse_battery_level(&report), Some(85));
    }

    #[test]
    fn test_parse_valid_report_with_trailing_bytes() {
        // Windows may return more bytes than the 3-byte minimum.
        let mut report = [0u8; 64];
        report[0] = 0x90;
        report[2] = 42;
        assert_eq!(parse_battery_level(&report), Some(42));
    }

    #[test]
    fn test_parse_ignores_status_flags() {
        let report = [0x90, 0xFF, 99];
        assert_eq!(parse_battery_level(&report), Some(99));
    }

    #[test]
    fn test_parse_boundaries() {
        assert_eq!(parse_battery_level(&[0x90, 0x00, 1]), Some(1));
        assert_eq!(parse_battery_level(&[0x90, 0x00, 100]), Some(100));
    }

    #[test]
    fn test_reject_zero_placeholder() {
        // Magic Mouse 2024 answers on-demand requests with this placeholder.
        assert_eq!(parse_battery_level(&[0x90, 0x00, 0x00]), None);
    }

    #[test]
    fn test_parse_valid_strength_report() {
        assert_eq!(parse_battery_strength(&[0x47, 97]), Some(97));
        assert_eq!(parse_battery_strength(&[0x47, 1]), Some(1));
        assert_eq!(parse_battery_strength(&[0x47, 100]), Some(100));
    }

    #[test]
    fn test_parse_strength_with_trailing_bytes() {
        let mut report = [0u8; 64];
        report[0] = 0x47;
        report[1] = 55;
        assert_eq!(parse_battery_strength(&report), Some(55));
    }

    #[test]
    fn test_reject_invalid_strength_report() {
        assert_eq!(parse_battery_strength(&[]), None);
        assert_eq!(parse_battery_strength(&[0x47]), None);       // too short
        assert_eq!(parse_battery_strength(&[0x90, 50]), None);   // wrong report ID
        assert_eq!(parse_battery_strength(&[0x47, 0]), None);    // "no data"
        assert_eq!(parse_battery_strength(&[0x47, 101]), None);  // out of range
    }

    #[test]
    fn test_reject_short_buffer() {
        assert_eq!(parse_battery_level(&[]), None);
        assert_eq!(parse_battery_level(&[0x90]), None);
        assert_eq!(parse_battery_level(&[0x90, 0x00]), None);
    }

    #[test]
    fn test_reject_mismatched_report_id() {
        // Valid length and percentage; only the report ID is wrong.
        let report = [0xD0, 0x00, 50];
        assert_eq!(parse_battery_level(&report), None);
    }

    #[test]
    fn test_reject_out_of_bounds_percentage() {
        // Valid length and report ID; only the percentage is wrong.
        let report = [0x90, 0x00, 101];
        assert_eq!(parse_battery_level(&report), None);
    }

    #[test]
    fn test_accept_usb_vendor_id() {
        assert!(is_supported_device(0x05AC, 0x0269));
    }

    #[test]
    fn test_accept_bluetooth_vendor_id() {
        assert!(is_supported_device(0x004C, 0x0269));
    }

    #[test]
    fn test_reject_unknown_vendor_id() {
        assert!(!is_supported_device(0x046D, 0x0269));
    }

    #[test]
    fn test_reject_unknown_product_id() {
        assert!(!is_supported_device(0x004C, 0x1234));
    }

    #[test]
    fn test_accept_all_target_product_ids() {
        for pid in [0x0267, 0x026C, 0x029C, 0x029A, 0x029F, 0x0269] {
            assert!(is_supported_device(0x004C, pid), "PID {pid:#06x}");
            assert!(is_supported_device(0x05AC, pid), "PID {pid:#06x}");
        }
    }

    #[test]
    fn test_reject_out_of_scope_product_ids() {
        // 2024 USB-C models, Magic Trackpads, Magic Mouse v1.
        for pid in [0x0320, 0x0321, 0x0322, 0x0323, 0x030E, 0x0265, 0x0324, 0x030D] {
            assert!(!is_supported_device(0x004C, pid), "PID {pid:#06x}");
        }
    }

    #[test]
    fn test_bluetooth_hid_path() {
        let bt = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#a&31e5d054&2a&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(is_bluetooth_hid_path(bt));
        assert!(is_bluetooth_hid_path(&bt.to_uppercase()));
    }

    #[test]
    fn test_non_bluetooth_hid_path() {
        let usb = r"\\?\HID#VID_05AC&PID_0269&MI_01&Col02#8&1a2b3c4d&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(!is_bluetooth_hid_path(usb));
    }
}

