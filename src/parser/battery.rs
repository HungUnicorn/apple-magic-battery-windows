//! Battery report decoders for Apple vendor report `0x90` and HID standard report `0x47`.

pub fn is_valid_battery_percentage(pct: u8) -> bool {
    (1..=100).contains(&pct)
}

fn has_valid_battery_input_header(buf: &[u8]) -> bool {
    buf.len() >= 3 && buf[0] == 0x90
}

fn has_valid_battery_feature_header(buf: &[u8]) -> bool {
    buf.len() >= 2 && buf[0] == 0x47
}

pub fn parse_battery_level(buf: &[u8]) -> Option<u8> {
    if !has_valid_battery_input_header(buf) {
        return None;
    }
    let percentage = buf[2];
    is_valid_battery_percentage(percentage).then_some(percentage)
}

pub fn parse_battery_strength(buf: &[u8]) -> Option<u8> {
    if !has_valid_battery_feature_header(buf) {
        return None;
    }
    let percentage = buf[1];
    is_valid_battery_percentage(percentage).then_some(percentage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_valid_report() {
        let report = [0x90, 0x00, 85];
        assert_eq!(parse_battery_level(&report), Some(85));
    }

    #[test]
    fn test_parse_valid_report_with_trailing_bytes() {
        let mut report = [0u8; 64];
        report[0] = 0x90;
        report[2] = 42;
        assert_eq!(parse_battery_level(&report), Some(42));
    }

    #[test]
    fn test_parse_ignores_status_flags() {
        let report = [0x90, 0xFF, 99];
        assert_eq!(parse_battery_level(&report), Some(99));
    }

    #[test]
    fn test_parse_boundaries() {
        assert_eq!(parse_battery_level(&[0x90, 0x00, 1]), Some(1));
        assert_eq!(parse_battery_level(&[0x90, 0x00, 100]), Some(100));
    }

    #[test]
    fn test_reject_zero_placeholder() {
        assert_eq!(parse_battery_level(&[0x90, 0x00, 0x00]), None);
    }

    #[test]
    fn test_parse_valid_strength_report() {
        assert_eq!(parse_battery_strength(&[0x47, 97]), Some(97));
        assert_eq!(parse_battery_strength(&[0x47, 1]), Some(1));
        assert_eq!(parse_battery_strength(&[0x47, 100]), Some(100));
    }

    #[test]
    fn test_parse_strength_with_trailing_bytes() {
        let mut report = [0u8; 64];
        report[0] = 0x47;
        report[1] = 55;
        assert_eq!(parse_battery_strength(&report), Some(55));
    }

    #[test]
    fn test_reject_invalid_strength_report() {
        assert_eq!(parse_battery_strength(&[]), None);
        assert_eq!(parse_battery_strength(&[0x47]), None);
        assert_eq!(parse_battery_strength(&[0x90, 50]), None);
        assert_eq!(parse_battery_strength(&[0x47, 0]), None);
        assert_eq!(parse_battery_strength(&[0x47, 101]), None);
    }

    #[test]
    fn test_reject_short_buffer() {
        assert_eq!(parse_battery_level(&[]), None);
        assert_eq!(parse_battery_level(&[0x90]), None);
        assert_eq!(parse_battery_level(&[0x90, 0x00]), None);
    }

    #[test]
    fn test_reject_mismatched_report_id() {
        let report = [0xD0, 0x00, 50];
        assert_eq!(parse_battery_level(&report), None);
    }

    #[test]
    fn test_reject_out_of_bounds_percentage() {
        let report = [0x90, 0x00, 101];
        assert_eq!(parse_battery_level(&report), None);
    }
}

