//! Real Windows HID hardware driver using `hidapi`.

use hidapi::{BusType as HidBusType, HidApi, HidDevice};
use super::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};

pub struct WindowsHidDevice {
    device: HidDevice,
}

impl HidDeviceHandle for WindowsHidDevice {
    fn get_input_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        self.device.get_input_report(buf).map_err(|e| e.to_string())
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        self.device.get_feature_report(buf).map_err(|e| e.to_string())
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String> {
        self.device.read_timeout(buf, timeout_ms).map_err(|e| e.to_string())
    }
}

pub struct WindowsHidBackend {
    api: HidApi,
}

impl WindowsHidBackend {
    pub fn new() -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| format!("Failed to initialize HID API: {e}"))?;
        Ok(Self { api })
    }
}

impl HidBackend for WindowsHidBackend {
    type Device = WindowsHidDevice;

    fn enumerate(&self) -> Result<Vec<InterfaceInfo>, String> {
        let mut interfaces = Vec::new();
        for dev in self.api.device_list() {
            let path = dev.path().to_str().unwrap_or_default().to_string();
            let bus_type = match dev.bus_type() {
                HidBusType::Unknown => BusType::Unknown,
                HidBusType::Usb => BusType::Usb,
                HidBusType::Bluetooth => BusType::Bluetooth,
                HidBusType::I2c => BusType::I2c,
                HidBusType::Spi => BusType::Spi,
            };
            interfaces.push(InterfaceInfo {
                path,
                vendor_id: dev.vendor_id(),
                product_id: dev.product_id(),
                usage_page: dev.usage_page(),
                usage: dev.usage(),
                bus_type,
            });
        }
        Ok(interfaces)
    }

    fn open_path(&self, path: &str) -> Result<Self::Device, String> {
        let c_path = std::ffi::CString::new(path).map_err(|e| e.to_string())?;
        let device = self.api.open_path(&c_path).map_err(|e| e.to_string())?;
        Ok(WindowsHidDevice { device })
    }
}

