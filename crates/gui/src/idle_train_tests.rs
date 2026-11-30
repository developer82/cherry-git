//! Tests of the idle train's drawing (`ui/components/idle_train.slint`),
//! rendered in isolation: it fades in when a trip starts.

use slint::ComponentHandle as _;

// No `#[edition]`: the harness must compile the component with the same
// (default) language edition as the app's build script, which sets none.
// The macro reports that as a deprecation warning.
#[allow(deprecated)]
mod harness {
    slint::slint! {
        import { IdleTrain } from "ui/components/idle_train.slint";
        import { TrainBridge } from "ui/components/train_bridge.slint";
        import { Theme } from "ui/themes/theme.slint";

        export component IdleTrainHarness inherits Window {
            width: 100px;
            height: 200px;
            in property <bool> running;
            out property <float> appear: train.appear;
            changed running => { TrainBridge.running = self.running; }
            in property <float> dark-amount: 1;
            changed dark-amount => { Theme.dark-amount = self.dark-amount; }
            out property <color> steam: Theme.train-steam;
            out property <color> list-background: Theme.bg;
            train := IdleTrain {}
        }
    }
}
use harness::IdleTrainHarness;

/// Advances Slint's mock clock and runs pending animations.
fn advance(millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
}

#[test]
fn train_fades_in_when_a_trip_starts() {
    i_slint_backend_testing::init_no_event_loop();
    let harness = IdleTrainHarness::new().unwrap();
    harness.show().unwrap();
    assert!(harness.get_appear().abs() < f32::EPSILON, "hidden at first");

    harness.set_running(true);
    advance(0);
    advance(150);
    let midway = harness.get_appear();
    assert!(midway > 0.0 && midway < 1.0, "mid-fade, got {midway}");
    advance(300);
    assert!((harness.get_appear() - 1.0).abs() < f32::EPSILON);
}

/// Relative luminance (WCAG) of an sRGB color.
fn luminance(color: slint::Color) -> f64 {
    let channel = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.red()) + 0.7152 * channel(color.green()) + 0.0722 * channel(color.blue())
}

/// WCAG contrast ratio between two colors.
fn contrast(a: slint::Color, b: slint::Color) -> f64 {
    let (light, dark) = {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb), la.min(lb))
    };
    (light + 0.05) / (dark + 0.05)
}

#[test]
fn steam_stands_out_from_the_background_in_both_themes() {
    i_slint_backend_testing::init_no_event_loop();
    let harness = IdleTrainHarness::new().unwrap();
    for dark_amount in [0.0, 1.0] {
        harness.set_dark_amount(dark_amount);
        let ratio = contrast(harness.get_steam(), harness.get_list_background());
        assert!(
            ratio >= 2.5,
            "steam contrast {ratio:.2} too low with dark-amount {dark_amount}"
        );
    }
}
