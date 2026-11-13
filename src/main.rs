#[cfg(windows)]
fn run_windows_cli() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let backend = match apple_magic_battery_windows::hardware::windows::WindowsHidBackend::new() {
        Ok(backend) => backend,
        Err(e) => {
            eprintln!("Initialization error: {e}");
            std::process::exit(1);
        }
    };

    let emitter = apple_magic_battery_windows::scroll::Win32ScrollEmitter::new();
    let cancellation_token = std::sync::atomic::AtomicBool::new(false);

    match apple_magic_battery_windows::run_app_with_emitter(
        backend,
        emitter,
        &args,
        &cancellation_token,
    ) {
        Ok((output, exit_code)) => {
            print!("{output}");
            std::process::exit(exit_code);
        }
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn is_help_flag(arg: &str) -> bool {
    arg == "--help" || arg == "-h"
}

#[cfg(not(windows))]
fn print_non_windows_notice() {
    eprintln!("apple-magic-battery-windows: Native HID communication requires Windows 10.");
    eprintln!("On macOS/Linux, run integration tests via: cargo test");
}

#[cfg(windows)]
fn main() {
    run_windows_cli();
}

#[cfg(not(windows))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| is_help_flag(a)) {
        let mock_backend = apple_magic_battery_windows::hardware::mock::MockBackend::new();
        let (output, code) = apple_magic_battery_windows::run_app(mock_backend, &args).unwrap();
        print!("{output}");
        std::process::exit(code);
    }
    print_non_windows_notice();
    std::process::exit(1);
}
