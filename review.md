# Review of `agent.md`

Original review: 2026-11-11. Status last updated: 2026-11-12.

This file lists the problems found in [agent.md](agent.md) and how each one was resolved. The original finding is kept for every item; where the original suggested fix was replaced by a better one, the **Resolution** says so.

## Status summary

| # | Issue | Status |
|---|---|---|
| 1 | Bluetooth devices would never be found | ✅ Fixed |
| 2 | Battery report IDs look wrong | ✅ Fixed (one hardware check pending) |
| 3 | Product ID list | ✅ Fixed |
| 4 | "Rather than … Bluetooth GATT" | ✅ Fixed |
| 5 | Driver claim (`hidbth.sys` vs `hidusb.sys`) | ✅ Fixed (USB out of scope) |
| 6 | Each device shows up as several HID interfaces | ✅ Fixed |
| 7 | Fixed "minimum 8 bytes" buffer | ✅ Fixed |
| 8 | Rust edition mismatch | ✅ Fixed |
| 9 | Three different names | ✅ Fixed |
| 10 | "Zero-dependency" vs. the hidapi dependency | ✅ Fixed |
| 11 | `cargo test` on Linux CI | ✅ Fixed |
| 12 | Two tests pass for the wrong reason | ✅ Fixed |
| 13 | Duplicate "fallback" test | ✅ Fixed |
| 14 | Parser interface not defined | ✅ Fixed |
| 15 | Exit codes | ❌ Open |
| 16 | Output format | ❌ Open |
| 17 | Charging status | ➖ Closed by decision |
| 18 | Access permissions | ✅ Fixed |

**Totals:** 15 fixed, 1 closed by decision, 2 open.

---

## Problems that break the tool

### 1. Bluetooth devices would never be found (§3, §4.2) — ✅ Fixed
**Finding:** The spec only looked for Apple's USB vendor ID `0x05AC`. Over Bluetooth, Apple devices can identify themselves with Apple's Bluetooth ID `0x004C` instead.

**Resolution:**
- Both vendor IDs are matched by `is_supported_device(vendor_id, product_id)`. Over Bluetooth, Windows may show the same device under either ID (device path `VID&0001004C` or `VID&000205AC`; the Magic Mouse 2 has been seen under both).
- The vendor ID is no longer used to decide the transport. Bluetooth is detected from `DeviceInfo::bus_type()`, or from the Bluetooth HID service UUID in the device path when the bus type is `Unknown` (`is_bluetooth_hid_path`).
- Tests added for both vendor IDs, unknown vendor/product IDs, and Bluetooth vs. non-Bluetooth paths.

### 2. The battery report IDs look wrong (§3) — ✅ Fixed (one hardware check pending)
**Finding:** No source could be found for `0xD0` / `0xD7`. Linux and community tools use report `0x90`, read as an input report, with the percent in `buf[2]`.

**Resolution:**
- Primary: **Input report `0x90`**, percent in `buf[2]`. First asked for directly (`get_input_report`), then by waiting up to 2000 ms for a report the device sends by itself (`read_timeout`).
- Fallback: **Feature report `0x47`**, percent in `buf[1]` (the standard HID Battery Strength field, measured on the Magic Mouse v1).
- A percent of `0` is treated as "no data": the Magic Mouse 2024 returns `[0x90, 0x00, 0x00]` when asked directly.
- Evidence was found in three open-source Windows projects (measured on real hardware) and the Linux drivers; it is recorded in the spec's Evidence table.
- **Pending:** the Magic Mouse 2 (`0x0269`) has never been measured by anyone. One `--dump` run on Windows, with and without Apple's mouse driver, would confirm it.

---

## Inaccurate or incomplete device details

### 3. Product ID list (§3) — ✅ Fixed
**Finding:**
- `0x029C` is the 2021 Magic Keyboard **without** Touch ID. The Touch ID model is `0x029A`.
- Missing: `0x026C` (2015 keyboard with numeric keypad; since confirmed working on Windows by `fixtan/MagicKeyBattery`) and the 2024 USB-C models (`0x0320`–`0x0322` keyboards, `0x0323` Magic Mouse).
- Magic Trackpad 2 (`0x0265` / `0x0324`) is left out even though it's the same product family.

