//! Real Windows HID hardware driver using `hidapi` and Win32 SetupAPI / Configuration Manager.

use super::{BusType, HidBackend, HidDeviceHandle, InterfaceInfo};
use crate::parser::{is_bluetooth_hid_path, parse_battery_level};
use hidapi::{BusType as HidBusType, HidApi, HidDevice};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DICS_PROPCHANGE, DIF_PROPERTYCHANGE, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SPDRP_CLASS, SPDRP_DEVICEDESC, SPDRP_HARDWAREID, SPDRP_LOWERFILTERS, SPDRP_SERVICE,
    SPDRP_UPPERFILTERS, SP_CLASSINSTALL_HEADER, SP_DEVINFO_DATA, SP_PROPCHANGE_PARAMS,
    SetupDiCallClassInstaller, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW,
    SetupDiSetClassInstallParamsW, SetupDiSetDeviceRegistryPropertyW,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Registry::{REG_MULTI_SZ, REG_SZ};

const APPLE_FILTER_DRIVER_KEYWORD: &str = "applewirelessmouse";
const USAGE_PAGE_APPLE_BATTERY: u16 = 0xFF00;
const USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x0001;
const REPORT_ID_BATTERY_INPUT: u8 = 0x90;
const FILTER_BYPASS_POLL_TIMEOUT: Duration = Duration::from_millis(6000);
const FILTER_BYPASS_POLL_INTERVAL: Duration = Duration::from_millis(100);
const POST_CLOSE_SETTLE_DELAY: Duration = Duration::from_millis(250);
const POST_RESTORE_SETTLE_DELAY: Duration = Duration::from_millis(400);
const RESTORE_VERIFY_TIMEOUT: Duration = Duration::from_millis(3000);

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

    fn send_feature_report(&self, buf: &[u8]) -> Result<(), String> {
        self.device.send_feature_report(buf).map_err(|e| e.to_string())
    }

    fn write_output_report(&self, buf: &[u8]) -> Result<usize, String> {
        self.device.write(buf).map_err(|e| e.to_string())
    }

    fn get_report_descriptor(&self, buf: &mut [u8]) -> Result<usize, String> {
        self.device.get_report_descriptor(buf).map_err(|e| e.to_string())
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String> {
        self.device.read_timeout(buf, timeout_ms).map_err(|e| e.to_string())
    }
}

struct DevInfoListGuard {
    handle: HDEVINFO,
}

impl DevInfoListGuard {
    fn open_present_devices() -> Option<Self> {
        let handle = unsafe {
            SetupDiGetClassDevsW(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_ALLCLASSES | DIGCF_PRESENT,
            )
        };
        if handle == INVALID_HANDLE_VALUE as HDEVINFO || handle == 0 {
            None
        } else {
            Some(Self { handle })
        }
    }
}

impl Drop for DevInfoListGuard {
    fn drop(&mut self) {
        unsafe {
            SetupDiDestroyDeviceInfoList(self.handle);
        }
    }
}

fn read_device_instance_id(dev_info: HDEVINFO, dev_data: &SP_DEVINFO_DATA) -> String {
    let mut buffer = [0u16; 512];
    let mut required_size = 0u32;
    let succeeded = unsafe {
        SetupDiGetDeviceInstanceIdW(
            dev_info,
            dev_data,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut required_size,
        )
    };
    if succeeded == 0 {
        return String::new();
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn read_raw_registry_property(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    property: u32,
) -> Option<(u32, Vec<u8>)> {
    let mut reg_type = 0u32;
    let mut buffer = vec![0u8; 1024];
    let mut required_size = 0u32;
    let succeeded = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            dev_info,
            dev_data,
            property,
            &mut reg_type,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut required_size,
        )
    };
    if succeeded == 0 {
        return None;
    }
    buffer.truncate(required_size as usize);
    Some((reg_type, buffer))
}

