# Specification: Apple Magic Accessories Battery Monitor for Windows 10 (`apple-magic-battery-windows`)

## 1. Project Overview & Objective
A lightweight, standalone command-line utility written in Rust to query and display the remaining battery percentage of Apple Magic Keyboards and Apple Magic Mice connected to Windows 10 via **Bluetooth**. USB connections are out of scope. At runtime, the executable requires no installation, external drivers, or runtime libraries on Windows 10.

The utility communicates directly with the devices via the Win32 HID subsystem (`hidapi` / `HidD_GetInputReport`) over Windows native mini-drivers (`hidbth.sys`), requiring no Apple Boot Camp drivers or proprietary software.

---

## 2. Technical Stack & Metadata
- **Language:** Rust (2024 Edition)
- **Target OS:** Windows 10 (x86_64) — targets: `x86_64-pc-windows-msvc` and `x86_64-pc-windows-gnu`
- **Crate Name:** `apple-magic-battery-windows`
- **Binary Name:** `apple-magic-battery-windows.exe`
- **Primary Dependency:** `hidapi = "2.6.7"` (latest release; minimum 2.6.4 is required for `HidDevice::get_input_report()`). Use the default C backend, not the `windows-native` feature, because `windows-native` does not provide `get_input_report()`. Declare it as a Windows-only dependency so `cargo test` builds on macOS/Linux without `libudev`:
  ```toml
  [target.'cfg(windows)'.dependencies]
  hidapi = "2.6.7"
  ```
- **Build Prerequisites:** Building `hidapi`'s C backend from source requires a C toolchain (MSVC Build Tools for `x86_64-pc-windows-msvc`, or MinGW-w64 for `x86_64-pc-windows-gnu`; or `cargo-xwin` when cross-compiling from macOS/Linux). At runtime on the target Windows 10 machine, the compiled binary is completely standalone.

---

## 3. Hardware Targets & Communication Protocol

### Hardware Identifiers
- **Vendor IDs (VID):** Over Bluetooth, Windows may report an Apple device with **either** of Apple's two vendor IDs, depending on the "vendor ID source" in the device's Bluetooth Device ID record. Both must be matched. The VID says nothing about the transport, so it must **not** be used to decide whether a device is Bluetooth or USB.
  - `0x004C`: Apple Inc. Bluetooth SIG company ID (Windows device path contains `VID&0001004C`)
  - `0x05AC`: Apple Inc. USB-IF vendor ID (Windows device path contains `VID&000205AC`; for example, the Magic Mouse 2 has been observed under both)