**Resolution:**
- Decision: target only the Lightning-era Magic Keyboards and the Magic Mouse 2. The 2024 USB-C models and all Magic Trackpads are explicitly out of scope.
- The list now has 6 PIDs, each checked against the Linux kernel's `drivers/hid/hid-ids.h`: `0x0267` Magic Keyboard (2015), `0x026C` Magic Keyboard with Numeric Keypad (2015), `0x029C` Magic Keyboard (2021), `0x029A` Magic Keyboard with Touch ID (2021), `0x029F` Magic Keyboard with Touch ID and Numeric Keypad (2021), `0x0269` Magic Mouse 2.
- `0x029C` is relabelled correctly, and `0x026C` and `0x029A` are added.
- The Magic Mouse 2024 (`0x0323`) rows stay in the Evidence table, marked "not a target", because they share the battery protocol.
- Tests added: all 6 target PIDs are accepted under both vendor IDs, and the out-of-scope PIDs are rejected.

### 4. "Rather than … Bluetooth GATT" (§3) — ✅ Fixed
**Finding:** These devices use classic Bluetooth, so GATT was never an option.

**Resolution:** Sentence removed when §3 was rewritten.

### 5. Driver claim (§1) — ✅ Fixed
**Finding:** `hidbth.sys` handles Bluetooth only; USB goes through `hidusb.sys`.

**Resolution:** USB is now explicitly out of scope (§1), so `hidbth.sys` is correct. §1 also now says `HidD_GetInputReport` instead of `HidD_GetFeature`.

### 6. Windows splits each device into several HID interfaces — ✅ Fixed
**Finding:** hidapi lists each device several times, one per function. The spec didn't say which to open or how to group them.

**Resolution:** Interfaces with usage page `0xFF00` (the vendor-defined battery collection, usually `&Col02`) are tried first, then all others. Interfaces are grouped into physical devices by VID, PID and serial number / Bluetooth address.

### 7. Fixed "minimum 8 bytes" buffer (§3) — ✅ Fixed
**Finding:** Windows rejects a buffer smaller than the report length the device declares.

**Resolution:** A 64-byte buffer is used, and the returned byte count gives the actual length. Confirmed in hidapi's Windows source: the buffer length is passed straight to Windows, which accepts a larger buffer.

---

## Inconsistencies with the project and within the spec

### 8. Rust edition — ✅ Fixed
**Finding:** The spec originally said 2021, but [Cargo.toml](Cargo.toml) has `edition = "2024"`.

**Resolution:** Updated `agent.md` §2 to Rust 2024 Edition to match `Cargo.toml`.

### 9. Three different names — ✅ Fixed
**Finding:** The title originally said `magic-battery-windows`, the crate was `apple-magic-battery-windows`, and the binary was `magic-battery.exe`.

**Resolution:** Standardized all occurrences across `agent.md` to `apple-magic-battery-windows` (crate name, title, and binary name `apple-magic-battery-windows.exe`), matching [Cargo.toml](Cargo.toml).

### 10. "Zero-dependency" vs. the hidapi dependency (§1 vs §2) — ✅ Fixed
**Finding:** `hidapi` is a Cargo dependency and compiles C code, so building needs a C toolchain.

**Resolution:**
- Clarified runtime vs. build-time dependencies in `agent.md` §1 and §2.
- The phrase "zero-dependency" was replaced with "standalone" to eliminate confusion: at runtime on Windows 10, the `.exe` requires no installers, drivers, or runtime packages.
- In §2, explicitly documented the build-time requirement: compiling `hidapi`'s C backend requires a C compiler (MSVC Build Tools for `msvc`, MinGW for `gnu`, or `cargo-xwin` when cross-compiling from macOS).

### 11. "`cargo test` on any host OS" won't hold on Linux CI (§4, §5) — ✅ Fixed
**Finding:** On Linux, hidapi's default features need `libudev`.

