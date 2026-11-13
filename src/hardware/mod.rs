//! Hardware Communication Layer.
//!
//! Provides traits and types that abstract HID device communication,
//! decoupling application logic from physical drivers or test mocks.

pub mod mock;
#[cfg(windows)]
pub mod windows;

pub use mock::{MockDevice, MockDeviceConfig, MockBackend};
#[cfg(windows)]
pub use windows::{WindowsHidBackend, WindowsHidDevice};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusType {
    Unknown,
    Usb,
    Bluetooth,
    I2c,
    Spi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInfo {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub bus_type: BusType,
}

pub trait HidDeviceHandle {
    fn get_input_report(&self, buf: &mut [u8]) -> Result<usize, String>;
    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String>;
    fn send_feature_report(&self, buf: &[u8]) -> Result<(), String>;
    fn write_output_report(&self, buf: &[u8]) -> Result<usize, String>;
    fn get_report_descriptor(&self, buf: &mut [u8]) -> Result<usize, String>;
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String>;
}

pub trait HidBackend {
    type Device: HidDeviceHandle;
    fn enumerate(&self) -> Result<Vec<InterfaceInfo>, String>;
    fn open_path(&self, path: &str) -> Result<Self::Device, String>;
    fn probe_filtered_battery(&self, _vendor_id: u16, _product_id: u16) -> Option<u8> {
        None
    }
    fn dump_pnp_diagnostics(&self) -> String {
        String::new()
    }
}

