# Apple Magic Battery Monitor for Windows (`apple-magic-battery-windows`)

When your Magic Mouse or Keyboard stops working, you might not know whether it's broken or out of battery. `apple-magic-battery-windows` is a lightweight, standalone CLI utility written in Rust that checks the battery percentage of Apple Magic Keyboards and Apple Magic Mice connected to Windows 10/11 over Bluetooth.

---

## Motivation

When using an Apple Magic Mouse 2 or Magic Keyboard on Windows over Bluetooth, you run into a trade-off:
- **Apple's official Boot Camp driver** enables smooth touch scrolling for the Magic Mouse 2, but hides its battery percentage from Windows.
- **Windows' built-in Bluetooth driver** shows the battery percentage, but does not support touch scrolling on the Magic Mouse 2.
- **Third-party paid utilities** require an annual subscription just to get both scrolling and battery display.

**`apple-magic-battery-windows` gives you both for free:**
Keep Apple's official Boot Camp driver installed so native touch scrolling works continuously, and run `apple-magic-battery-windows.exe` whenever you want to check your Magic Mouse 2 and Magic Keyboard battery percentages.

> [!NOTE]
> When checking the Magic Mouse 2 battery with Apple's driver installed, run the tool as **Administrator**. The mouse cursor will briefly pause for ~2 seconds while the battery level is read, and then scrolling and movement resume automatically.

### Why Not the Microsoft Store?
Distributing this tool through the Microsoft Store is not possible because Microsoft Store apps run inside a restricted sandbox:
- Store apps cannot request **Administrator** privileges or modify Windows device driver filters (`AppleWirelessMouse64.sys`) at runtime.
- Store certification policies prohibit utilities that alter system-level PnP device or driver configurations.

Because reading the Magic Mouse 2 battery alongside Apple's scrolling driver requires temporarily toggling that driver filter, the app must be distributed as a standalone `.exe`.

---

## Features

- **Portable Single-File `.exe`:** No installation or runtime dependencies required.
- **Works Alongside Apple's Boot Camp Driver:** Reads the Magic Mouse 2 battery percentage and automatically restores Apple's scrolling driver right after.
- **Instant Keyboard Battery Read:** Reads Magic Keyboard battery percentage immediately with zero interruption.
- **Multiple Output Formats:** Standard human-readable text or `--json` for scripts and widgets.
- **Multi-Device Support:** Automatically numbers multiple paired devices of the same model (e.g., `Magic Mouse 2 #1`, `Magic Mouse 2 #2`).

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

---

## Download & Verify

Download `apple-magic-battery-windows.exe` and `apple-magic-battery-windows.exe.sha256` from the [GitHub Releases](https://github.com/HungUnicorn/apple-magic-battery-windows/releases) page. Every release is built from this public repository by [GitHub Actions](.github/workflows/build.yml), not on a developer machine.

Verify the checksum in PowerShell:
```powershell
(Get-FileHash .\apple-magic-battery-windows.exe -Algorithm SHA256).Hash
Get-Content .\apple-magic-battery-windows.exe.sha256
```
Both values must match (case-insensitive).

Verify that the binary was built by this repository's workflow (requires the [GitHub CLI](https://cli.github.com/)):
```powershell
gh attestation verify .\apple-magic-battery-windows.exe --repo HungUnicorn/apple-magic-battery-windows
```

> [!NOTE]
> The `.exe` is not code-signed yet, so Windows SmartScreen may show **"Windows protected your PC"**. Click **More info → Run anyway**, or right-click the file → **Properties** → check **Unblock** → **OK**. The program requests Administrator rights (UAC prompt) because reading the Magic Mouse 2 battery changes a driver setting.

---

## Usage

Open **Command Prompt** or **PowerShell** as **Administrator** and run:

### 1. Standard Output
```cmd
apple-magic-battery-windows.exe
```
Output:
```text
Magic Mouse 2: 68%
Magic Keyboard with Numeric Keypad (2015): 100%
```

### 2. JSON Output (`--json` / `-j`)
```cmd
apple-magic-battery-windows.exe --json
```
Output:
```json
[
  {"name":"Magic Mouse 2","vendor_id":"0x004c","product_id":"0x0269","battery":68},
  {"name":"Magic Keyboard with Numeric Keypad (2015)","vendor_id":"0x004c","product_id":"0x026c","battery":100}
]
```

### 3. Diagnostic Dump (`--dump` / `-d`)
```cmd
apple-magic-battery-windows.exe --dump
```
Prints device connection details and driver diagnostics for troubleshooting.

### 4. Help (`--help` / `-h`)
```cmd
apple-magic-battery-windows.exe --help
```

---

## Building from Source

### On Windows (MSVC)
Requires [Rust](https://rustup.rs/) and **Visual Studio C++ Build Tools**:
```cmd
cargo build --release
```
Output binary: `target\release\apple-magic-battery-windows.exe`

### Cross-Compiling on macOS
```bash
rustup target add x86_64-pc-windows-msvc
brew install llvm lld
cargo install cargo-xwin

export PATH="/opt/homebrew/opt/llvm/bin:$PATH"
cargo xwin build --release --target x86_64-pc-windows-msvc
```
Output binary: `target/x86_64-pc-windows-msvc/release/apple-magic-battery-windows.exe`

---

## Running Tests

```bash
cargo test
cargo clippy --tests -- -D warnings
```

---

## License

MIT License.
