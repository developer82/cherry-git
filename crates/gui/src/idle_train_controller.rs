//! Idle train controller: watches how the window is used, starts a train
//! up the commit graph when the app has sat idle in view long enough, and
//! moves it frame by frame.
//!
//! Lives on the UI thread; its timers run on the Slint event loop. The
//! per-frame work is a few pose lookups along a precomputed route.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cherry_git_application::WindowActivity;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::presenters::history::ROW_HEIGHT;
use crate::presenters::idle_train::{
    PUFF_SLOTS, RouteDice, TRAIN_CARS, TrainFrame, TrainTrip, plan_route,
};
use crate::state::idle_train::IdleTrainSchedule;
use crate::ui::{ActiveView, ChangesBridge, MainWindow, SteamPuffData, TrainBridge, TrainCarData};
use crate::view_models::GraphCell;

/// How often the controller checks whether a train is due.
const CHECK_INTERVAL: Duration = Duration::from_secs(5);
/// Time between two frames of a trip.
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Time since an arbitrary start, injected so tests control it.
pub(crate) type TrainClock = Rc<dyn Fn() -> Duration>;

/// The real clock: time since it was made.
pub(crate) fn system_train_clock() -> TrainClock {
    let start = Instant::now();
    Rc::new(move || start.elapsed())
}

/// A trip under way.
struct Trip {
    trip: TrainTrip,
    started: Duration,
    /// The graph the route was planned on.
    graph: Rc<Vec<GraphCell>>,
}

/// Runs the idle train. See the module documentation.
pub(crate) struct IdleTrainController {
    window: slint::Weak<MainWindow>,
    clock: TrainClock,
    schedule: RefCell<IdleTrainSchedule>,
    /// The shown history's graph, newest row first.
    graph: RefCell<Rc<Vec<GraphCell>>>,
    trip: RefCell<Option<Trip>>,
    /// Picks the way at each split of the graph, so every trip differs.
    dice: RefCell<RouteDice>,
    cars: Rc<VecModel<TrainCarData>>,
    puffs: Rc<VecModel<SteamPuffData>>,
    check_timer: slint::Timer,
    frame_timer: slint::Timer,
}

impl IdleTrainController {
    /// A controller for `window`, with trains on or off per the user's
    /// setting. Call [`Self::start`] to begin watching.
    pub(crate) fn new(window: &MainWindow, clock: TrainClock, enabled: bool) -> Rc<Self> {
        let cars = Rc::new(VecModel::from(vec![TrainCarData::default(); TRAIN_CARS]));
        let puffs = Rc::new(VecModel::from(vec![SteamPuffData::default(); PUFF_SLOTS]));
        let bridge = window.global::<TrainBridge>();
        bridge.set_cars(ModelRc::from(Rc::clone(&cars)));
        bridge.set_puffs(ModelRc::from(Rc::clone(&puffs)));
        bridge.set_running(false);
        let now = clock();
        Rc::new(Self {
            window: window.as_weak(),
            clock,
            schedule: RefCell::new(IdleTrainSchedule::new(enabled, now)),
            graph: RefCell::new(Rc::new(Vec::new())),
            trip: RefCell::new(None),
            dice: RefCell::new(RouteDice::from_entropy()),
            cars,
            puffs,
            check_timer: slint::Timer::default(),
            frame_timer: slint::Timer::default(),
        })
    }

