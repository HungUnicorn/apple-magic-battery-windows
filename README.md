# Apple Magic Battery Monitor & Touch Scroll Daemon for Windows (`apple-magic-battery-windows`)

A lightweight, standalone utility written in Rust to query battery percentage and enable smooth touch scrolling for Apple Magic Keyboards and Apple Magic Mice connected to Windows 10/11 via **Bluetooth**.

---

## Motivation

When using Apple accessories on a Windows PC over Bluetooth, users encounter a frustrating dilemma:
- **Apple's official Boot Camp driver (`AppleWirelessMouse64.sys`)** enables touch scrolling for the Magic Mouse, but it was designed as an input-only filter that strips out vendor-defined HID collections—making the battery percentage completely unreadable (`ERROR_INVALID_FUNCTION`).
- **Microsoft's native Bluetooth driver (`hidbth.sys`)** preserves the vendor battery interface (`Usage Page 0xFF00`), but does not translate touch gestures, leaving scrolling broken.
- **Commercial solutions** (such as Magic Utilities) charge annual recurring subscriptions ($15–$17/year) to fund expensive EV code-signing certificates.

**The goal of this repository is to support both touch scrolling and battery display for free and open source:**
A standalone, lightweight Rust application running directly on top of Microsoft's native driver that provides accurate battery percentage monitoring alongside a smooth user-space touch scrolling daemon—requiring **zero paid subscriptions, zero kernel drivers, and zero security-compromising Test Signing modes**.

---

## Features

- **Truly Standalone Binary:** Zero external runtime dependencies (`vcruntime140.dll` is statically linked via `+crt-static`). No installation, Apple Boot Camp drivers, or background services required.
- **Robust 4-Step Read Strategy:**
  1. **Pull Input Report `0x90`:** Immediate battery reading via `IOCTL_HID_GET_INPUT_REPORT`.
  2. **Push Stream Stream Listening:** Listens for spontaneous `0x90` reports with a shared 2000 ms total deadline per physical device.
  3. **Fallback Feature Report `0x47`:** Reads the standard HID battery strength feature report (handles cases where filter drivers conceal vendor reports).
  4. **Sleeping Device Tolerance:** Reports "Battery unavailable" cleanly with exit code `0` if an accessory is asleep.
- **Multi-Device Disambiguation:** When multiple devices of the same model are paired, automatically indexes them (e.g., `Magic Mouse 2 #1: 45%` and `Magic Mouse 2 #2: 80%`).
- **Structured JSON Output:** `--json` mode for scripting and third-party dashboards.
- **Diagnostic Dump:** `--dump` prints raw hex reports and status-byte breakdowns for troubleshooting.
- **Cross-Platform Testability:** Fully simulated in-memory hardware layer (`src/hardware/mock.rs`), allowing unit and E2E tests to run on macOS and Linux CI without physical accessories.

---

## Supported Hardware

| Product ID | Device Model | Connectivity |
|---|---|---|
| `0x0267` | Magic Keyboard (2015) | Bluetooth |
| `0x026C` | Magic Keyboard with Numeric Keypad (2015) | Bluetooth |
| `0x029C` | Magic Keyboard (2021) | Bluetooth |
| `0x029A` | Magic Keyboard with Touch ID (2021) | Bluetooth |
| `0x029F` | Magic Keyboard with Touch ID and Numeric Keypad (2021) | Bluetooth |
| `0x0269` | Magic Mouse 2 | Bluetooth |

> **Vendor IDs Supported:** Both `0x004C` (Apple Bluetooth SIG ID) and `0x05AC` (Apple USB-IF ID) are supported.  
> **Out of Scope:** USB-wired connections (charging only), Magic Trackpads, and 2024 USB-C models.

---

## Usage

### 1. Standard Output
```cmd
apple-magic-battery-windows.exe
```
Output:
```text
Magic Keyboard (2021): 85%
Magic Mouse 2: 64%
```