- **Product IDs (PID):** Lightning-era Magic Keyboards and the Magic Mouse 2 only (IDs as defined in the Linux kernel's `drivers/hid/hid-ids.h`):
  | PID | Device | Linux name |
  |---|---|---|
  | `0x0267` | Magic Keyboard (2015) | `MAGIC_KEYBOARD_2015` |
  | `0x026C` | Magic Keyboard with Numeric Keypad (2015) | `MAGIC_KEYBOARD_NUMPAD_2015` |
  | `0x029C` | Magic Keyboard (2021) | `MAGIC_KEYBOARD_2021` |
  | `0x029A` | Magic Keyboard with Touch ID (2021) | `MAGIC_KEYBOARD_FINGERPRINT_2021` |
  | `0x029F` | Magic Keyboard with Touch ID and Numeric Keypad (2021) | `MAGIC_KEYBOARD_NUMPAD_2021` |
  | `0x0269` | Magic Mouse 2 | `MAGICMOUSE2` |
- **Out of scope:** the 2024 USB-C models (keyboards `0x0320`–`0x0322`, Magic Mouse `0x0323`), all Magic Trackpads (`0x030E`, `0x0265`, `0x0324`), and older AA-battery devices (e.g. Magic Mouse v1 `0x030D`). Measurements from some of these devices are still cited in the Evidence table below, because they share the same battery protocol.

### HID Battery Report Protocol
Windows exposes Apple Bluetooth accessories as standard HID devices through its own Bluetooth HID driver (`hidbth.sys`). Two battery reports are known on Apple devices. The **primary** report `0x90` is shared by keyboards and mice; the **fallback** report `0x47` is tried only if `0x90` gives no reading.

#### Primary: Input report `0x90`
- **Report ID:** `0x90`
- **Report type:** **Input** report. This is not a Feature report (`get_feature_report(0x90)` has been measured to fail).
- **Response layout (minimum 3 bytes):**
  | Byte | Meaning |
  |---|---|
  | `buf[0]` | Report ID, must equal `0x90` |
  | `buf[1]` | Status flags. **Not interpreted** by this tool (the meaning of individual bits, including any charging bit, is unconfirmed). Printed raw by `--dump` only. |
  | `buf[2]` | Battery charge in percent, `1`–`100` |
- **`0` percent means "no data":** Some devices answer an on-demand request with the placeholder `[0x90, 0x00, 0x00]` (measured 10/10 times on the Magic Mouse 2024). A device at a real 0% cannot transmit, so a percent of `0` must be treated as "no reading", never displayed as 0%.

#### Fallback: Feature report `0x47`
- **Report ID:** `0x47`
- **Report type:** **Feature** report, requested with `HidDevice::get_feature_report()`.
- **Meaning:** the standard HID Battery Strength value (usage page `0x06` Generic Device Controls, usage `0x20`, logical range 0–100). Measured on the Magic Mouse v1 (`0x030D`) over Bluetooth, both with and without Apple's driver; it is the expected channel if a device has no `0xFF00` battery interface (for example, when Apple's mouse driver hides it).
- **Response layout (minimum 2 bytes):**
  | Byte | Meaning |
  |---|---|
  | `buf[0]` | Report ID, must equal `0x47` |
  | `buf[1]` | Battery charge in percent, `1`–`100` (`0` = "no data", same rule as above) |

#### Which HID interface
Windows splits each device into several HID interfaces, one per top-level collection (device path suffix `&Col01`, `&Col02`, …). The `0x90` report lives in the **vendor-defined collection, usage page `0xFF00`** (typically `&Col02`). Match on the usage page only: the usage number differs between sources (`0x14` measured on Windows over Bluetooth, `0x0B` in the Linux USB descriptor).

Interfaces of a matched device are tried in this order:
1. Interfaces with usage page `0xFF00`.
2. All remaining interfaces of the device (in case a model places the report elsewhere).

#### Read strategy (stop at the first valid reading)
1. **Pull `0x90`** (each interface, in the order above): Allocate a 64-byte buffer, set `buf[0] = 0x90`, and call `HidDevice::get_input_report()` (Win32 `IOCTL_HID_GET_INPUT_REPORT`). Windows requires the buffer to be at least as long as the device's declared input report length; a larger buffer is accepted, and the returned byte count gives the actual length. Pass `&buf[..n]` to `parse_battery_level`.
2. **Push `0x90`** (each interface): wait for a report the device sends on its own: call `HidDevice::read_timeout()` repeatedly until a total of **2000 ms** has elapsed, ignoring reports whose first byte is not `0x90`. This needs read access to the interface; if the handle was opened without access rights (see below), skip this step for that interface.
3. **Feature `0x47`** (each interface): Allocate a 64-byte buffer, set `buf[0] = 0x47`, call `HidDevice::get_feature_report()`, and pass `&buf[..n]` to `parse_battery_strength`. An error (the device has no such report) is expected on most devices and simply moves on.
4. If no step gives a valid reading, report the device as **"battery unavailable"**. This is a normal outcome (for example, an idle mouse may send nothing), not an error.

Opening a device: `HidDevice` handles are opened with `HidApi::open_path()`. If Windows refuses read/write access (it holds keyboard and mouse collections exclusively), `hidapi` automatically retries with no access rights requested, which is still sufficient for `get_input_report()` and `get_feature_report()`.

