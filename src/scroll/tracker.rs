//! Touch tracking state machine and scroll delta calculation.

use crate::parser::{TouchPhase, TouchPoint};
use crate::scroll::emitter::{ScrollEmitter, WIN32_WHEEL_DELTA};

pub const MAX_TOUCH_SLOTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollConfiguration {
    pub natural_scrolling: bool,
    pub sensitivity: f64,
    pub step_threshold: f64,
}

impl Default for ScrollConfiguration {
    fn default() -> Self {
        Self {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        }
    }
}

pub fn calculate_directional_scroll_delta(
    raw_delta: f64,
    invert_direction: bool,
    sensitivity: f64,
) -> f64 {
    let directed_delta = if invert_direction {
        -raw_delta
    } else {
        raw_delta
    };
    directed_delta * sensitivity
}

pub fn consume_accumulated_scroll_notches(
    accumulator: &mut f64,
    threshold: f64,
) -> i32 {
    if threshold <= 0.0 {
        return 0;
    }
    let notch_count = (*accumulator / threshold).trunc() as i32;
    *accumulator -= (notch_count as f64) * threshold;
    notch_count * WIN32_WHEEL_DELTA
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchSlotState {
    pub previous_x: i32,
    pub previous_y: i32,
    pub accumulated_vertical_delta: f64,
    pub accumulated_horizontal_delta: f64,
}

impl TouchSlotState {
    pub fn new(anchor_x: i32, anchor_y: i32) -> Self {
        Self {
            previous_x: anchor_x,
            previous_y: anchor_y,
            accumulated_vertical_delta: 0.0,
            accumulated_horizontal_delta: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScrollTracker {
    config: ScrollConfiguration,
    touch_slots: [Option<TouchSlotState>; MAX_TOUCH_SLOTS],
}

impl ScrollTracker {
    pub fn new(config: ScrollConfiguration) -> Self {
        Self {
            config,
            touch_slots: [None; MAX_TOUCH_SLOTS],
        }
    }

    pub fn reset_tracking_state(&mut self) {
        self.touch_slots = [None; MAX_TOUCH_SLOTS];
    }

    fn process_single_touch_point(
        &mut self,
        touch: TouchPoint,
        emitter: &mut impl ScrollEmitter,
    ) {
        let slot_index = (touch.id as usize) & (MAX_TOUCH_SLOTS - 1);

        match touch.phase {
            TouchPhase::Start => {
                self.touch_slots[slot_index] = Some(TouchSlotState::new(touch.x, touch.y));
            }
            TouchPhase::Drag => {
                if let Some(slot) = &mut self.touch_slots[slot_index] {
                    let raw_delta_x = (touch.x - slot.previous_x) as f64;
                    let raw_delta_y = (touch.y - slot.previous_y) as f64;
                    slot.previous_x = touch.x;
                    slot.previous_y = touch.y;

                    let adjusted_vertical = calculate_directional_scroll_delta(
                        raw_delta_y,
                        self.config.natural_scrolling,
                        self.config.sensitivity,
                    );
                    let adjusted_horizontal = calculate_directional_scroll_delta(
                        raw_delta_x,
                        self.config.natural_scrolling,
                        self.config.sensitivity,
                    );

                    slot.accumulated_vertical_delta += adjusted_vertical;
                    slot.accumulated_horizontal_delta += adjusted_horizontal;

                    let vertical_wheel_delta = consume_accumulated_scroll_notches(
                        &mut slot.accumulated_vertical_delta,
                        self.config.step_threshold,
                    );
                    if vertical_wheel_delta != 0 {
                        emitter.emit_vertical_scroll(vertical_wheel_delta);
                    }

                    let horizontal_wheel_delta = consume_accumulated_scroll_notches(
                        &mut slot.accumulated_horizontal_delta,
                        self.config.step_threshold,
                    );
                    if horizontal_wheel_delta != 0 {
                        emitter.emit_horizontal_scroll(horizontal_wheel_delta);
                    }
                } else {
                    self.touch_slots[slot_index] = Some(TouchSlotState::new(touch.x, touch.y));
                }
            }
            TouchPhase::None | TouchPhase::Release => {
                self.touch_slots[slot_index] = None;
            }
        }
    }

    pub fn process_touch_frame(
        &mut self,
        touches: &[TouchPoint],
        emitter: &mut impl ScrollEmitter,
    ) {
        if touches.is_empty() {
            self.reset_tracking_state();
            return;
        }

        let mut present_mask = [false; MAX_TOUCH_SLOTS];
        for &touch in touches {
            let slot_index = (touch.id as usize) & (MAX_TOUCH_SLOTS - 1);
            present_mask[slot_index] = touch.is_active();
            self.process_single_touch_point(touch, emitter);
        }

        for (slot_index, is_present) in present_mask.iter().copied().enumerate() {
            if !is_present {
                self.touch_slots[slot_index] = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scroll::emitter::MockScrollEmitter;

    #[test]
    fn test_initial_start_touch_produces_no_scroll() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration::default());
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![]);
        assert_eq!(emitter.horizontal_events, vec![]);
    }

    #[test]
    fn test_single_notch_vertical_upward_scroll() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 215, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![120]);
        assert_eq!(emitter.horizontal_events, vec![]);
    }

    #[test]
    fn test_single_notch_vertical_downward_scroll() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 185, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![-120]);
        assert_eq!(emitter.horizontal_events, vec![]);
    }

    #[test]
    fn test_natural_scrolling_inverts_direction() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: true,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 215, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![-120]);
    }

    #[test]
    fn test_horizontal_scrolling() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 125, 200, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.horizontal_events, vec![240]);
        assert_eq!(emitter.vertical_events, vec![]);
    }

    #[test]
    fn test_sensitivity_scaling() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 2.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 205, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![120]);
    }

    #[test]
    fn test_release_phase_does_not_emit_jump_scroll() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 212, TouchPhase::Drag)],
            &mut emitter,
        );
        assert_eq!(emitter.vertical_events, vec![120]);

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 450, TouchPhase::Release)],
            &mut emitter,
        );
        assert_eq!(emitter.vertical_events, vec![120]);

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 500, 800, TouchPhase::Drag)],
            &mut emitter,
        );
        assert_eq!(emitter.vertical_events, vec![120]);
    }

    #[test]
    fn test_second_finger_scrolls_while_first_finger_rests() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[
                TouchPoint::new(1, 50, 100, TouchPhase::Start),
                TouchPoint::new(2, 150, 200, TouchPhase::Start),
            ],
            &mut emitter,
        );

        tracker.process_touch_frame(
            &[
                TouchPoint::new(1, 50, 100, TouchPhase::Drag),
                TouchPoint::new(2, 150, 225, TouchPhase::Drag),
            ],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![240]);
    }

    #[test]
    fn test_finger_lift_off_prevents_jump_on_re_touch() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 212, TouchPhase::Drag)],
            &mut emitter,
        );
        assert_eq!(emitter.vertical_events, vec![120]);

        tracker.process_touch_frame(&[], &mut emitter);

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 500, 800, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![120]);
    }

    #[test]
    fn test_switching_finger_id_prevents_jump() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration {
            natural_scrolling: false,
            sensitivity: 1.0,
            step_threshold: 10.0,
        });
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::Start)],
            &mut emitter,
        );
        tracker.process_touch_frame(
            &[TouchPoint::new(2, 500, 900, TouchPhase::Drag)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![]);
    }

    #[test]
    fn test_inactive_touch_is_ignored() {
        let mut tracker = ScrollTracker::new(ScrollConfiguration::default());
        let mut emitter = MockScrollEmitter::new();

        tracker.process_touch_frame(
            &[TouchPoint::new(1, 100, 200, TouchPhase::None)],
            &mut emitter,
        );

        assert_eq!(emitter.vertical_events, vec![]);
        assert_eq!(emitter.horizontal_events, vec![]);
    }
}
