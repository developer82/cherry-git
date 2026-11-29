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

        export component IdleTrainHarness inherits Window {
            width: 100px;
            height: 200px;
            in property <bool> running;
            out property <float> appear: train.appear;
            changed running => { TrainBridge.running = self.running; }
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
