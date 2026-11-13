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

    #[test]
    fn test_e2e_help_displays_daemon_options() {
        let mock = MockBackend::new();
        let (output, exit_code) = run_app(mock, &["--help".to_string()]).unwrap();
        assert_eq!(exit_code, 0);
        assert!(output.contains("--daemon"));
        assert!(output.contains("--natural-scroll"));
        assert!(output.contains("--scroll-speed"));
        assert!(output.contains("--scroll-step"));
    }

    #[test]
    fn test_e2e_reject_missing_scroll_speed_value() {
        let mock = MockBackend::new();
        let res = run_app(mock, &["--scroll-speed".to_string()]);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("missing value for argument '--scroll-speed'"));
    }

    #[test]
    fn test_e2e_reject_invalid_scroll_speed_value() {
        let mock = MockBackend::new();
        let res = run_app(mock, &["--scroll-speed".to_string(), "not-a-number".to_string()]);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("invalid float value for '--scroll-speed'"));
    }

    fn create_synthetic_touch_frame(y_displacement: i32) -> Vec<u8> {
        let mut packet = vec![0u8; 14];
        packet[0] = 0x12;
        let mut tdata = [0u8; 8];
        let inverted_y = (-y_displacement) as u32 & 0x0FFF;
        tdata[1] = ((inverted_y & 0x0F) as u8) << 4;
        tdata[2] = ((inverted_y >> 4) & 0xFF) as u8;
        tdata[7] = 0x40;
        packet.extend_from_slice(&tdata);
        packet
    }

    #[test]
    fn test_e2e_daemon_handshake_and_touch_scrolling() {
        use apple_magic_battery_windows::run_app_with_emitter;
        use apple_magic_battery_windows::scroll::MockScrollEmitter;
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let mouse_path = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#daemon_test".to_string();
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: mouse_path.clone(),
            input_report_0x90: Some(vec![0x90, 0x00, 68]),
            pushed_reports: vec![
                create_synthetic_touch_frame(0),
                create_synthetic_touch_frame(25),
            ],
            endless_timeouts: true,
            ..Default::default()
        });

        let cancellation_token = Arc::new(AtomicBool::new(false));
        let emitter = MockScrollEmitter::new();

        let args = vec!["--daemon".to_string()];

        let mock_clone = mock.clone();
        let cancel_signal = Arc::clone(&cancellation_token);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cancel_signal.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let mut emitter_clone = emitter;
        let (output, exit_code) = run_app_with_emitter(
            mock,
            &mut emitter_clone,
            &args,
            &cancellation_token,
        )
        .unwrap();

        assert_eq!(exit_code, 0);
        assert_eq!(output, "Daemon stopped.\n");
        assert_eq!(
            mock_clone.get_sent_feature_reports_for_path(&mouse_path),
            vec![vec![0xF1, 0x02, 0x01]]
        );
        assert!(!emitter_clone.vertical_events.is_empty());
    }

    #[test]
    fn test_e2e_daemon_natural_scrolling_inversion() {
        use apple_magic_battery_windows::run_app_with_emitter;
        use apple_magic_battery_windows::scroll::MockScrollEmitter;
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let mouse_path = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#natural_test".to_string();
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: mouse_path.clone(),
            input_report_0x90: Some(vec![0x90, 0x00, 68]),
            pushed_reports: vec![
                create_synthetic_touch_frame(0),
                create_synthetic_touch_frame(25),
            ],
            endless_timeouts: true,
            ..Default::default()
        });

        let cancellation_token = Arc::new(AtomicBool::new(false));
        let emitter = MockScrollEmitter::new();

        let args = vec![
            "--daemon".to_string(),
            "--natural-scroll".to_string(),
            "--scroll-speed".to_string(),
            "1.0".to_string(),
            "--scroll-step".to_string(),
            "10.0".to_string(),
        ];

        let cancel_signal = Arc::clone(&cancellation_token);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cancel_signal.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let mut emitter_clone = emitter;
        let (output, exit_code) = run_app_with_emitter(
            mock,
            &mut emitter_clone,
            &args,
            &cancellation_token,
        )
        .unwrap();

        assert_eq!(exit_code, 0);
        assert_eq!(output, "Daemon stopped.\n");
        assert_eq!(emitter_clone.vertical_events, vec![-240]);
    }

    #[test]
    fn test_e2e_daemon_targets_col01_when_col02_rejects_feature_report() {
        use apple_magic_battery_windows::run_app_with_emitter;
        use apple_magic_battery_windows::scroll::MockScrollEmitter;
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let col01_path = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col01#col01_test".to_string();
        let col02_path = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#col02_test".to_string();

        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0x0001,
            usage: 0x0002,
            path: col01_path.clone(),
            send_feature_error: None,
            ..Default::default()
        });
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: col02_path.clone(),
            send_feature_error: Some("HidD_SetFeature: ERROR_INVALID_FUNCTION".to_string()),
            input_report_0x90: Some(vec![0x90, 0x00, 30]),
            pushed_reports: vec![
                create_synthetic_touch_frame(0),
                create_synthetic_touch_frame(25),
            ],
            endless_timeouts: true,
            ..Default::default()
        });

        let cancellation_token = Arc::new(AtomicBool::new(false));
        let mut emitter = MockScrollEmitter::new();
        let args = vec!["--daemon".to_string()];

        let mock_clone = mock.clone();
        let cancel_signal = Arc::clone(&cancellation_token);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cancel_signal.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let (output, exit_code) =
            run_app_with_emitter(mock, &mut emitter, &args, &cancellation_token).unwrap();

        assert_eq!(exit_code, 0);
        assert_eq!(output, "Daemon stopped.\n");
        assert_eq!(
            mock_clone.get_sent_feature_reports_for_path(&col01_path),
            vec![vec![0xF1, 0x02, 0x01]]
        );
        assert!(mock_clone
            .get_sent_feature_reports_for_path(&col02_path)
            .is_empty());
        assert_eq!(emitter.vertical_events, vec![240]);
    }

    #[test]
    fn test_e2e_daemon_preserves_scroll_tracking_across_short_read_timeouts() {
        use apple_magic_battery_windows::run_app_with_emitter;
        use apple_magic_battery_windows::scroll::MockScrollEmitter;
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let col02_path = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&0269&Col02#timeout_test".to_string();
        let mut mock = MockBackend::new();
        mock.add_interface(MockDeviceConfig {
            name: "Magic Mouse 2",
            vendor_id: 0x004C,
            product_id: 0x0269,
            usage_page: 0xFF00,
            usage: 0x0014,
            path: col02_path,
            input_report_0x90: Some(vec![0x90, 0x00, 30]),
            pushed_reports: vec![
                create_synthetic_touch_frame(0),
                vec![],
                vec![],
                create_synthetic_touch_frame(25),
            ],
            endless_timeouts: true,
            ..Default::default()
        });

        let cancellation_token = Arc::new(AtomicBool::new(false));
        let mut emitter = MockScrollEmitter::new();
        let args = vec!["--daemon".to_string()];

        let cancel_signal = Arc::clone(&cancellation_token);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cancel_signal.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let (output, exit_code) =
            run_app_with_emitter(mock, &mut emitter, &args, &cancellation_token).unwrap();

        assert_eq!(exit_code, 0);
        assert_eq!(output, "Daemon stopped.\n");
        assert_eq!(emitter.vertical_events, vec![240]);
    }
}

