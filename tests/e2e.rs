#[cfg(test)]
mod e2e_tests {
    use apple_magic_battery_windows::hardware::mock::{MockBackend, MockDeviceConfig};
    use apple_magic_battery_windows::run_app;

    #[test]
    fn test_e2e_magic_keyboard_pull_success() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard (2021)",
            vendor_id: 0x004C,
            product_id: 0x029C,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&029c&Col02#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 85]), // Pull immediately returns 85%
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &["--json".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert_eq!(
            output,
            "[{\"name\":\"Magic Keyboard (2021)\",\"vendor_id\":\"0x004c\",\"product_id\":\"0x029c\",\"battery\":85}]\n"
        );
    }

    #[test]
    fn test_e2e_json_format_null_battery() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x05AC,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&000205ac_PID&0269&Col02#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]),
            pushed_reports: vec![],
            feature_report_0x47: None,
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &["--json".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert_eq!(
            output,
            "[{\"name\":\"Magic Mouse 2\",\"vendor_id\":\"0x05ac\",\"product_id\":\"0x0269\",\"battery\":null}]\n"
        );
    }

    #[test]
    fn test_e2e_magic_mouse_push_sequence() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x05AC,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&000205ac_PID&0269&Col02#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]), // Pull returns placeholder
            pushed_reports: vec![vec![0x90, 0x04, 46]],     // Push stream returns 46%
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("46%"));
    }

    #[test]
    fn test_e2e_magic_mouse_push_after_silent_chunks() {
        // Real hidapi returns Ok(0) for each read chunk with no data; the tool must keep
        // waiting (up to 2000 ms) instead of giving up after the first silent chunk.
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#a&31e5d054&2a&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]),
            pushed_reports: vec![vec![], vec![], vec![], vec![0x90, 0x04, 63]],
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert_eq!(output, "Magic Mouse 2: 63%\n");
    }

    #[test]
    fn test_e2e_apple_driver_hidden_interface_fallback_0x47() {
        let mut mock = MockBackend::new();
        // Simulates Apple driver hiding the 0xFF00 interface, exposing only standard Col01
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0x0001,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col01#...".to_string(),
            input_report_0x90: None, // 0x90 unsupported or fails
            feature_report_0x47: Some(vec![0x47, 72]), // Standard battery strength fallback
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("72%"));
    }

    #[test]
    fn test_e2e_multi_collection_grouping() {
        let mut mock = MockBackend::new();
        // Real Windows instance IDs differ per collection: Col01 ends in &0000, Col02 in &0001.
        // Col01: Standard keyboard collection
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard",
            vendor_id: 0x004C,
            product_id: 0x0267,
            usage_page: 0x0001,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0267&Col01#a&31e5d054&2a&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}".to_string(),
            ..Default::default()
        });
        // Col02: Vendor-defined battery collection (priority 1)
        mock.add_interface(MockDeviceConfig {
            name: "Magic Keyboard",
            vendor_id: 0x004C,
            product_id: 0x0267,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0267&Col02#a&31e5d054&2a&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 91]),
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        // Ensure both collections were grouped into ONE physical device entry, not two
        assert_eq!(output.matches("Magic Keyboard").count(), 1);
        assert!(output.contains("91%"));
    }

    #[test]
    fn test_e2e_timeout_battery_unavailable() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 0x00]), // 0% placeholder
            pushed_reports: vec![], // No push reports arrive within timeout
            feature_report_0x47: None,
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.to_lowercase().contains("battery unavailable"));
    }

    #[test]
    fn test_e2e_dump_diagnostic_output() {
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x05AC,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&000205ac_PID&0269&Col02#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x04, 50]),
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &["--dump".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("0x05AC"));
        assert!(output.contains("0x0269"));
        assert!(output.contains("0xFF00"));
    }

    #[test]
    fn test_e2e_duplicate_model_disambiguation() {
        let mut mock = MockBackend::new();
        // First Magic Mouse 2
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#dev_alpha#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 45]),
            ..Default::default()
        });
        // Second Magic Mouse 2 (distinct physical device path)
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            path: r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#dev_beta#...".to_string(),
            input_report_0x90: Some(vec![0x90, 0x00, 80]),
            ..Default::default()
        });

        let (output, exit_code) = run_app(mock, &[]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("Magic Mouse 2 #1: 45%"));
        assert!(output.contains("Magic Mouse 2 #2: 80%"));
    }

    #[test]
    fn test_e2e_unknown_argument_error() {
        let mock = MockBackend::new();
        let res = run_app(mock, &["--invalid-flag".to_string()]);
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert!(err.contains("unrecognized argument '--invalid-flag'"));
        assert!(err.contains("--help"));
    }
}