    /// Starts checking, every few seconds, whether a train is due.
    pub(crate) fn start(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.check_timer
            .start(slint::TimerMode::Repeated, CHECK_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.check();
                }
            });
    }

    /// Records what the platform reported about the window.
    pub(crate) fn on_activity(&self, activity: WindowActivity) {
        self.schedule
            .borrow_mut()
            .on_activity(activity, (self.clock)());
    }

    /// Turns trains on or off (the user's setting); turning them off ends a
    /// trip under way.
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.schedule.borrow_mut().set_enabled(enabled);
        if !enabled {
            self.end_trip();
        }
    }

    /// The history now shows `graph`. A trip planned on another graph ends:
    /// its route no longer follows the lines.
    pub(crate) fn history_changed(&self, graph: Rc<Vec<GraphCell>>) {
        let outdated = self
            .trip
            .borrow()
            .as_ref()
            .is_some_and(|trip| trip.graph != graph);
        *self.graph.borrow_mut() = graph;
        if outdated {
            self.end_trip();
        }
    }

    #[cfg(test)]
    /// Whether a trip is under way.
    pub(crate) fn running(&self) -> bool {
        self.trip.borrow().is_some()
    }

    /// Starts a train if one is due now.
    pub(crate) fn check(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let now = (self.clock)();
        let in_view = self.graph_in_view(&window)
            && window.window().is_visible()
            && !window.window().is_minimized();
        if self.schedule.borrow().due(now, in_view) {
            self.start_trip(&window, now);
        }
    }

    /// Starts a train right away (the user asked for one), whatever the
    /// idle time and the setting, when the history's graph is shown.
    /// Ignored while a train is already on its way.
    pub(crate) fn start_now(self: &Rc<Self>) {
        if self.trip.borrow().is_some() {
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if self.graph_in_view(&window) {
            self.start_trip(&window, (self.clock)());
        }
    }

    /// Whether the history with its Graph column is the shown screen.
    fn graph_in_view(&self, window: &MainWindow) -> bool {
        window.global::<ChangesBridge>().get_active_view() == ActiveView::History
            && window.global::<TrainBridge>().get_graph_shown()
            && !self.graph.borrow().is_empty()
    }

    fn start_trip(self: &Rc<Self>, window: &MainWindow, now: Duration) {
        let bridge = window.global::<TrainBridge>();
        let bottom = bridge.get_list_top() + bridge.get_list_height();
        let graph = Rc::clone(&self.graph.borrow());
        let route = {
            let mut dice = self.dice.borrow_mut();
            plan_route(&graph, start_row(bottom), &mut |count| dice.roll(count))
        };
        let Some(route) = route else {
            return;
        };
        let trip = TrainTrip::new(route);
        self.show(&trip.frame(Duration::ZERO));
        *self.trip.borrow_mut() = Some(Trip {
            trip,
            started: now,
            graph,
        });
        self.schedule.borrow_mut().trip_started();
        bridge.set_running(true);
        tracing::debug!("idle train started");

        let weak = Rc::downgrade(self);
        self.frame_timer
            .start(slint::TimerMode::Repeated, FRAME_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.frame();
                }
            });
    }

    /// Moves the train to where it is now; ends the trip once it has
    /// driven off the top, or when the graph is no longer shown.
    pub(crate) fn frame(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let now = (self.clock)();
        let frame = {
            let trip = self.trip.borrow();
            let Some(trip) = trip.as_ref() else {
                return;
            };
            trip.trip.frame(now.saturating_sub(trip.started))
        };
        if frame.finished || !self.graph_in_view(&window) {
            self.end_trip();
        } else {
            self.show(&frame);
        }
    }

    /// Writes `frame` into the bridge's models, in place.
    fn show(&self, frame: &TrainFrame) {
        // The last wagon first, the engine last (drawn on top).
        for (row, car) in frame.cars.iter().rev().enumerate() {
            let engine = row == TRAIN_CARS - 1;
            self.cars.set_row_data(
                row,
                TrainCarData {
                    x: car.x,
                    y: car.y,
                    heading: car.heading,
                    engine,
                    // Wagons in the first lane colors after the main one.
                    lane: i32::try_from(TRAIN_CARS - 1 - row).unwrap_or_default(),
                },
            );
        }
        for (slot, puff) in frame.puffs.iter().enumerate() {
            self.puffs.set_row_data(
                slot,
                puff.map_or_else(SteamPuffData::default, |puff| SteamPuffData {
                    x: puff.x,
                    y: puff.y,
                    age: puff.age,
                    shown: true,
                }),
            );
        }
        if let Some(window) = self.window.upgrade() {
            window.global::<TrainBridge>().set_engine_y(frame.engine_y);
        }
    }

    /// Stops a trip under way and hides the train.
    fn end_trip(&self) {
        if self.trip.borrow_mut().take().is_none() {
            return;
        }
        self.frame_timer.stop();
        self.schedule.borrow_mut().trip_ended((self.clock)());
        for slot in 0..self.puffs.row_count() {
            self.puffs.set_row_data(slot, SteamPuffData::default());
        }
        if let Some(window) = self.window.upgrade() {
            window.global::<TrainBridge>().set_running(false);
        }
        tracing::debug!("idle train ended");
    }
}

