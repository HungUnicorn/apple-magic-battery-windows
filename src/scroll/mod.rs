//! Scrolling engine and event emitters for Apple Magic Mouse touch surfaces.

pub mod emitter;
pub mod tracker;

#[cfg(windows)]
pub use emitter::Win32ScrollEmitter;
pub use emitter::{MockScrollEmitter, ScrollEmitter, WIN32_WHEEL_DELTA};
pub use tracker::{
    calculate_directional_scroll_delta, consume_accumulated_scroll_notches, ScrollConfiguration,
    ScrollTracker,
};

