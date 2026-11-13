//! Platform and mock scroll event emitters.

pub const WIN32_WHEEL_DELTA: i32 = 120;

pub trait ScrollEmitter: Send {
    fn emit_vertical_scroll(&mut self, wheel_delta: i32);
    fn emit_horizontal_scroll(&mut self, wheel_delta: i32);
}

impl<T: ScrollEmitter + ?Sized> ScrollEmitter for &mut T {
    fn emit_vertical_scroll(&mut self, wheel_delta: i32) {
        (**self).emit_vertical_scroll(wheel_delta);
    }

    fn emit_horizontal_scroll(&mut self, wheel_delta: i32) {
        (**self).emit_horizontal_scroll(wheel_delta);
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MockScrollEmitter {
    pub vertical_events: Vec<i32>,
    pub horizontal_events: Vec<i32>,
}

impl MockScrollEmitter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn total_vertical_delta(&self) -> i32 {
        self.vertical_events.iter().sum()
    }

    pub fn total_horizontal_delta(&self) -> i32 {
        self.horizontal_events.iter().sum()
    }
}

impl ScrollEmitter for MockScrollEmitter {
    fn emit_vertical_scroll(&mut self, wheel_delta: i32) {
        self.vertical_events.push(wheel_delta);
    }

    fn emit_horizontal_scroll(&mut self, wheel_delta: i32) {
        self.horizontal_events.push(wheel_delta);
    }
}

#[cfg(windows)]
pub struct Win32ScrollEmitter;

#[cfg(windows)]
impl Win32ScrollEmitter {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
impl Default for Win32ScrollEmitter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
fn dispatch_win32_mouse_wheel_event(wheel_delta: i32, wheel_flag: u32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_MOUSE, MOUSEINPUT,
    };

    let mouse_input = MOUSEINPUT {
        dx: 0,
        dy: 0,
        mouseData: wheel_delta as u32,
        dwFlags: wheel_flag,
        time: 0,
        dwExtraInfo: 0,
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0 { mi: mouse_input },
    };
    let inserted = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if inserted == 0 {
        eprintln!("Warning: Win32 SendInput failed to inject scroll event (delta={wheel_delta}).");
    }
}

#[cfg(windows)]
impl ScrollEmitter for Win32ScrollEmitter {
    fn emit_vertical_scroll(&mut self, wheel_delta: i32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_WHEEL;
        dispatch_win32_mouse_wheel_event(wheel_delta, MOUSEEVENTF_WHEEL);
    }

    fn emit_horizontal_scroll(&mut self, wheel_delta: i32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_HWHEEL;
        dispatch_win32_mouse_wheel_event(wheel_delta, MOUSEEVENTF_HWHEEL);
    }
}

