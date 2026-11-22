//! Shows toast notifications and handles what the user does with them.
//!
//! Thread ownership: the [`ToastController`], its [`ToastQueue`], and the
//! Slint model live on the UI thread and are only touched by Slint callbacks
//! and UI-thread code. The model is updated in place (rows appended,
//! changed, or removed) so each toast keeps its own enter and exit
//! animation; timing (auto-dismiss, exit) runs in the Slint components.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use slint::{Model, VecModel};

use crate::bindings::{toast_action_from_slint, toast_data};
use crate::state::toasts::{ToastChange, ToastQueue};
use crate::ui::{MainWindow, ToastData};
use crate::view_models::{ToastActionKind, ToastViewModel};

/// Runs when the user picks one of a toast's actions.
pub(crate) type ToastActionHandler = Box<dyn Fn(ToastActionKind)>;

/// UI-thread owner of the toasts on screen; see the module documentation.
pub(crate) struct ToastController {
    queue: RefCell<ToastQueue>,
    model: Rc<VecModel<ToastData>>,
    handlers: RefCell<HashMap<u64, Rc<ToastActionHandler>>>,
}

impl ToastController {
    /// A controller showing its toasts in `window`.
    pub(crate) fn new(window: &MainWindow) -> Rc<Self> {
        let model = Rc::new(VecModel::default());
        window.set_toasts(slint::ModelRc::from(Rc::clone(&model)));
        Rc::new(Self {
            queue: RefCell::default(),
            model,
            handlers: RefCell::default(),
        })
    }

    /// Shows `toast`; `on_action` runs when the user picks one of its
    /// actions (after the toast starts closing). Returns the toast's id.
    pub(crate) fn show(&self, toast: ToastViewModel, on_action: Option<ToastActionHandler>) -> u64 {
        let (id, changes) = self.queue.borrow_mut().push(toast);
        if let Some(handler) = on_action {
            self.handlers.borrow_mut().insert(id, Rc::new(handler));
        }
        self.apply(&changes);
        id
    }

    /// Starts closing toast `id` (close button or auto-dismiss).
    pub(crate) fn close(&self, id: u64) {
        let change = self.queue.borrow_mut().dismiss(id);
        self.apply(change.as_slice());
    }

    /// The user picked `action` on toast `id`: the toast closes and its
    /// handler runs. Unknown or already closing toasts are ignored.
    pub(crate) fn invoke(&self, id: u64, action: ToastActionKind) {
        let change = self.queue.borrow_mut().dismiss(id);
        let Some(change) = change else { return };
        self.apply(&[change]);
        let handler = self.handlers.borrow_mut().remove(&id);
        // No borrow is held: the handler may show new toasts.
        if let Some(handler) = handler {
            handler(action);
        }
    }

    /// Toast `id` finished its exit animation: drop it.
    pub(crate) fn removed(&self, id: u64) {
        let change = self.queue.borrow_mut().remove(id);
        self.handlers.borrow_mut().remove(&id);
        self.apply(change.as_slice());
    }

    /// The toasts on screen, oldest first.
    #[cfg(test)]
    pub(crate) fn toasts(&self) -> Vec<ToastViewModel> {
        self.queue.borrow().toasts().to_vec()
    }

    fn apply(&self, changes: &[ToastChange]) {
        let queue = self.queue.borrow();
        let toasts = queue.toasts();
        for change in changes {
            match *change {
                ToastChange::Pushed => {
                    if let Some(toast) = toasts.last() {
                        self.model.push(toast_data(toast));
                    }
                }
                ToastChange::Updated(index) => {
                    if let Some(toast) = toasts.get(index) {
                        self.model.set_row_data(index, toast_data(toast));
                    }
                }
                ToastChange::Removed(index) => {
                    if index < self.model.row_count() {
                        self.model.remove(index);
                    }
                }
            }
        }
    }
}