/// The first row whose node is at or below `bottom` (content pixels): the
/// train starts there, just out of sight.
fn start_row(bottom: f32) -> usize {
    let row = ((bottom - ROW_HEIGHT / 2.0) / ROW_HEIGHT).ceil().max(0.0);
    // Rows are counted in the thousands at most; out-of-range values
    // saturate.
    row as usize
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::presenters::history::lane_x;
    use crate::presenters::idle_train::CAR_SPACING;
    use crate::state::idle_train::IDLE_TRAIN_DELAY;
    use crate::view_models::{GraphNodeStyle, LaneEdge};

    /// One straight lane of `count` commits.
    fn line(count: usize) -> Rc<Vec<GraphCell>> {
        let edge = LaneEdge {
            from_lane: 0,
            to_lane: 0,
        };
        Rc::new(
            (0..count)
                .map(|row| GraphCell {
                    strokes: Vec::new(),
                    node_x: lane_x(0),
                    node_lane: 0,
                    node_style: GraphNodeStyle::Filled,
                    top_edges: if row == 0 { Vec::new() } else { vec![edge] },
                    bottom_edges: vec![edge],
                })
                .collect(),
        )
    }

    struct Setup {
        window: MainWindow,
        time: Rc<Cell<Duration>>,
        controller: Rc<IdleTrainController>,
    }

    impl Setup {
        /// The history shown with its graph, the window unfocused at time 0.
        fn new(enabled: bool) -> Self {
            i_slint_backend_testing::init_no_event_loop();
            let window = MainWindow::new().unwrap();
            window.show().unwrap();
            window
                .global::<ChangesBridge>()
                .set_active_view(ActiveView::History);
            let bridge = window.global::<TrainBridge>();
            bridge.set_graph_shown(true);
            bridge.set_list_top(320.0);
            bridge.set_list_height(320.0);
            let time = Rc::new(Cell::new(Duration::ZERO));
            let now = Rc::clone(&time);
            let controller = IdleTrainController::new(&window, Rc::new(move || now.get()), enabled);
            controller.history_changed(line(40));
            controller.on_activity(WindowActivity::Focused(false));
            Self {
                window,
                time,
                controller,
            }
        }

        fn at(&self, time: Duration) -> &Self {
            self.time.set(time);
            self
        }

        fn bridge(&self) -> TrainBridge<'_> {
            self.window.global::<TrainBridge>()
        }

        fn cars(&self) -> Vec<TrainCarData> {
            self.bridge().get_cars().iter().collect()
        }
    }

    #[test]
    fn start_row_is_the_first_node_at_or_below_the_bottom() {
        assert_eq!(start_row(0.0), 0);
        assert_eq!(start_row(16.0), 0);
        assert_eq!(start_row(17.0), 1);
        assert_eq!(start_row(640.0), 20);
        assert_eq!(start_row(-50.0), 0);
    }

    #[test]
    fn train_starts_after_two_idle_minutes_just_below_the_visible_rows() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY / 2).controller.check();
        assert!(!setup.controller.running());

        setup.at(IDLE_TRAIN_DELAY).controller.check();
        assert!(setup.controller.running());
        assert!(setup.bridge().get_running());
        let cars = setup.cars();
        assert_eq!(cars.len(), TRAIN_CARS);
        let engine = cars.last().unwrap();
        assert!(engine.engine);
        assert!(cars[..TRAIN_CARS - 1].iter().all(|car| !car.engine));
        // Row 20's node is the first one below the visible rows (to 640);
        // the engine starts half a car further down, the wagons behind.
        assert_eq!(
            engine.y,
            20.0 * ROW_HEIGHT + ROW_HEIGHT / 2.0 + CAR_SPACING / 2.0
        );
        assert_eq!(setup.bridge().get_engine_y(), engine.y);
    }

    #[test]
    fn no_train_while_focused_or_out_of_view() {
        let setup = Setup::new(true);
        setup.controller.on_activity(WindowActivity::Focused(true));
        setup.at(10 * IDLE_TRAIN_DELAY).controller.check();
        assert!(!setup.controller.running(), "in use");

        setup.controller.on_activity(WindowActivity::Focused(false));
        setup
            .window
            .global::<ChangesBridge>()
            .set_active_view(ActiveView::Changes);
        setup.at(20 * IDLE_TRAIN_DELAY).controller.check();
        assert!(!setup.controller.running(), "history not shown");
    }

    #[test]
    fn no_train_when_disabled() {
        let setup = Setup::new(false);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        assert!(!setup.controller.running());
    }

    #[test]
    fn no_train_without_history() {
        let setup = Setup::new(true);
        setup.controller.history_changed(Rc::new(Vec::new()));
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        assert!(!setup.controller.running());
    }

    #[test]
    fn frames_move_the_train_up_and_update_rows_in_place() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        let cars = setup.bridge().get_cars();
        let start = setup.bridge().get_engine_y();

        setup
            .at(IDLE_TRAIN_DELAY + Duration::from_secs(1))
            .controller
            .frame();
        assert!(setup.bridge().get_engine_y() < start);
        assert_eq!(cars.row_count(), TRAIN_CARS, "same model, same rows");
        assert_eq!(
            cars.row_data(TRAIN_CARS - 1).unwrap().y,
            setup.bridge().get_engine_y()
        );
        let puffs: Vec<SteamPuffData> = setup.bridge().get_puffs().iter().collect();
        assert_eq!(puffs.len(), PUFF_SLOTS);
        assert!(puffs.iter().any(|puff| puff.shown));
    }

    #[test]
    fn interaction_does_not_stop_the_trip_which_ends_past_the_top() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        setup.controller.on_activity(WindowActivity::Input);
        setup.controller.on_activity(WindowActivity::Focused(true));
        setup
            .at(IDLE_TRAIN_DELAY + Duration::from_secs(1))
            .controller
            .frame();
        assert!(setup.controller.running(), "keeps driving");

        let end = IDLE_TRAIN_DELAY + Duration::from_secs(70);
        setup.at(end).controller.frame();
        assert!(!setup.controller.running());
        assert!(!setup.bridge().get_running());
        assert!(setup.bridge().get_puffs().iter().all(|puff| !puff.shown));

        // The next one waits two more minutes.
        setup.controller.on_activity(WindowActivity::Focused(false));
        setup.at(end + IDLE_TRAIN_DELAY / 2).controller.check();
        assert!(!setup.controller.running());
        setup.at(end + IDLE_TRAIN_DELAY).controller.check();
        assert!(setup.controller.running());
    }

    #[test]
    fn new_graph_ends_the_trip_but_the_same_graph_does_not() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        setup.controller.history_changed(line(40));
        assert!(setup.controller.running(), "same lines");
        setup.controller.history_changed(line(41));
        assert!(!setup.controller.running());
    }

    #[test]
    fn hiding_the_graph_ends_the_trip() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        setup.bridge().set_graph_shown(false);
        setup
            .at(IDLE_TRAIN_DELAY + Duration::from_secs(1))
            .controller
            .frame();
        assert!(!setup.controller.running());
    }

    #[test]
    fn turning_trains_off_ends_the_trip() {
        let setup = Setup::new(true);
        setup.at(IDLE_TRAIN_DELAY).controller.check();
        setup.controller.set_enabled(false);
        assert!(!setup.controller.running());
        assert!(!setup.bridge().get_running());
    }

    #[test]
    fn asking_starts_a_train_at_once_even_when_in_use_or_off() {
        let setup = Setup::new(false);
        setup.controller.on_activity(WindowActivity::Focused(true));
        setup.at(Duration::from_secs(1)).controller.start_now();
        assert!(setup.controller.running());
        assert!(setup.bridge().get_running());
    }

    #[test]
    fn asking_again_while_a_train_drives_changes_nothing() {
        let setup = Setup::new(true);
        setup.at(Duration::from_secs(1)).controller.start_now();
        setup.at(Duration::from_secs(3)).controller.frame();
        let engine = setup.bridge().get_engine_y();
        setup.controller.start_now();
        assert!(setup.controller.running());
        assert_eq!(
            setup.bridge().get_engine_y(),
            engine,
            "same trip, same place"
        );
        setup.at(Duration::from_secs(4)).controller.frame();
        assert!(
            setup.bridge().get_engine_y() < engine,
            "still timed from its start"
        );
    }

    #[test]
    fn asking_without_the_graph_shown_does_nothing() {
        let setup = Setup::new(true);
        setup.bridge().set_graph_shown(false);
        setup.controller.start_now();
        assert!(!setup.controller.running());
    }

    #[test]
    fn frame_without_a_trip_does_nothing() {
        let setup = Setup::new(true);
        setup.controller.frame();
        assert!(!setup.controller.running());
        assert!(!setup.bridge().get_running());
    }
}
