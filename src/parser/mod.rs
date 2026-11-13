//! Pure logic and packet decoders for Apple Magic Accessories.

pub mod battery;
pub mod identity;
pub mod touch;

pub use battery::{is_valid_battery_percentage, parse_battery_level, parse_battery_strength};
pub use identity::{
    device_name, is_apple_vendor, is_bluetooth_hid_path, is_supported_device, is_target_product,
    BLUETOOTH_HID_SERVICE_UUID, TARGET_PRODUCT_IDS, VENDOR_ID_APPLE_BLUETOOTH, VENDOR_ID_APPLE_USB,
};
pub use touch::{
    is_valid_mouse2_touch_report_header, parse_magic_mouse_touch_points, TouchPhase, TouchPoint,
    MAGIC_MOUSE_2_MULTITOUCH_HANDSHAKE, REPORT_ID_MOUSE2_TOUCH, TOUCH_STATE_DRAG,
    TOUCH_STATE_MASK, TOUCH_STATE_NONE, TOUCH_STATE_START,
};
