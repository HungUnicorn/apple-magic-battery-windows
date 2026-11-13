//! Multi-touch packet decoder for Apple Magic Mouse 2 (`0x12` input reports).

pub const MAGIC_MOUSE_2_MULTITOUCH_HANDSHAKE: [u8; 3] = [0xF1, 0x02, 0x01];

pub const REPORT_ID_MOUSE2_TOUCH: u8 = 0x12;

pub const TOUCH_STATE_MASK: u8 = 0xF0;
pub const TOUCH_STATE_NONE: u8 = 0x00;
pub const TOUCH_STATE_START: u8 = 0x30;
pub const TOUCH_STATE_DRAG: u8 = 0x40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    None,
    Start,
    Drag,
    Release,
}

impl TouchPhase {
    pub fn from_status_byte(status_byte: u8) -> Self {
        match status_byte & TOUCH_STATE_MASK {
            TOUCH_STATE_NONE => Self::None,
            TOUCH_STATE_START => Self::Start,
            TOUCH_STATE_DRAG => Self::Drag,
            _ => Self::Release,
        }
    }

    pub fn is_touching(self) -> bool {
        matches!(self, Self::Start | Self::Drag)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPoint {
    pub id: u8,
    pub x: i32,
    pub y: i32,
    pub phase: TouchPhase,
}

impl TouchPoint {
    pub fn new(id: u8, x: i32, y: i32, phase: TouchPhase) -> Self {
        Self { id, x, y, phase }
    }

    pub fn from_raw_slice(tdata: &[u8]) -> Self {
        Self {
            id: Self::decode_identifier(tdata),
            x: Self::decode_coordinate_x(tdata),
            y: Self::decode_coordinate_y(tdata),
            phase: TouchPhase::from_status_byte(tdata[7]),
        }
    }

    pub fn decode_coordinate_x(tdata: &[u8]) -> i32 {
        let lower_bits = (tdata[0] as i32) << 20;
        let upper_bits = (tdata[1] as i32) << 28;
        (upper_bits | lower_bits) >> 20
    }

    pub fn decode_coordinate_y(tdata: &[u8]) -> i32 {
        let lower_bits = (tdata[1] as i32) << 16;
        let upper_bits = (tdata[2] as i32) << 24;
        -((upper_bits | lower_bits) >> 20)
    }

    pub fn decode_identifier(tdata: &[u8]) -> u8 {
        let lower_bits = tdata[5] >> 6;
        let upper_bits = tdata[6] << 2;
        (upper_bits | lower_bits) & 0x0F
    }

    pub fn is_starting(&self) -> bool {
        self.phase == TouchPhase::Start
    }

    pub fn is_dragging(&self) -> bool {
        self.phase == TouchPhase::Drag
    }

    pub fn is_active(&self) -> bool {
        self.phase.is_touching()
    }
}

pub fn is_valid_mouse2_touch_report_header(data: &[u8]) -> bool {
    if data.len() < 14 {
        return false;
    }
    if data[0] != REPORT_ID_MOUSE2_TOUCH {
        return false;
    }
    let touch_payload_length = data.len() - 14;
    if !touch_payload_length.is_multiple_of(8) {
        return false;
    }
    let touch_point_count = touch_payload_length / 8;
    touch_point_count <= 15
}

pub fn parse_magic_mouse_touch_points(data: &[u8]) -> Vec<TouchPoint> {
    if !is_valid_mouse2_touch_report_header(data) {
        return Vec::new();
    }
    let touch_payload_length = data.len() - 14;
    let touch_point_count = touch_payload_length / 8;
    let mut touch_points = Vec::with_capacity(touch_point_count);
    for index in 0..touch_point_count {
        let offset = 14 + index * 8;
        let tdata = &data[offset..offset + 8];
        touch_points.push(TouchPoint::from_raw_slice(tdata));
    }
    touch_points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_synthetic_touch_point_payload_with_state(
        id: u8,
        x: i32,
        y: i32,
        state_bits: u8,
    ) -> [u8; 8] {
        let mut tdata = [0u8; 8];
        let x_bits = (x as u32) & 0x0FFF;
        tdata[0] = (x_bits & 0xFF) as u8;
        let x_upper_nibble = ((x_bits >> 8) & 0x0F) as u8;

        let inverted_y = (-y) as u32;
        let y_bits = inverted_y & 0x0FFF;
        let y_lower_nibble = ((y_bits & 0x0F) as u8) << 4;
        let y_upper_byte = ((y_bits >> 4) & 0xFF) as u8;

        tdata[1] = x_upper_nibble | y_lower_nibble;
        tdata[2] = y_upper_byte;

        tdata[5] = (id & 0x03) << 6;
        tdata[6] = (id >> 2) & 0x03;

        tdata[7] = state_bits;
        tdata
    }

    #[test]
    fn test_touch_point_coordinate_roundtrip() {
        let payload =
            create_synthetic_touch_point_payload_with_state(7, 350, -420, TOUCH_STATE_DRAG);
        let point = TouchPoint::from_raw_slice(&payload);
        assert_eq!(point.id, 7);
        assert_eq!(point.x, 350);
        assert_eq!(point.y, -420);
        assert_eq!(point.phase, TouchPhase::Drag);
        assert!(point.is_dragging());
        assert!(point.is_active());
    }

    #[test]
    fn test_touch_phase_variants_from_status_byte() {
        assert_eq!(TouchPhase::from_status_byte(0x00), TouchPhase::None);
        assert_eq!(TouchPhase::from_status_byte(0x30), TouchPhase::Start);
        assert_eq!(TouchPhase::from_status_byte(0x35), TouchPhase::Start);
        assert_eq!(TouchPhase::from_status_byte(0x40), TouchPhase::Drag);
        assert_eq!(TouchPhase::from_status_byte(0x42), TouchPhase::Drag);
        assert_eq!(TouchPhase::from_status_byte(0x70), TouchPhase::Release);
    }

    #[test]
    fn test_touch_point_release_phase_is_not_active() {
        let payload = create_synthetic_touch_point_payload_with_state(3, 100, 200, 0x70);
        let point = TouchPoint::from_raw_slice(&payload);
        assert_eq!(point.id, 3);
        assert_eq!(point.phase, TouchPhase::Release);
        assert!(!point.is_active());
        assert!(!point.is_dragging());
    }

    #[test]
    fn test_parse_single_touch_packet() {
        let mut packet = vec![0u8; 14];
        packet[0] = REPORT_ID_MOUSE2_TOUCH;
        let point_data =
            create_synthetic_touch_point_payload_with_state(5, 120, 240, TOUCH_STATE_START);
        packet.extend_from_slice(&point_data);

        let parsed_points = parse_magic_mouse_touch_points(&packet);
        assert_eq!(parsed_points.len(), 1);
        assert_eq!(
            parsed_points[0],
            TouchPoint::new(5, 120, 240, TouchPhase::Start)
        );
        assert!(parsed_points[0].is_starting());
    }

    #[test]
    fn test_parse_multi_touch_packet() {
        let mut packet = vec![0u8; 14];
        packet[0] = REPORT_ID_MOUSE2_TOUCH;
        packet.extend_from_slice(&create_synthetic_touch_point_payload_with_state(
            1,
            100,
            150,
            TOUCH_STATE_START,
        ));
        packet.extend_from_slice(&create_synthetic_touch_point_payload_with_state(
            2,
            -200,
            -250,
            TOUCH_STATE_DRAG,
        ));

        let parsed_points = parse_magic_mouse_touch_points(&packet);
        assert_eq!(parsed_points.len(), 2);
        assert_eq!(parsed_points[0].id, 1);
        assert_eq!(parsed_points[0].x, 100);
        assert_eq!(parsed_points[0].y, 150);
        assert_eq!(parsed_points[0].phase, TouchPhase::Start);
        assert_eq!(parsed_points[1].id, 2);
        assert_eq!(parsed_points[1].x, -200);
        assert_eq!(parsed_points[1].y, -250);
        assert_eq!(parsed_points[1].phase, TouchPhase::Drag);
    }

    #[test]
    fn test_reject_short_touch_report_header() {
        let short_packet = [REPORT_ID_MOUSE2_TOUCH, 0x00, 0x00];
        assert_eq!(parse_magic_mouse_touch_points(&short_packet), vec![]);
    }

    #[test]
    fn test_reject_mismatched_touch_report_id() {
        let mut packet = vec![0u8; 14 + 8];
        packet[0] = 0x90;
        assert_eq!(parse_magic_mouse_touch_points(&packet), vec![]);
    }

    #[test]
    fn test_reject_unaligned_touch_payload_length() {
        let mut packet = vec![0u8; 14 + 7];
        packet[0] = REPORT_ID_MOUSE2_TOUCH;
        assert_eq!(parse_magic_mouse_touch_points(&packet), vec![]);
    }

    #[test]
    fn test_reject_excessive_touch_point_count() {
        let mut packet = vec![0u8; 14 + 16 * 8];
        packet[0] = REPORT_ID_MOUSE2_TOUCH;
        assert_eq!(parse_magic_mouse_touch_points(&packet), vec![]);
    }
}
