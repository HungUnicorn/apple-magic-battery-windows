# Technical Specification: Apple Magic Accessories Battery Monitor & Touch Scroll Daemon (`apple-magic-battery-windows`)

## 1. Requirements

### 1.1 Objective & Scope
A lightweight, standalone utility written in Rust providing both on-demand battery monitoring and a background touch scrolling daemon for Apple Magic Keyboards and Apple Magic Mice connected to Windows 10/11 via **Bluetooth**.
- **In Scope:**
  - Standalone binary requiring zero installation, zero external runtime packages (`+crt-static`), and zero third-party drivers.
  - Operation over Microsoft's native Bluetooth mini-driver (`hidbth.sys`) without requiring Apple Boot Camp drivers or commercial software (e.g., Magic Utilities).
  - CLI query mode displaying accurate battery percentages in standard text, JSON (`--json`), and diagnostic dump (`--dump`).
  - Background **Standalone Rust Daemon** (`--daemon` / `--tray`) providing native touch scrolling via Win32 `SendInput` alongside continuous battery monitoring.
  - Complete elimination of Kernel-Mode Driver Signing / Test-Signing Mode (`bcdedit /set testsigning on` is NOT required; Secure Boot remains enabled).
- **Out of Scope:** USB-wired connections (charging only), Apple Magic Trackpads, and 2024 USB-C models.

### 1.2 Target Hardware & Identifiers
- **Vendor IDs (VID):** Over Bluetooth, Windows may present either Apple VID depending on Bluetooth Device ID records; both must be matched:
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

### 1.3 Driver Architecture Analysis & Physical Hardware Verification

#### Physical Hardware Diagnostic Findings (Windows 10 Physical Test)
Diagnostic measurements (`--dump`) on physical hardware confirmed the underlying driver mechanics:

```
Interface #2 (Magic Keyboard, Col01, Usage Page 0x0001, Usage 0x0006):
  get_input_report(0x90): Err(0x01 功能錯誤 - ERROR_INVALID_FUNCTION)
  read_timeout: Err(0x05 存取被拒 - ERROR_ACCESS_DENIED via mouclass/kbdclass)

Interface #3 (Magic Keyboard, Col02, Usage Page 0xFF00, Usage 0x0014):
  get_input_report(0x90): [0x90, 0x00, 0x64] -> Status: Normal, Battery: 100% (Verified Working)

Interface #1 (Magic Mouse 2 under Apple Boot Camp Driver AppleWirelessMouse64.sys):
  get_input_report(0x90): Err(0x01 功能錯誤 - ERROR_INVALID_FUNCTION)
  get_feature_report(0x90): Err(0x57 參數錯誤 - ERROR_INVALID_PARAMETER)
  read_timeout: Err(0x05 存取被拒 - ERROR_ACCESS_DENIED)
  Vendor Collection 0xFF00: Stripped and removed by Apple's filter driver
```

#### Why Kernel Drivers (`.sys`) Were Rejected for Open Source
1. **Commercial EV Code Signing Costs:** Windows 64-bit Kernel-Mode Code Signing (KMCS) requires an Extended Validation (EV) certificate ($300–$600/year recurring) and a registered corporate entity submitted to Microsoft Hardware Dev Center.
2. **Test Signing Mode Unacceptable:** Bypassing signing via `bcdedit /set testsigning on` leaves a permanent desktop watermark, breaks Secure Boot, and is immediately blocked by online gaming anti-cheat engines (Riot Vanguard, Easy Anti-Cheat, BattlEye).

#### The Solution: Native Microsoft Driver (`hidbth.sys`) + Standalone Rust Daemon
By replacing Apple's legacy `AppleWirelessMouse64.sys` driver with Microsoft's native Bluetooth HID driver (`hidbth.sys`):
1. **Vendor Collection `Usage Page 0xFF00` remains exposed to user space:** Win32 applications can open and query Report `0x90` directly without admin privileges.
2. **Touch Stream Accessible:** The daemon transmits the vendor initialization feature report (`0xF1`) over `0xFF00`, receives raw capacitive touch packets, and emits standard Windows wheel ticks via `SendInput(MOUSEEVENTF_WHEEL)`.
3. **Zero Kernel Risk & Zero Cost:** Runs in Ring 3 (user space) with no risk of Blue Screens (BSODs) and zero certificate licensing fees.

---

### 1.4 Communication Protocol & Read Strategy