#### Apple drivers
The tool must **not require** any Apple driver: it reads the battery from the device through Windows' own Bluetooth HID stack. It must, however, also **work when Apple's drivers are installed**, because many Magic Mouse 2 owners install Apple's `applewirelessmouse` filter driver to get scrolling. That driver sits under Windows' HID stack and can change which HID interfaces Windows exposes (on the Magic Mouse 2024 it removes the `0xFF00` battery interface while scrolling is enabled). The read strategy above handles this by falling back to Feature `0x47` and by reporting "battery unavailable" rather than failing.

#### Evidence
| Device (Bluetooth) | Apple driver | Result | Source |
|---|---|---|---|
| Magic Keyboard `0x029C` | No | Pull `0x90` returns `[0x90, 0x00, pct]` | `hank1101444/WinMagicBattery`, `cpp/MK_battery.cpp` |
| Magic Keyboard with Numeric Keypad `0x026C` | No | Pull `0x90` on `Col02` returns pct at byte 2 | `fixtan/MagicKeyBattery`, `Program.cs` |
| Magic Mouse 2024 `0x0323` (not a target) | No | Pull `0x90` returns `[0x90, 0x00, 0x00]`; real values arrive only as pushed reports (e.g. `[0x90, 0x04, 0x2E]` = 46%) | `LesleyMurfin/magic-tray`, `docs/DRIVER-MATRIX.md` |
| Magic Mouse 2024 `0x0323` (not a target) | Yes | `0xFF00` interface removed while scrolling works; battery unreadable | `LesleyMurfin/magic-tray`, `docs/DRIVER-MATRIX.md` |
| Magic Mouse v1 `0x030D` (not a target) | Yes and no | No `0x90`; Feature `0x47` returns pct (97%) | `LesleyMurfin/magic-tray`, `docs/DRIVER-MATRIX.md` |
| Magic Mouse 2 `0x0269` | — | **Not measured by any known source** | — |

The `0x90` layout matches the Linux kernel drivers `drivers/hid/hid-apple.c` and `drivers/hid/hid-magicmouse.c`. In `hid-magicmouse.c`, the Magic Mouse 2's descriptor contains the same Power Device (`0x84`) / Battery System (`0x85`) battery section as the Magic Keyboard, and over Bluetooth the driver relies on reports the mouse sends on its own rather than polling.

> [!IMPORTANT]
> **Hardware verification required:** The Magic Mouse 2 (`0x0269`) has never been measured. Before implementation is finalized, run the diagnostic mode below with the mouse paired over Bluetooth in **both** setups: (a) stock Windows with no Apple driver, and (b) with Apple's `applewirelessmouse` driver installed.

- **Diagnostic mode (`apple-magic-battery-windows.exe --dump`):** For every HID interface of a matched device, print the VID, PID, bus type, usage page, usage, and path. Also print the raw bytes returned by `get_input_report(0x90)`, `get_feature_report(0x90)`, `get_feature_report(0x47)`, and any pushed reports received within 2000 ms, plus any error. The status-flag byte `buf[1]` of every `0x90` report is printed in hex and binary so that its bits can be identified later. This lets a user with the hardware confirm or correct this section.

---

## 4. Architecture & Modularity Requirements

To allow automated verification on platforms without physical Apple hardware (such as local macOS dev machines and GitHub Actions Linux/Windows runners), the project must be modularized into:

1. **Pure Logic / Parser Layer (`src/parser.rs`):**
   - Free of I/O and device handles.
   - Provides `parse_battery_level(buf: &[u8]) -> Option<u8>`, which returns `Some(buf[2])` only when `buf.len() >= 3`, `buf[0] == 0x90`, and `1 <= buf[2] <= 100`; otherwise it returns `None` (a percent of `0` is the "no data" placeholder). It does not inspect the status-flag byte `buf[1]`.
   - Provides `parse_battery_strength(buf: &[u8]) -> Option<u8>`, which returns `Some(buf[1])` only when `buf.len() >= 2`, `buf[0] == 0x47`, and `1 <= buf[1] <= 100`; otherwise it returns `None`.
   - Provides `is_supported_device(vendor_id: u16, product_id: u16) -> bool`, which returns `true` only when the VID is `0x05AC` **or** `0x004C` **and** the PID is one of the target PIDs.
   - Provides `is_bluetooth_hid_path(path: &str) -> bool`, which returns `true` when the path contains the Bluetooth HID service UUID `{00001124-0000-1000-8000-00805F9B34FB}` (case-insensitive).