**Resolution:** `hidapi` is declared under `[target.'cfg(windows)'.dependencies]`, and `device.rs` is compiled only on Windows (`#[cfg(windows)]`). The parser and its tests don't use hidapi types.

---

## Weak tests (§5)

### 12. Two tests pass for the wrong reason — ✅ Fixed
**Finding:** The wrong-report-ID and out-of-range tests used buffers shorter than the required minimum, so they returned `None` because the buffer was too short.

**Resolution:** The original suggestion (use 8-byte buffers) no longer applies, since the minimum is now 3 bytes for `0x90` and 2 bytes for `0x47`. Each rejection test now has a valid length and exactly one wrong field.

### 13. The "fallback" test is a copy of the keyboard test — ✅ Fixed
**Finding:** `test_parse_valid_mouse_report_fallback_d0` checked exactly what the keyboard test checked.

**Resolution:** The `0xD0`/`0xD7` tests were removed. The test suite now has 19 tests covering: valid reports, extra trailing bytes, the status-flag byte being ignored, boundary values 1 and 100, the `[0x90, 0x00, 0x00]` placeholder, short buffers, wrong report ID, out-of-range percent, the `0x47` fallback, vendor/product ID matching (including all target and out-of-scope PIDs), and Bluetooth path detection. All pass against a reference implementation of the spec.

### 14. The parser's interface isn't defined — ✅ Fixed
**Finding:** `parse_battery_level`'s signature wasn't given, and "`parser.rs` **or** `lib.rs`" left unclear where `use super::*` points.

**Resolution:**
- Adopted the dual library/binary layout (Option A):
  - Pure parser functions and their unit tests reside in `src/parser.rs`.
  - `src/lib.rs` serves as the crate root, exposing `parser`, `backend`, `device`, and `run_app`.
  - `src/main.rs` is a thin CLI binary calling `run_app`.
- All parser functions have explicit signatures and rules (`parse_battery_level`, `parse_battery_strength`, `is_supported_device`, `is_bluetooth_hid_path`).
- Enables external integration tests (`tests/e2e.rs`) to cleanly import and verify the application logic.

---

## Unspecified behaviour

### 15. Exit codes — ❌ Open
**Finding:** No exit code is defined for "no devices found" or for a device whose battery can't be read. "Clean run" doesn't cover these. (Note: the spec now defines "battery unavailable" as a normal outcome, not an error.)

### 16. Output format — ❌ Open
**Finding:** The output format isn't specified at all: plain text, JSON, one line per device?

### 17. Charging status — ➖ Closed by decision
**Finding:** The report's status byte `buf[1]` may contain a charging flag, but the spec didn't use it.

**Resolution:** Deliberately not shown for now, because no source confirms which bit means "charging" (one unreliable source says `0x02`; the only measurement shows `0x04`). The spec says `buf[1]` is "not interpreted", and `--dump` prints it in hex and binary so a Windows test run can identify the bit later.

### 18. Access permissions — ✅ Fixed
**Finding:** Windows may refuse to open a keyboard or mouse for read/write while the system uses it.

**Resolution:** No extra code is needed: if read/write access is refused, `hidapi` automatically retries with no access rights requested (confirmed in hidapi's Windows source), which is enough for `get_input_report()` and `get_feature_report()`. Only the push read needs read access, and the spec says to skip it when the handle has none.

---

## Added during the fix (not in the original review)
- **USB out of scope:** the requirement was narrowed to Bluetooth only.
- **Apple drivers:** the tool must not require Apple's drivers, but must also work when Apple's `applewirelessmouse` driver is installed (many Magic Mouse 2 owners use it for scrolling). On the Magic Mouse 2024 it hides the battery interface; the `0x47` fallback and "battery unavailable" handle that case.
- **Diagnostic mode `--dump`:** prints every matched interface and the raw bytes from all read methods, so the spec can be confirmed or corrected on real hardware.
- **Unclosed code fence:** the Rust test block at the end of `agent.md` was missing its closing ```, which broke Markdown rendering. Fixed.
