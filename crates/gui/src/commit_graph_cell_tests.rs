//! Tests of the history graph cell's Driver View transition
//! (`ui/components/commit_graph_cell.slint`), rendered in isolation. The
//! nodes' elements and geometry are checked in the app's window tests: an
//! inline `slint!` harness has no debug info for element queries.

use slint::ComponentHandle as _;

// No `#[edition]`: the harness must compile the cell with the same
// (default) language edition as the app's build script, which sets none.
// The macro reports that as a deprecation warning.
#[allow(deprecated)]
mod harness {
    slint::slint! {
        import { CommitGraphCell } from "ui/components/commit_graph_cell.slint";

        export component GraphCellHarness inherits Window {
            width: 84px;
            height: 32px;
            in property <bool> driver-view;
            in property <bool> has-author: true;
            out property <float> avatar-opacity: cell.avatar-opacity;
            cell := CommitGraphCell {
                width: 84px;
                height: 32px;
                node-x: 26;
                node-lane: 1;
                driver-view: root.driver-view;
                has-author: root.has-author;
                initials: "AL";
            }
        }
    }
}
use harness::GraphCellHarness;

/// Advances Slint's mock clock and runs pending animations.
fn advance(millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
}

fn shown_cell() -> GraphCellHarness {
    i_slint_backend_testing::init_no_event_loop();
    let cell = GraphCellHarness::new().unwrap();
    cell.show().unwrap();
    cell
}

#[test]
fn nodes_are_dots_until_driver_view_is_on() {
    let cell = shown_cell();
    assert!(cell.get_avatar_opacity().abs() < f32::EPSILON);
}

#[test]
fn driver_view_cross_fades_between_the_dot_and_the_avatar() {
    let cell = shown_cell();
    cell.set_driver_view(true);
    advance(75);
    let midway = cell.get_avatar_opacity();
    assert!(midway > 0.0 && midway < 1.0, "mid-fade, got {midway}");
    advance(200);
    assert!((cell.get_avatar_opacity() - 1.0).abs() < f32::EPSILON);

    cell.set_driver_view(false);
    advance(75);
    let midway = cell.get_avatar_opacity();
    assert!(midway > 0.0 && midway < 1.0, "fading back, got {midway}");
    advance(200);
    assert!(cell.get_avatar_opacity().abs() < f32::EPSILON);
}

#[test]
fn rows_without_an_author_keep_the_dot_in_driver_view() {
    let cell = shown_cell();
    cell.set_has_author(false);
    cell.set_driver_view(true);
    advance(300);
    assert!(cell.get_avatar_opacity().abs() < f32::EPSILON);
}