#### Top-Level Collection Grouping
Windows maps Apple Bluetooth accessories via `hidbth.sys` into multiple top-level HID collection interfaces (`&Col01`, `&Col02`, etc.).
1. **Device Aggregation:** Group multiple HID interface paths belonging to the same physical accessory. Normalizes path segments by stripping `&ColNN` from the hardware ID and the trailing `&NNNN` collection index from the instance ID.
2. **Interface Prioritization:** Prioritizes the vendor-defined battery collection (`Usage Page 0xFF00`, typically `&Col02`) ahead of generic desktop collections (`0x0001`).

#### Prioritized Battery Read State Machine
1. **Step 1 (Pull Input Report `0x90`):** Query input report `0x90` (`IOCTL_HID_GET_INPUT_REPORT`). If returned length $\ge 3$ and `buf[2]` $\in [1, 100]$, report battery. (A reading of `0` is treated as placeholder/no-data).
2. **Step 2 (Push Stream `0x90`):** If pulled data is empty or `0`, listen for push reports via `read_timeout` in short chunks, up to **2000 ms total per device** (shared across its interfaces). Accept report if ID is `0x90` and `buf[2]` $\in [1, 100]$. If access is denied, stop listening on that interface and continue.
3. **Step 3 (Fallback Feature Report `0x47`):** Query standard HID battery strength feature report `0x47`. If returned length $\ge 2$ and `buf[1]` $\in [1, 100]$, report battery.
4. **Step 4 (Unavailable):** If all steps yield no valid level, report "battery unavailable" (normal condition for sleeping accessories, not an application error).

---

### 1.5 Touch Scrolling Engine Specification (Daemon Mode)

#### Multitouch Mode Handshake
Upon daemon startup or device reconnection:
- The daemon opens the Magic Mouse 2 vendor collection (`Usage Page 0xFF00`).
- Issues vendor feature report `0xF1` payload (`[0xF1, 0x02, 0x01]` or `[0xF1, 0x06, 0x01, 0x37]`) via `HidD_SetFeature` to switch the hardware from basic boot-mouse mode into multi-touch streaming mode.

#### Touch Packet Processing & Gesture Translation
- **Input Loop:** Event-driven read loop on `0xFF00` using non-blocking / overlapped I/O.
- **Delta Calculation:** Computes continuous $\Delta Y$ (vertical) and $\Delta X$ (horizontal) finger displacement.
- **Kinetic Scrolling / Friction:** Applies dampening curves and kinetic inertia when a finger lifts off the touch surface.
- **Event Dispatcher:** Injects scrolling events into the Windows active window queue using the Win32 API:
  - Vertical: `SendInput` with `MOUSEEVENTF_WHEEL` (`mouseData = delta_y * scroll_speed`).
  - Horizontal: `SendInput` with `MOUSEEVENTF_HWHEEL` (`mouseData = delta_x * scroll_speed`).
- **Resource Footprint:** 
  - Working set: $\le 5\text{ MB}$ RAM.
  - Idle CPU: $0.0\%$ (thread sleeps until an incoming hardware interrupt arrives).
  - Active scrolling CPU: $< 0.1\%$.

---

### 1.6 CLI & Daemon Output Specification

#### Command-Line Options
```text
apple-magic-battery-windows.exe [OPTIONS]

OPTIONS:
    -h, --help            Print help information
    -d, --dump            Print diagnostic HID communication dump
    -j, --json            Output battery results in structured JSON format
        --daemon          Run background touch scrolling and battery monitor daemon
        --tray            Run background daemon with system tray icon and tooltip
        --natural-scroll  Enable natural (reverse) scrolling direction
        --scroll-speed <N> Set scrolling sensitivity multiplier (default: 1.0)
```

#### Exit Codes
- `0`: Clean execution (successful read, battery unavailable, help display, or daemon cleanly terminated).
- `1`: Fatal error (failure to initialize Win32 HID subsystem, unrecognized command-line arguments).

#### Low-Battery Alert Specification
- **Threshold:** Standard Windows default threshold of **`10%`** ($\le 10\%$).
- **Notification Type:** Native non-intrusive Windows toast notification via WinRT / Shell Notification API.
- **Anti-Spam / Hysteresis:** Alert triggers once when dropping to $\le 10\%$; re-arms only after the accessory charges above **`20%`**.

---

### 1.7 Phased Delivery Plan
- **Phase 1 (Completed):** Standalone CLI query utility and diagnostic `--dump` mode verifying physical HID battery reads on Windows 10 hardware.
- **Phase 2 (Completed):** Structured JSON output (`--json`), multi-device disambiguation (`Device #1`, `Device #2`), and clean zero-warning builds.
- **Phase 3 (Current):** Standalone Rust Daemon (`--daemon` / `--tray`):
  - Multitouch initialization handshake (`0xF1`).
  - User-space touch scrolling engine via Win32 `SendInput`.
  - Background tray battery icon with periodic polling and 10% low-battery toast notifications.