fn decode_utf16_registry_bytes(raw_bytes: &[u8]) -> Vec<String> {
    let u16_words: Vec<u16> = raw_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    u16_words
        .split(|&ch| ch == 0)
        .filter(|slice| !slice.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn encode_multi_sz_utf16_bytes(entries: &[String]) -> Vec<u8> {
    let mut words: Vec<u16> = Vec::new();
    for entry in entries {
        words.extend(entry.encode_utf16());
        words.push(0);
    }
    words.push(0);
    words.into_iter().flat_map(u16::to_le_bytes).collect()
}

fn invoke_setupdi_state_change(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    state_change: u32,
) -> Result<(), String> {
    let params = SP_PROPCHANGE_PARAMS {
        ClassInstallHeader: SP_CLASSINSTALL_HEADER {
            cbSize: std::mem::size_of::<SP_CLASSINSTALL_HEADER>() as u32,
            InstallFunction: DIF_PROPERTYCHANGE,
        },
        StateChange: state_change,
        Scope: DICS_FLAG_GLOBAL,
        HwProfile: 0,
    };

    let set_ok = unsafe {
        SetupDiSetClassInstallParamsW(
            dev_info,
            dev_data,
            &params.ClassInstallHeader,
            std::mem::size_of::<SP_PROPCHANGE_PARAMS>() as u32,
        )
    };
    if set_ok == 0 {
        return Err(format!(
            "SetupDiSetClassInstallParamsW({state_change}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    let call_ok = unsafe { SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, dev_info, dev_data) };
    if call_ok == 0 {
        return Err(format!(
            "SetupDiCallClassInstaller({state_change}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    Ok(())
}

fn restart_device_node(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    log: &mut String,
) -> Result<(), String> {
    match invoke_setupdi_state_change(dev_info, dev_data, DICS_PROPCHANGE) {
        Ok(()) => {
            log.push_str("  Restart(DICS_PROPCHANGE): Ok\n");
            Ok(())
        }
        Err(e) => {
            log.push_str(&format!("  Restart(DICS_PROPCHANGE): Err({e})\n"));
            Err(e)
        }
    }
}

fn ensure_apple_filter_attached_if_missing(vendor_id: u16, product_id: u16, log: &mut String) {
    let Some(dev_info_guard) = DevInfoListGuard::open_present_devices() else {
        return;
    };
    let pid_pattern = format!("pid&{:04x}", product_id);
    let vid_pattern = format!("vid&0001{:04x}", vendor_id);
    let bthenum_hid_prefix = "bthenum\\{00001124-0000-1000-8000-00805f9b34fb}";

    let mut index = 0u32;
    loop {
        let mut dev_data: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        dev_data.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInfo(dev_info_guard.handle, index, &mut dev_data) } == 0 {
            break;
        }
        index += 1;

        let instance_id =
            read_device_instance_id(dev_info_guard.handle, &dev_data).to_ascii_lowercase();
        if !instance_id.starts_with(bthenum_hid_prefix)
            || !instance_id.contains(&pid_pattern)
            || !instance_id.contains(&vid_pattern)
        {
            continue;
        }

        let has_apple_filter =
            read_raw_registry_property(dev_info_guard.handle, &dev_data, SPDRP_LOWERFILTERS)
                .map(|(_, bytes)| {
                    decode_utf16_registry_bytes(&bytes)
                        .iter()
                        .any(|s| s.to_ascii_lowercase().contains(APPLE_FILTER_DRIVER_KEYWORD))
                })
                .unwrap_or(false);

        if !has_apple_filter {
            let filter_bytes =
                encode_multi_sz_utf16_bytes(&[APPLE_FILTER_DRIVER_KEYWORD.to_string()]);
            let set_ok = unsafe {
                SetupDiSetDeviceRegistryPropertyW(
                    dev_info_guard.handle,
                    &mut dev_data,
                    SPDRP_LOWERFILTERS,
                    filter_bytes.as_ptr(),
                    filter_bytes.len() as u32,
                )
            };
            if set_ok != 0 {
                log.push_str("  Recovered missing LowerFilters=applewirelessmouse on BTHENUM node.\n");
                let _ = restart_device_node(dev_info_guard.handle, &dev_data, log);
                std::thread::sleep(POST_RESTORE_SETTLE_DELAY);
            }
        }
    }
}

struct SavedDeviceNodeFilter {
    dev_data: SP_DEVINFO_DATA,
    property: u32,
    original_bytes: Vec<u8>,
}

struct AppleFilterBypassGuard {
    dev_info_guard: DevInfoListGuard,
    saved_nodes: Vec<SavedDeviceNodeFilter>,
    vendor_id: u16,
    product_id: u16,
}

impl AppleFilterBypassGuard {
    fn activate_for_product(
        vendor_id: u16,
        product_id: u16,
        log: &mut String,
    ) -> Option<Self> {
        let Some(dev_info_guard) = DevInfoListGuard::open_present_devices() else {
            log.push_str("  Failed to open SetupDiGetClassDevsW.\n");
            return None;
        };
        let pid_pattern = format!("pid&{:04x}", product_id);
        let vid_pattern = format!("vid&0001{:04x}", vendor_id);
        let alt_vid_pattern = format!("vid_{:04x}", vendor_id);

        let mut saved_nodes = Vec::new();
        let mut index = 0u32;

        loop {
            let mut dev_data: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
            dev_data.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            let enum_ok =
                unsafe { SetupDiEnumDeviceInfo(dev_info_guard.handle, index, &mut dev_data) };
            if enum_ok == 0 {
                break;
            }
            index += 1;

            let instance_id =
                read_device_instance_id(dev_info_guard.handle, &dev_data).to_ascii_lowercase();
            if !instance_id.contains(&pid_pattern)
                || (!instance_id.contains(&vid_pattern) && !instance_id.contains(&alt_vid_pattern))
            {
                continue;
            }

            for property in [SPDRP_LOWERFILTERS, SPDRP_UPPERFILTERS] {
                let Some((_reg_type, original_bytes)) =
                    read_raw_registry_property(dev_info_guard.handle, &dev_data, property)
                else {
                    continue;
                };

                let entries = decode_utf16_registry_bytes(&original_bytes);
                if !entries
                    .iter()
                    .any(|entry| entry.to_ascii_lowercase().contains(APPLE_FILTER_DRIVER_KEYWORD))
                {
                    continue;
                }

                log.push_str(&format!(
                    "  Matched filtered node: {instance_id} (property={property}, entries={entries:?})\n"
                ));

                let remaining_entries: Vec<String> = entries
                    .into_iter()
                    .filter(|entry| {
                        !entry.to_ascii_lowercase().contains(APPLE_FILTER_DRIVER_KEYWORD)
                    })
                    .collect();

                let set_ok = if remaining_entries.is_empty() {
                    unsafe {
                        SetupDiSetDeviceRegistryPropertyW(
                            dev_info_guard.handle,
                            &mut dev_data,
                            property,
                            std::ptr::null(),
                            0,
                        )
                    }
                } else {
                    let updated_bytes = encode_multi_sz_utf16_bytes(&remaining_entries);
                    unsafe {
                        SetupDiSetDeviceRegistryPropertyW(
                            dev_info_guard.handle,
                            &mut dev_data,
                            property,
                            updated_bytes.as_ptr(),
                            updated_bytes.len() as u32,
                        )
                    }
                };

                if set_ok == 0 {
                    log.push_str(&format!(
                        "  SetupDiSetDeviceRegistryPropertyW failed: {}\n",
                        std::io::Error::last_os_error()
                    ));
                    continue;
                }
                log.push_str("  SetupDiSetDeviceRegistryPropertyW(clear filter): Ok\n");

                if restart_device_node(dev_info_guard.handle, &dev_data, log).is_ok() {
                    saved_nodes.push(SavedDeviceNodeFilter {
                        dev_data,
                        property,
                        original_bytes,
                    });
                } else {
                    unsafe {
                        SetupDiSetDeviceRegistryPropertyW(
                            dev_info_guard.handle,
                            &mut dev_data,
                            property,
                            original_bytes.as_ptr(),
                            original_bytes.len() as u32,
                        );
                    }
                }
            }
        }

        if saved_nodes.is_empty() {
            None
        } else {
            Some(Self {
                dev_info_guard,
                saved_nodes,
                vendor_id,
                product_id,
            })
        }
    }
}

fn wait_for_restored_mouse_interface(vendor_id: u16, product_id: u16) {
    let start = Instant::now();
    while start.elapsed() < RESTORE_VERIFY_TIMEOUT {
        if let Ok(fresh_api) = HidApi::new() {
            let mut has_mouse = false;
            let mut has_col02 = false;
            for dev_info in fresh_api.device_list() {
                if dev_info.vendor_id() == vendor_id && dev_info.product_id() == product_id {
                    if dev_info.usage_page() == USAGE_PAGE_GENERIC_DESKTOP {
                        has_mouse = true;
                    }
                    if dev_info.usage_page() == USAGE_PAGE_APPLE_BATTERY {
                        has_col02 = true;
                    }
                }
            }
            if has_mouse && !has_col02 {
                break;
            }
        }
        std::thread::sleep(FILTER_BYPASS_POLL_INTERVAL);
    }
}

impl Drop for AppleFilterBypassGuard {
    fn drop(&mut self) {
        std::thread::sleep(POST_CLOSE_SETTLE_DELAY);
        let mut restore_log = String::new();
        for node in &mut self.saved_nodes {
            unsafe {
                SetupDiSetDeviceRegistryPropertyW(
                    self.dev_info_guard.handle,
                    &mut node.dev_data,
                    node.property,
                    node.original_bytes.as_ptr(),
                    node.original_bytes.len() as u32,
                );
            }
            let _ = restart_device_node(
                self.dev_info_guard.handle,
                &node.dev_data,
                &mut restore_log,
            );
        }
        wait_for_restored_mouse_interface(self.vendor_id, self.product_id);
        std::thread::sleep(POST_RESTORE_SETTLE_DELAY);
    }
}

fn poll_unfiltered_battery_collection(
    vendor_id: u16,
    product_id: u16,
    log: &mut String,
) -> Option<u8> {
    let start = Instant::now();
    let mut iterations = 0usize;
    let mut last_seen_interfaces = Vec::new();

    while start.elapsed() < FILTER_BYPASS_POLL_TIMEOUT {
        iterations += 1;
        if let Ok(fresh_api) = HidApi::new() {
            last_seen_interfaces.clear();
            for dev_info in fresh_api.device_list() {
                if dev_info.vendor_id() == vendor_id && dev_info.product_id() == product_id {
                    let path = dev_info.path().to_str().unwrap_or_default();
                    last_seen_interfaces.push(format!(
                        "UP=0x{:04X}:U=0x{:04X}",
                        dev_info.usage_page(),
                        dev_info.usage()
                    ));
                    if dev_info.usage_page() == USAGE_PAGE_APPLE_BATTERY
                        && is_bluetooth_hid_path(path)
                        && let Ok(handle) = dev_info.open_device(&fresh_api)
                    {
                        let mut buf = [0u8; 64];
                        buf[0] = REPORT_ID_BATTERY_INPUT;
                        match handle.get_input_report(&mut buf) {
                            Ok(bytes_read) => {
                                if let Some(pct) = parse_battery_level(&buf[..bytes_read]) {
                                    log.push_str(&format!(
                                        "  Col02 battery read succeeded on poll #{iterations} ({:?}): {pct}%\n",
                                        start.elapsed()
                                    ));
                                    return Some(pct);
                                }
                            }
                            Err(err) => {
                                log.push_str(&format!(
                                    "  Col02 get_input_report(0x90) error on poll #{iterations}: {err}\n"
                                ));
                            }
                        }
                    }
                }
            }
        }
        std::thread::sleep(FILTER_BYPASS_POLL_INTERVAL);
    }
    log.push_str(&format!(
        "  Timed out after {iterations} polls ({:?}); interfaces seen for 0x{product_id:04X}: {:?}\n",
        start.elapsed(),
        last_seen_interfaces
    ));
    None
}

fn format_pnp_property_values(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    property: u32,
) -> String {
    let Some((reg_type, bytes)) = read_raw_registry_property(dev_info, dev_data, property) else {
        return "none".to_string();
    };
    if reg_type == REG_SZ || reg_type == REG_MULTI_SZ {
        let strings = decode_utf16_registry_bytes(&bytes);
        if strings.is_empty() {
            "empty".to_string()
        } else {
            strings.join(", ")
        }
    } else {
        format!("type={reg_type}, len={}", bytes.len())
    }
}

pub struct WindowsHidBackend;

impl WindowsHidBackend {
    pub fn new() -> Result<Self, String> {
        let _ = HidApi::new().map_err(|e| format!("Failed to initialize HID API: {e}"))?;
        Ok(Self)
    }
}

impl HidBackend for WindowsHidBackend {
    type Device = WindowsHidDevice;

    fn enumerate(&self) -> Result<Vec<InterfaceInfo>, String> {
        let api = HidApi::new().map_err(|e| format!("Failed to initialize HID API: {e}"))?;
        let mut interfaces = Vec::new();
        for dev in api.device_list() {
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
        let api = HidApi::new().map_err(|e| format!("Failed to initialize HID API: {e}"))?;
        let c_path = std::ffi::CString::new(path).map_err(|e| e.to_string())?;
        let device = api.open_path(&c_path).map_err(|e| e.to_string())?;
        Ok(WindowsHidDevice { device })
    }

    fn probe_filtered_battery(&self, vendor_id: u16, product_id: u16) -> Option<u8> {
        let mut unused_log = String::new();
        let _bypass_guard =
            AppleFilterBypassGuard::activate_for_product(vendor_id, product_id, &mut unused_log)?;
        let result = poll_unfiltered_battery_collection(vendor_id, product_id, &mut unused_log);
        drop(_bypass_guard);
        ensure_apple_filter_attached_if_missing(vendor_id, product_id, &mut unused_log);
        result
    }

    fn dump_pnp_diagnostics(&self) -> String {
        let mut out = String::from("\n=== PnP Device Node Diagnostics ===\n");
        ensure_apple_filter_attached_if_missing(0x004C, 0x0269, &mut out);

        let Some(dev_info_guard) = DevInfoListGuard::open_present_devices() else {
            out.push_str("  Failed to open SetupAPI device info list.\n");
            return out;
        };

        let mut index = 0u32;
        let mut count = 0usize;

        loop {
            let mut dev_data: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
            dev_data.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            let enum_ok =
                unsafe { SetupDiEnumDeviceInfo(dev_info_guard.handle, index, &mut dev_data) };
            if enum_ok == 0 {
                break;
            }
            index += 1;

            let instance_id = read_device_instance_id(dev_info_guard.handle, &dev_data);
            let lower_id = instance_id.to_ascii_lowercase();
            if !lower_id.contains("004c") && !lower_id.contains("05ac") {
                continue;
            }

            count += 1;
            let desc = format_pnp_property_values(
                dev_info_guard.handle,
                &dev_data,
                SPDRP_DEVICEDESC,
            );
            let class = format_pnp_property_values(dev_info_guard.handle, &dev_data, SPDRP_CLASS);
            let service =
                format_pnp_property_values(dev_info_guard.handle, &dev_data, SPDRP_SERVICE);
            let lower_filters =
                format_pnp_property_values(dev_info_guard.handle, &dev_data, SPDRP_LOWERFILTERS);
            let upper_filters =
                format_pnp_property_values(dev_info_guard.handle, &dev_data, SPDRP_UPPERFILTERS);
            let hardware_ids =
                format_pnp_property_values(dev_info_guard.handle, &dev_data, SPDRP_HARDWAREID);

            out.push_str(&format!(
                "Node #{count}:\n  InstanceId: {instance_id}\n  Description: {desc}\n  Class: {class}\n  Service: {service}\n  LowerFilters: {lower_filters}\n  UpperFilters: {upper_filters}\n  HardwareIDs: {hardware_ids}\n"
            ));
        }

        if count == 0 {
            out.push_str("  No Apple PnP nodes found.\n");
        }

        out
    }
}
