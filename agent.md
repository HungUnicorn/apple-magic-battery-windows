# Technical Specification: Apple Magic Accessories Battery Monitor (`apple-magic-battery-windows`)

## 1. Requirements & Engineering Constraints

### 1.1 Objective & Scope
A lightweight, standalone utility written in Rust to query accurate battery percentages for Apple Magic Keyboards and Apple Magic Mice connected to Windows 10/11 via **Bluetooth**, while preserving native touch scrolling on the Magic Mouse 2.
- **In Scope:**
  - Standalone binary requiring zero external runtime packages (`+crt-static`).
  - Support for **both** native Magic Mouse 2 touch scrolling (via Apple's WHQL-signed `AppleWirelessMouse64.sys` filter driver) and accurate battery percentage readout (via temporary RAII-guarded Win32 SetupAPI filter bypass on the `BTHENUM` node).
  - Direct `< 5 ms` battery readout for Magic Keyboards operating under Microsoft's native `hidbth.sys` driver (`Col02`, `Usage Page 0xFF00`, Report `0x90`).
  - CLI query mode displaying battery percentages in standard text, structured JSON (`--json`), and full HID + PnP diagnostic dump (`--dump`).
  - Complete elimination of Windows Test-Signing Mode (`bcdedit /set testsigning on` is strictly forbidden; Secure Boot remains enabled).
  - Self-documenting code style: descriptive function and variable names instead of inline comments.
- **Out of Scope:** USB-wired connections (charging only), Apple Magic Trackpads, and 2024 USB-C models.

### 1.2 Target Hardware & Identifiers
- **Vendor IDs (VID):**
  - `0x004C`: Apple Inc. (Bluetooth SIG company identifier)
  - `0x05AC`: Apple Inc. (USB-IF vendor identifier)
- **Target Product IDs (PID):**
  | PID | Device Model | Connectivity |
  |---|---|---|
  | `0x0267` | Magic Keyboard (2015) | Bluetooth |
  | `0x026C` | Magic Keyboard with Numeric Keypad (2015) | Bluetooth |
  | `0x029C` | Magic Keyboard (2021) | Bluetooth |
  | `0x029A` | Magic Keyboard with Touch ID (2021) | Bluetooth |
  | `0x029F` | Magic Keyboard with Touch ID and Numeric Keypad (2021) | Bluetooth |
  | `0x0269` | Magic Mouse 2 | Bluetooth |
- **Transport Filter:** Bluetooth only. Must match `BusType::Bluetooth` or the Windows Bluetooth HID service UUID `{00001124-0000-1000-8000-00805F9B34FB}` in the device path.

---

## 2. Physical Hardware & Driver Architecture Findings (Windows 10/11 Verified)

### 2.1 HID Report Descriptor Comparison (`hidbth.sys` vs. `AppleWirelessMouse64.sys`)
Physical diagnostic dumps (`--dump`) on Windows confirmed the exact kernel behavior of both drivers:

#### A. Under Microsoft Native Bluetooth Driver (`hidbth.sys`)
1. **Magic Keyboard (`0x026C`):**
   - `Col01` (`Usage Page 0x0001, Usage 0x0006`, 132-byte descriptor): Declares Input Report `0x01` (Keyboard) and Feature Report `0x55` (`len=65`, `Usage Page 0xFF02`, returning the Bluetooth device name string). Locked for `ReadFile` by `kbdhid.sys`.
   - `Col02` (`Usage Page 0xFF00, Usage 0x0014`, 47-byte descriptor): Declares Input Report `0x90` (`len=3`, `Usage Page 0x85` Battery System). `get_input_report(0x90)` succeeds in `< 5 ms` (`[0x90, 0x00, 0x64]` $\rightarrow$ `100%`).
2. **Magic Mouse 2 (`0x0269`):**
   - `Col01` (`Usage Page 0x0001, Usage 0x0002`, 82-byte descriptor): Declares Input Report `0x12` (`len=6`: 1B ID + 1B buttons + 4B X/Y) and Feature Report `0x55` (`len=65`). Does **not** declare Feature Report `0xF1`. Because `hidclass.sys` validates all user-mode `HidD_SetFeature` requests against the parsed descriptor, `send_feature_report([0xF1, 0x02, 0x01])` is rejected in kernel mode with `0x57 (ERROR_INVALID_PARAMETER)` and `Col01` is locked by `mouhid.sys` (`0x05 ERROR_ACCESS_DENIED`).
   - `Col02` (`Usage Page 0xFF00, Usage 0x0014`, 57-byte descriptor): Declares **only** Input Report `0x90` (`len=3`). `get_input_report(0x90)` returns `[0x90, 0x00, 0x44]` $\rightarrow$ `68%`, but rejects `0xF1` with `0x01 (ERROR_INVALID_FUNCTION)`.

#### B. Under Apple Boot Camp Driver (`AppleWirelessMouse64.sys`)
- **PnP Attachment Point:** Attaches to `BTHENUM\{00001124-0000-1000-8000-00805F9B34FB}_VID&0001004C_PID&0269` via `Service: HidBth` and `LowerFilters: applewirelessmouse`.
- **Scrolling:** Because `AppleWirelessMouse64.sys` sits below `hidclass.sys` as a kernel filter driver, it sends the `0xF1` initialization packet directly to `bthport.sys` and translates touch reports into native Windows mouse wheel events. Switching `LowerFilters` on or off takes effect **immediately without rebooting**.
- **Battery Descriptor Replacement:** `AppleWirelessMouse64.sys` replaces the Magic Mouse 2's 2-collection descriptor with a single 126-byte descriptor inherited from the 2009 Magic Mouse 1 (Input `0x02`, Input `0x27`, Feature `0x47`). This hides `Col02` (`0x90`), while Magic Mouse 2 firmware rejects `0x47` (`0x57 ERROR_INVALID_PARAMETER`).

### 2.2 The Hybrid Solution: RAII-Guarded SetupAPI Filter Bypass (`AppleFilterBypassGuard`)
To achieve **both** native touch scrolling and accurate battery readout on the Magic Mouse 2 without custom unsigned kernel drivers:
1. During normal use, `LowerFilters = applewirelessmouse` remains active on the `BTHENUM` node so native scrolling works continuously.
2. When `apple-magic-battery-windows.exe` runs and detects a Magic Mouse 2 (`0x0269`) without `Col02` (`Usage Page 0xFF00`):
   - `AppleFilterBypassGuard::activate_for_product` opens the present device info set (`SetupDiGetClassDevsW`), locates the `BTHENUM` node with `SPDRP_LOWERFILTERS` containing `applewirelessmouse`, saves the original filter bytes, clears `SPDRP_LOWERFILTERS`, and calls `SetupDiCallClassInstaller(DIF_PROPERTYCHANGE)` (`DICS_PROPCHANGE`).
   - `poll_unfiltered_battery_collection` polls freshly initialized `HidApi` instances every `100 ms` (up to `6000 ms`) until `Col02` (`Usage Page 0xFF00`) enumerates, reads `get_input_report(0x90)`, and drops the `Col02` handle immediately.
   - After a `250 ms` handle-close settle delay (`POST_CLOSE_SETTLE_DELAY`), `AppleFilterBypassGuard::drop` restores `SPDRP_LOWERFILTERS = applewirelessmouse`, triggers `DICS_PROPCHANGE`, and waits (`wait_for_restored_mouse_interface` + `400 ms` settle delay) until the `AppleWirelessMouse` interface is completely back online before the process exits.
   - If a previous run was ever interrupted, `ensure_apple_filter_attached_if_missing` automatically re-attaches `LowerFilters = applewirelessmouse`.
3. **Why Periodic Background Polling Alerts Are Not Recommended for Magic Mouse 2:**
   - Because toggling `LowerFilters` on the `BTHENUM` node briefly reloads the Bluetooth mouse stack (pausing cursor movement for ~2 seconds), polling the mouse every minute in the background would interrupt active mouse usage. On-demand CLI execution (or running once at Windows Logon / Workstation Lock) is the recommended workflow.

---

## 3. Architecture & Module Layout

```text
+-------------------------------------------------------------+
|                        CLI / App Entry                      |
|                  (src/main.rs, src/lib.rs)                  |
+-------------------------------------------------------------+
              |                                    |
              v (CLI Query / Dump Mode)            v (Experimental Daemon Mode)
+-------------------------+              +-----------------------------------+
|   Query & Read Engine   |              |      Standalone Rust Daemon       |
|     (src/device.rs)     |              |          (src/daemon.rs)          |
|  - Collection Grouping  |              |  - Touch Tracker (src/scroll/)    |
|  - Battery Read Machine |              |  - Win32 SendInput Emitter        |
+-------------------------+              +-----------------------------------+
              |                                    |
              +-----------------+------------------+
                                |
+-------------------------------------------------------------+
|                  Hardware Communication Layer               |
|                   (src/hardware/mod.rs)                     |
|             Traits: HidBackend, HidDeviceHandle             |
+-------------------------------------------------------------+
                                |
                +---------------+---------------+
                |                               |
+-------------------------------+   +-------------------------+
|     Windows Native Driver     |   |    Mock Test Driver     |
|   (src/hardware/windows.rs)   |   |  (src/hardware/mock.rs) |
|  - hidapi + Win32 SetupAPI    |   |  - In-memory simulation |
|  - AppleFilterBypassGuard     |   +-------------------------+
+-------------------------------+
```

### Crate Modules
- `src/main.rs`: CLI entry point initializing `WindowsHidBackend` and `Win32ScrollEmitter`.
- `src/lib.rs`: Argument validation, device name disambiguation, JSON/text formatting, and `run_app_with_emitter`.
- `src/device.rs`: Multi-collection grouping (`extract_device_group_key`), battery read pipeline (`read_device_battery`), and HID descriptor/report diagnostic dumper (`dump_all_interfaces`).
- `src/daemon.rs`: Experimental user-space touch scrolling daemon and battery status cache.
- `src/parser/`:
  - `src/parser/mod.rs`: Public re-exports.
  - `src/parser/identity.rs`: Free functions for Apple VIDs/PIDs, model names, and Bluetooth HID service UUID path matching.
  - `src/parser/battery.rs`: Free functions for decoding battery report `0x90` and fallback feature report `0x47`.
  - `src/parser/touch.rs`: `TouchPhase` (`enum` + `impl`: `None`, `Start = 0x30`, `Drag = 0x40`, `Release = 0x70`) and `TouchPoint` (`struct` + `impl` for `0x12` multi-touch bitfield decoding).
- `src/scroll/`:
  - `src/scroll/mod.rs`: Public re-exports.
  - `src/scroll/emitter.rs`: `ScrollEmitter` trait, `Win32ScrollEmitter` (`SendInput`), and `MockScrollEmitter`.
  - `src/scroll/tracker.rs`: 16-slot per-finger state machine (`TouchSlotState`, `ScrollTracker`) preventing lift-off and re-touch coordinate jumps.
- `src/hardware/`:
  - `src/hardware/mod.rs`: `HidBackend` and `HidDeviceHandle` traits.
  - `src/hardware/windows.rs`: Real Windows `hidapi` backend plus Win32 SetupAPI `AppleFilterBypassGuard` and PnP node diagnostics.
  - `src/hardware/mock.rs`: In-memory mock hardware backend for unit and E2E tests.

---

## 4. Verification & Build Commands

```bash
# Run all 71 unit and E2E tests on macOS/Linux/Windows
cargo test

# Lint host and Windows target with zero warnings
cargo clippy --tests -- -D warnings
cargo xwin clippy --target x86_64-pc-windows-msvc --tests -- -D warnings

# Cross-compile standalone Windows x86_64 binary (+crt-static)
export PATH="/opt/homebrew/opt/llvm/bin:$PATH"
cargo xwin build --release --target x86_64-pc-windows-msvc
cp target/x86_64-pc-windows-msvc/release/apple-magic-battery-windows.exe ./apple-magic-battery-windows.exe
```
