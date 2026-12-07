//! Exercise the keyboard IGT with CDP Tabs and real DOM focus changes.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use rgaa_obscura::ObscuraBridge;

#[tokio::test]
async fn dispatched_tabs_move_focus_and_report_five_repeats_as_a_trap() {
    if !rgaa_test_corpus::e2e::enabled("keyboard_focus") {
        return;
    }
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("allocate a CDP port");
    bridge.start_server().await.expect("start Obscura");

    let cycle = include_str!("fixtures/keyboard-focus.html");
    let trap = cycle.replace("data-trap=\"false\"", "data-trap=\"true\"");
    for (fixture, expected_status) in [(cycle, "complete"), (trap.as_str(), "incomplete")] {
        let url = format!(
            "data:text/html;charset=utf-8;base64,{}",
            STANDARD.encode(fixture)
        );
        let result = bridge
            .observe_keyboard(&url)
            .await
            .expect("observe keyboard focus")
            .keyboard;

        let focused: Vec<_> = result
            .igt_elements
            .iter()
            .map(|el| el.name.as_str())
            .collect();
        assert_eq!(focused, ["First", "Second"], "{result:?}");
        assert_eq!(result.status, expected_status, "{result:?}");
        if expected_status == "incomplete" {
            let [issue] = result.issues.as_slice() else {
                panic!("expected one keyboard trap issue: {result:?}");
            };
            assert_eq!(issue.rule, "keyboard-trap");
            assert_eq!(issue.element, "button:Second");
            assert!(issue.description.ends_with("for 5 consecutive tabs"));
        } else {
            assert!(result.issues.is_empty(), "{result:?}");
        }
    }
}