### 2. Structured JSON Output (`--json` / `-j`)
```cmd
apple-magic-battery-windows.exe --json
```
Output:
```json
[
  {"name":"Magic Keyboard (2021)","vendor_id":"0x004c","product_id":"0x029c","battery":85},
  {"name":"Magic Mouse 2","vendor_id":"0x05ac","product_id":"0x0269","battery":64}
]
```
*(If a device's battery is unavailable, `"battery": null` is returned).*

### 3. Diagnostic Dump Mode (`--dump` / `-d`)
```cmd
apple-magic-battery-windows.exe --dump
```
Enumerates all matched Bluetooth HID interfaces, displaying VID, PID, Bus Type, Usage Page, Path, and raw hex bytes for `0x90` and `0x47` reports.

### 4. Help Information (`--help` / `-h`)
```cmd
apple-magic-battery-windows.exe --help
```

### Exit Codes
- `0`: Clean execution (successful read, battery unavailable, help display, or no devices found).
- `1`: Fatal error (failure to initialize Win32 HID subsystem or unrecognized command-line arguments).

---

## Building from Source

### Building on Windows (Native MSVC)

#### Prerequisites:
1. [Rust](https://rustup.rs/) (edition 2024 / rustc 1.85+).
2. **Visual Studio C++ Build Tools** (Desktop development with C++).

#### Build Command:
```cmd
cargo build --release
```

The compiled standalone executable will be generated at:
```cmd
target\release\apple-magic-battery-windows.exe
```

> **Note on Static Linking:** The included `.cargo/config.toml` configures `-C target-feature=+crt-static` for MSVC targets. The resulting binary statically embeds the C runtime routines (`libcmt.lib`), meaning it can be copied to any Windows 10 machine without requiring the Microsoft Visual C++ Redistributable (`vcruntime140.dll`).

---

### Cross-Compiling on macOS (Apple Silicon & Intel)

You can cross-compile the Windows `.exe` directly from macOS using `cargo-xwin` and LLVM.

#### Prerequisites:
1. **Add the Windows MSVC Rust target:**
   ```bash
   rustup target add x86_64-pc-windows-msvc
   ```
2. **Install LLVM & LLD via Homebrew:**
   ```bash
   brew install llvm lld
   ```
3. **Install `cargo-xwin`:**
   ```bash
   cargo install cargo-xwin
   ```

#### Build Command:
Because Homebrew's LLVM is keg-only, add LLVM to your `PATH` before invoking `cargo-xwin`:

```bash
# On Apple Silicon (M1/M2/M3/M4):
export PATH="/opt/homebrew/opt/llvm/bin:$PATH"

# On Intel Mac:
# export PATH="/usr/local/opt/llvm/bin:$PATH"

cargo xwin build --release --target x86_64-pc-windows-msvc
```

The compiled binary will be located at:
```bash
target/x86_64-pc-windows-msvc/release/apple-magic-battery-windows.exe
```

---

## Running Automated Tests

All business logic, multi-collection grouping, report parsing, and timeouts are fully covered by automated unit and E2E simulation tests. They run out of the box on **macOS**, **Linux**, and **Windows** without physical accessories or elevated permissions:

```bash
cargo test
cargo clippy --tests
```

---

## Project Structure

```
.
├── .cargo/
│   └── config.toml          # Enforces +crt-static for standalone MSVC builds
├── src/
│   ├── main.rs              # CLI entry point
│   ├── lib.rs               # Orchestrator, CLI validation, output formatters
│   ├── device.rs            # Multi-collection grouping & 4-step read state machine
│   ├── parser.rs            # Packet decoders (0x90 input, 0x47 feature) & predicates
│   └── hardware/            # Hardware abstraction layer
│       ├── mod.rs           # Core traits (HidBackend, HidDeviceHandle)
│       ├── windows.rs       # Real Windows hidapi driver implementation
│       └── mock.rs          # In-memory simulator for unit & integration testing
├── tests/
│   └── e2e.rs               # End-to-end integration tests using MockBackend
├── agent.md                 # Technical specification & architecture design
└── review.md                # Specification review findings & resolutions
```

---

## License

MIT License.

