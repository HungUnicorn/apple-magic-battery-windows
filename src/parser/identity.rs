//! Device identification and Bluetooth transport path matching for Apple Magic Accessories.

pub const VENDOR_ID_APPLE_BLUETOOTH: u16 = 0x004C;

pub const VENDOR_ID_APPLE_USB: u16 = 0x05AC;

pub const TARGET_PRODUCT_IDS: [u16; 6] = [
    0x0267,
    0x026C,
    0x029C,
    0x029A,
    0x029F,
    0x0269,
];

pub const BLUETOOTH_HID_SERVICE_UUID: &str = "00001124-0000-1000-8000-00805f9b34fb";

pub fn is_apple_vendor(vendor_id: u16) -> bool {
    vendor_id == VENDOR_ID_APPLE_BLUETOOTH || vendor_id == VENDOR_ID_APPLE_USB
}

pub fn is_target_product(product_id: u16) -> bool {
    TARGET_PRODUCT_IDS.contains(&product_id)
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