---

## 2. Architecture Plan

### 2.1 Component Overview
```
+-------------------------------------------------------------+
|                        CLI / App Entry                      |
|                  (src/main.rs, src/lib.rs)                  |
+-------------------------------------------------------------+
             |                                    |
             v (CLI Mode)                         v (Daemon Mode: --daemon / --tray)
+-------------------------+              +-----------------------------------+
|   Query & Read Engine   |              |      Standalone Rust Daemon       |
|     (src/device.rs)     |              |          (src/daemon.rs)          |
|  - Aggregation & Sort   |              +-----------------------------------+
|  - 4-Step State Machine |                                |
+-------------------------+               +----------------+----------------+
             |                            |                                 |
             |                            v                                 v
             |               +-------------------------+       +-------------------------+
             |               |  Touch Scrolling Engine |       | Continuous Battery Mon  |
             |               |  - Handshake (0xF1)     |       | - 60s Periodic Read     |
             |               |  - Surface Delta Math   |       | - Low-Battery Toast     |
             |               |  - Win32 SendInput()    |       | - Tray Icon Percentage  |
             |               +-------------------------+       +-------------------------+
             |                            |                                 |
             +----------------------------+---------------------------------+
                                          |
+-------------------------------------------------------------+
|                  Hardware Communication Layer               |
|                   (src/hardware/mod.rs)                     |
|             Traits: HidBackend, HidDeviceHandle             |
+-------------------------------------------------------------+
                               |
               +---------------+---------------+
               |                               |
+-------------------------+       +-------------------------+
|   Windows Native Driver |       |    Mock Test Driver     |
| (src/hardware/windows.rs|       |  (src/hardware/mock.rs) |
|  - hidbth.sys via hidapi|       |  - In-memory simulation |
+-------------------------+       +-------------------------+
```

### 2.2 Dual Target Crate Layout (Library + Binary)
- `src/lib.rs`: Exposes public traits, modules, CLI validation, output formatting, and orchestrator `run_app`.
- `src/main.rs`: Executable entry point initializing `WindowsHidBackend` and routing to CLI or Daemon mode.
- `src/daemon.rs`: Standalone user-mode daemon loop handling `SendInput` scroll synthesis and tray notifications.
- `src/device.rs`: Device grouping and 4-step battery polling state machine.
- `src/parser.rs`: Pure packet decoders (`0x90`, `0x47`, `0xF1`, and touch matrix frames).
- `src/hardware/`: Hardware abstraction layer with real Windows `hidapi` driver and simulated `MockBackend`.

---

## 3. Verification Plan

### 3.1 Unit Testing Strategy (`src/parser.rs`)
Pure logic tests running under `cargo test` verifying:
1. **Report `0x90` Parsing:** Valid lengths, boundary percentages (`1%`, `100%`), trailing buffer tolerance, status flag isolation, and rejection of `0%` placeholder and out-of-bounds levels (`> 100%`).
2. **Report `0x47` Parsing:** Valid lengths, boundaries, and short buffer rejection.
3. **Device Matching:** Acceptance of target PIDs under both VIDs (`0x004C`, `0x05AC`), rejection of unknown PIDs, and exclusion of out-of-scope hardware.
4. **Transport Detection:** Path matching for Bluetooth HID UUID vs. USB device paths.

### 3.2 End-to-End Simulation Strategy (`tests/e2e.rs`)
Black-box integration tests using `MockBackend` exercising `run_app`:
1. **Immediate Pull Scenario:** Device returns valid `0x90` report immediately.
2. **Push Stream Sequence:** Device answers pull with `0%` placeholder, then emits valid reading over push stream.
3. **Driver-Hidden Interface Fallback:** Simulates fallback to standard `0x47` feature report.
4. **Multi-Collection Grouping:** Multiple interfaces (`Col01` + `Col02`) under one device produce exactly one output line.
5. **Timeout Handling:** Empty push queue cleanly reports "battery unavailable" with exit code 0.
6. **Diagnostic Dump Output:** Verifies `--dump` displays raw hex bytes, usage pages, and vendor/product IDs.

### 3.3 Hardware Acceptance Criteria (Physical Windows 10/11)
1. Run `apple-magic-battery-windows.exe` under Microsoft native driver: Verify accurate percentage readout for both Magic Keyboard and Magic Mouse 2.
2. Run `apple-magic-battery-windows.exe --daemon`: Verify smooth vertical/horizontal touch scrolling on Magic Mouse 2 alongside real-time battery status.