2. **HID Abstraction Layer (`HidBackend` & `HidDeviceHandle` traits in `src/backend.rs`):**
   - Decouples the device read strategy from the underlying OS driver, enabling full end-to-end testing locally on macOS without real Windows hardware:
     ```rust
     pub trait HidDeviceHandle {
         fn get_input_report(&self, buf: &mut [u8]) -> Result<usize, String>;
         fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize, String>;
         fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String>;
     }

     pub struct InterfaceInfo {
         pub path: String,
         pub vendor_id: u16,
         pub product_id: u16,
         pub usage_page: u16,
         pub usage: u16,
         pub bus_type: BusType,
     }

     pub trait HidBackend {
         type Device: HidDeviceHandle;
         fn enumerate(&self) -> Result<Vec<InterfaceInfo>, String>;
         fn open_path(&self, path: &str) -> Result<Self::Device, String>;
     }
     ```
   - **Windows Implementation (`src/backend_windows.rs`, `#[cfg(windows)]`):**
     Wraps `hidapi::HidApi` and `hidapi::HidDevice`.
   - **Mock Implementation (`src/backend_mock.rs`, available in `cfg(test)` and non-Windows):**
     Configurable in-memory mock supplying synthetic devices, simulated report responses, push report queues, and failure modes.

3. **Device Query & Read Strategy Layer (`src/device.rs`):**
   - Platform-agnostic; generic over `B: HidBackend`.
   - Enumerates interfaces using `backend.enumerate()`. Keeps only interfaces passing `is_supported_device` **and** connected via Bluetooth (matched via `BusType::Bluetooth` or `is_bluetooth_hid_path`).
   - Groups interfaces into physical devices by VID, PID, and serial number / device path prefix.
   - Implements the prioritized read strategy (§3):
     1. Tries `0xFF00` usage page interfaces first, then remaining collections.
     2. Calls `device.get_input_report()` for `0x90`.
     3. If `0x90` pull returns placeholder (`0%`), calls `device.read_timeout()` up to 2000 ms waiting for pushed `0x90` reports.
     4. If still unresolved, falls back to `device.get_feature_report()` for `0x47`.
     5. If all fail, marks device as `"battery unavailable"`.

4. **Library Crate Root (`src/lib.rs`):**
   - The project uses a dual library/binary layout (`src/lib.rs` + `src/main.rs`).
   - `src/lib.rs` exports `pub mod parser;`, `pub mod backend;`, `pub mod device;`, and `pub fn run_app<B: HidBackend>(backend: B, args: &[String]) -> Result<(String, i32), String>`.
   - This enables external integration tests (`tests/e2e.rs`) to import and exercise the complete application logic programmatically.

5. **CLI Entry Point (`src/main.rs`):**
   - A thin binary entry point that parses command-line arguments.
   - On Windows, instantiates the real `WindowsHidBackend` from `backend_windows` and invokes `run_app()`.
   - Prints the formatted output to stdout/stderr and exits with the returned exit code (Exit Code `0` on success or clean run; nonzero on fatal HID API initialization failure).

---

## 5. Automated Testing Specification

All tests must be fully runnable locally via standard `cargo test` on any host OS (including macOS on MBP 2021 and Linux CI) without requiring Windows, elevated privileges, or physical hardware.

### 5.1 Pure Parser Unit Tests (`src/parser.rs`)

The code must include the following test suite:

```rust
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
```

