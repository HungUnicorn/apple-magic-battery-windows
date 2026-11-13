//! In-memory mock hardware for testing without physical accessories.

use std::sync::{Arc, Mutex};
use super::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};

#[derive(Debug, Clone)]
pub struct MockDeviceConfig {
    pub name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub path: String,
    pub bus_type: BusType,
    pub input_report_0x90: Option<Vec<u8>>,
    pub feature_report_0x47: Option<Vec<u8>>,
    pub sent_feature_reports: Vec<Vec<u8>>,
    pub send_feature_error: Option<String>,
    pub pushed_reports: Vec<Vec<u8>>,
    pub endless_timeouts: bool,
    pub open_error: Option<String>,
    pub filtered_battery_override: Option<u8>,
}

impl Default for MockDeviceConfig {
    fn default() -> Self {
        Self {
            name: "Mock Device",
            vendor_id: 0x004C,
            product_id: 0x0267,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: String::new(),
            bus_type: BusType::Bluetooth,
            input_report_0x90: None,
            feature_report_0x47: None,
            sent_feature_reports: Vec::new(),
            send_feature_error: None,
            pushed_reports: Vec::new(),
            endless_timeouts: false,
            open_error: None,
            filtered_battery_override: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MockDevice {
    config: Arc<Mutex<MockDeviceConfig>>,
}

impl HidDeviceHandle for MockDevice {
    fn get_input_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        let cfg = self.config.lock().map_err(|e| e.to_string())?;
        if buf.is_empty() {
            return Err("Buffer is empty".to_string());
        }
        let report_id = buf[0];
        if report_id == 0x90 {
            if let Some(ref data) = cfg.input_report_0x90 {
                let len = data.len().min(buf.len());
                buf[..len].copy_from_slice(&data[..len]);
                Ok(len)
            } else {
                Err("Input report 0x90 not supported".to_string())
            }
        } else {
            Err(format!("Unsupported input report ID: 0x{:02X}", report_id))
        }
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String> {
        let cfg = self.config.lock().map_err(|e| e.to_string())?;
        if buf.is_empty() {
            return Err("Buffer is empty".to_string());
        }
        let report_id = buf[0];
        if report_id == 0x47 {
            if let Some(ref data) = cfg.feature_report_0x47 {
                let len = data.len().min(buf.len());
                buf[..len].copy_from_slice(&data[..len]);
                Ok(len)
            } else {
                Err("Feature report 0x47 not supported".to_string())
            }
        } else if report_id == 0x90 {
            Err("Feature report 0x90 not supported".to_string())
        } else {
            Err(format!("Unsupported feature report ID: 0x{:02X}", report_id))
        }
    }

    fn send_feature_report(&self, buf: &[u8]) -> Result<(), String> {
        let mut cfg = self.config.lock().map_err(|e| e.to_string())?;
        if let Some(ref err) = cfg.send_feature_error {
            return Err(err.clone());
        }
        cfg.sent_feature_reports.push(buf.to_vec());
        Ok(())
    }

    fn write_output_report(&self, buf: &[u8]) -> Result<usize, String> {
        let mut cfg = self.config.lock().map_err(|e| e.to_string())?;
        if let Some(ref err) = cfg.send_feature_error {
            return Err(err.clone());
        }
        cfg.sent_feature_reports.push(buf.to_vec());
        Ok(buf.len())
    }

    fn get_report_descriptor(&self, _buf: &mut [u8]) -> Result<usize, String> {
        Ok(0)
    }

    fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize, String> {
        let mut cfg = self.config.lock().map_err(|e| e.to_string())?;
        if !cfg.pushed_reports.is_empty() {
            let next_report = cfg.pushed_reports.remove(0);
            let len = next_report.len().min(buf.len());
            buf[..len].copy_from_slice(&next_report[..len]);
            Ok(len)
        } else if cfg.endless_timeouts {
            Ok(0)
        } else {
            Err("Push stream ended or device error".to_string())
        }
    }
}

#[derive(Debug, Clone)]
pub struct MockBackend {
    devices: Vec<Arc<Mutex<MockDeviceConfig>>>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MockBackend {
    pub fn new() -> Self {
        Self {
            devices: Vec::new(),
        }
    }

    pub fn add_interface(&mut self, config: MockDeviceConfig) {
        self.devices.push(Arc::new(Mutex::new(config)));
    }

    pub fn get_sent_feature_reports_for_path(&self, path: &str) -> Vec<Vec<u8>> {
        for dev_arc in &self.devices {
            if let Ok(cfg) = dev_arc.lock()
                && cfg.path == path
            {
                return cfg.sent_feature_reports.clone();
            }
        }
        Vec::new()
    }
}

impl HidBackend for MockBackend {
    type Device = MockDevice;

    fn enumerate(&self) -> Result<Vec<InterfaceInfo>, String> {
        let mut list = Vec::new();
        for dev_arc in &self.devices {
            let cfg = dev_arc.lock().map_err(|e| e.to_string())?;
            list.push(InterfaceInfo {
                path: cfg.path.clone(),
                vendor_id: cfg.vendor_id,
                product_id: cfg.product_id,
                usage_page: cfg.usage_page,
                usage: cfg.usage,
                bus_type: cfg.bus_type,
            });
        }
        Ok(list)
    }

    fn open_path(&self, path: &str) -> Result<Self::Device, String> {
        for dev_arc in &self.devices {
            let cfg = dev_arc.lock().map_err(|e| e.to_string())?;
            if cfg.path == path {
                if let Some(ref err) = cfg.open_error {
                    return Err(err.clone());
                }
                return Ok(MockDevice {
                    config: Arc::clone(dev_arc),
                });
            }
        }
        Err(format!("Mock device not found for path: {}", path))
    }

    fn probe_filtered_battery(&self, vendor_id: u16, product_id: u16) -> Option<u8> {
        for dev_arc in &self.devices {
            if let Ok(cfg) = dev_arc.lock()
                && cfg.vendor_id == vendor_id
                && cfg.product_id == product_id
                && let Some(pct) = cfg.filtered_battery_override
            {
                return Some(pct);
            }
        }
        None
    }
}