/// Connects the window's toast callbacks to `toasts`.
pub(crate) fn wire_toasts(window: &MainWindow, toasts: &Rc<ToastController>) {
    let close = Rc::clone(toasts);
    window.on_toast_close_requested(move |id| {
        if let Ok(id) = u64::try_from(id) {
            close.close(id);
        }
    });
    let invoke = Rc::clone(toasts);
    window.on_toast_action_invoked(move |id, action| {
        if let Ok(id) = u64::try_from(id) {
            invoke.invoke(id, toast_action_from_slint(action));
        }
    });
    let removed = Rc::clone(toasts);
    window.on_toast_removed(move |id| {
        if let Ok(id) = u64::try_from(id) {
            removed.removed(id);
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::view_models::{ToastIcon, ToastMessage};

    pub(crate) fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    fn toast() -> ToastViewModel {
        ToastViewModel::new(ToastMessage::BranchSwitched, "dev", ToastIcon::Success)
    }

    fn shown(window: &MainWindow) -> Vec<(i32, bool)> {
        window
            .get_toasts()
            .iter()
            .map(|data| (data.id, data.leaving))
            .collect()
    }

    #[test]
    fn shown_toasts_appear_in_the_window_model() {
        let window = window();
        let toasts = ToastController::new(&window);
        let first = toasts.show(toast(), None);
        let second = toasts.show(toast().dismissable(), None);
        let ids = [first, second].map(|id| i32::try_from(id).unwrap());
        assert_eq!(shown(&window), vec![(ids[0], false), (ids[1], false)]);
        assert!(window.get_toasts().row_data(1).unwrap().auto_dismiss);
    }

    #[test]
    fn closing_marks_leaving_in_place_then_removal_drops_the_row() {
        let window = window();
        let toasts = ToastController::new(&window);
        let id = toasts.show(toast(), None);
        let model = window.get_toasts();
        toasts.close(id);
        // Same model, row changed in place (keeps its animation state).
        assert_eq!(window.get_toasts(), model);
        assert_eq!(shown(&window), vec![(1, true)]);
        toasts.removed(id);
        assert!(shown(&window).is_empty());
        assert!(toasts.toasts().is_empty());
        // Unknown ids are ignored.
        toasts.close(id);
        toasts.removed(id);
    }

    #[test]
    fn actions_close_the_toast_and_run_the_handler_once() {
        let window = window();
        let toasts = ToastController::new(&window);
        let picked = Rc::new(Cell::new(None));
        let record = Rc::clone(&picked);
        let id = toasts.show(
            toast().with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss]),
            Some(Box::new(move |action| record.set(Some(action)))),
        );
        toasts.invoke(id, ToastActionKind::Retry);
        assert_eq!(picked.get(), Some(ToastActionKind::Retry));
        assert!(toasts.toasts()[0].leaving);
        picked.set(None);
        toasts.invoke(id, ToastActionKind::Dismiss);
        assert_eq!(picked.get(), None, "a closing toast ignores more clicks");
    }

    #[test]
    fn handlers_may_show_new_toasts() {
        let window = window();
        let toasts = ToastController::new(&window);
        let weak = Rc::downgrade(&toasts);
        let id = toasts.show(
            toast().with_actions(vec![ToastActionKind::Retry]),
            Some(Box::new(move |_| {
                if let Some(toasts) = weak.upgrade() {
                    toasts.show(toast(), None);
                }
            })),
        );
        toasts.invoke(id, ToastActionKind::Retry);
        assert_eq!(toasts.toasts().len(), 2);
    }

    #[test]
    fn window_callbacks_reach_the_controller() {
        let window = window();
        let toasts = ToastController::new(&window);
        wire_toasts(&window, &toasts);
        let picked = Rc::new(Cell::new(false));
        let record = Rc::clone(&picked);
        let with_action = toasts.show(
            toast().with_actions(vec![ToastActionKind::Retry]),
            Some(Box::new(move |_| record.set(true))),
        );
        let plain = toasts.show(toast(), None);
        let id = |id: u64| i32::try_from(id).unwrap();
        window.invoke_toast_action_invoked(id(with_action), crate::ui::ToastActionKind::Retry);
        assert!(picked.get());
        window.invoke_toast_close_requested(id(plain));
        assert!(toasts.toasts().iter().all(|toast| toast.leaving));
        window.invoke_toast_removed(id(with_action));
        window.invoke_toast_removed(id(plain));
        assert!(toasts.toasts().is_empty());
        // Negative ids from the UI are ignored.
        window.invoke_toast_close_requested(-1);
        window.invoke_toast_action_invoked(-1, crate::ui::ToastActionKind::Dismiss);
        window.invoke_toast_removed(-1);
    }
}