### 5.2 Lightweight Local End-to-End (E2E) Test Suite (`tests/e2e.rs`)

To ensure the entire program (CLI arguments, device enumeration, collection grouping, read strategy state machine, formatting, and exit codes) functions correctly on the development machine (MBP 2021) without publishing releases or running manual tests, the project must include an automated integration test suite using `MockBackend`.

This executes the full application lifecycle via `run_app(mock_backend, args)` in milliseconds under `cargo test`:

```rust
#[cfg(test)]
mod e2e_tests {
    use apple_magic_battery_windows::backend_mock::{MockBackend, MockDeviceConfig};
    use apple_magic_battery_windows::run_app;

    #[test]
    fn test_e2e_magic_keyboard_pull_success() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard (2021)",
            vendor_id: 0x004C,
            product_id: 0x029C,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&029c&Col02#...",
            input_report_0x90: Some(vec![0x90, 0x00, 85]), // Pull immediately returns 85%
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &["--json".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains(r#""battery":85"#));
    }

    #[test]
    fn test_e2e_magic_mouse_push_sequence() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x05AC,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&000205ac_PID&0269&Col02#...",
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]), // Pull returns placeholder
            pushed_reports: vec![vec![0x90, 0x04, 46]],     // Push stream returns 46%
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("46%"));
    }

    #[test]
    fn test_e2e_apple_driver_hidden_interface_fallback_0x47() {
        let mut mock = MockBackend::new();
        // Simulates Apple driver hiding the 0xFF00 interface, exposing only standard Col01
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0x0001,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col01#...",
            input_report_0x90: None, // 0x90 unsupported or fails
            feature_report_0x47: Some(vec![0x47, 72]), // Standard battery strength fallback
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("72%"));
    }

    #[test]
    fn test_e2e_multi_collection_grouping() {
        let mut mock = MockBackend::new();
        let common_id = "a&31e5d054&2a&0001";
        // Col01: Standard keyboard collection
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard",
            vendor_id: 0x004C,
            product_id: 0x0267,
            usage_page: 0x0001,
            path: format!(r"\\?\HID#{{00001124-0000-1000-8000-00805f9b34fb}}_VID&0001004c_PID&0267&Col01#{common_id}#..."),
            ..Default::default()
        });
        // Col02: Vendor-defined battery collection (priority 1)
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard",
            vendor_id: 0x004C,
            product_id: 0x0267,
            usage_page: 0xFF00,
            path: format!(r"\\?\HID#{{00001124-0000-1000-8000-00805f9b34fb}}_VID&0001004c_PID&0267&Col02#{common_id}#..."),
            input_report_0x90: Some(vec![0x90, 0x00, 91]),
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        // Ensure both collections were grouped into ONE physical device entry, not two
        assert_eq!(output.matches("Magic Keyboard").count(), 1);
        assert!(output.contains("91%"));
    }

    #[test]
    fn test_e2e_timeout_battery_unavailable() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#...",
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]), // 0% placeholder
            pushed_reports: vec![], // No push reports arrive within timeout
            feature_report_0x47: None,
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.to_lowercase().contains("battery unavailable"));
    }

    #[test]
    fn test_e2e_dump_diagnostic_output() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x05AC,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&000205ac_PID&0269&Col02#...",
            input_report_0x90: Some(vec![0x90, 0x04, 50]),
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &["--dump".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("0x05AC"));
        assert!(output.contains("0x0269"));
        assert!(output.contains("0xFF00"));
    }
}
```

---

## 6. Implementation Roadmap & Phasing Plan

- **Phase 1 (Current):** Finish the CLI tool and `--dump` to verify HID battery reads on actual Windows 10 hardware.
- **Phase 2:** Add JSON output (`--json`) and quiet exit codes so power users can easily script it.
- **Phase 3:** Add a secondary binary (or flag like `apple-magic-battery-windows --tray`) that runs quietly in the system tray with a 10% low-battery toast alert (using standard Windows 10% threshold, with hysteresis re-arming above 20%).

