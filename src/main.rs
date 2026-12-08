#[cfg(windows)]
fn run_windows_cli() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let backend = match apple_magic_battery_windows::hardware::windows::WindowsHidBackend::new() {
        Ok(backend) => backend,
        Err(e) => {
            eprintln!("Initialization error: {e}");
            exit_after_pause_if_console_closes_on_exit(1);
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
            exit_after_pause_if_console_closes_on_exit(exit_code);
        }
        Err(e) => {
            eprintln!("Error: {e}");
            exit_after_pause_if_console_closes_on_exit(1);
        }
    }
}

#[cfg(windows)]
fn is_only_process_attached_to_console() -> bool {
    let mut attached_process_ids = [0u32; 2];
    let attached_process_count = unsafe {
        windows_sys::Win32::System::Console::GetConsoleProcessList(
            attached_process_ids.as_mut_ptr(),
            attached_process_ids.len() as u32,
        )
    };
    attached_process_count == 1
}

#[cfg(windows)]
fn exit_after_pause_if_console_closes_on_exit(exit_code: i32) -> ! {
    use std::io::Write;
    if is_only_process_attached_to_console() {
        print!("\nPress Enter to close this window...");
        let _ = std::io::stdout().flush();
        let mut ignored_line = String::new();
        let _ = std::io::stdin().read_line(&mut ignored_line);
    }
    std::process::exit(exit_code);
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
