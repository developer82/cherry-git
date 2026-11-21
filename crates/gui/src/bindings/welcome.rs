//! Welcome screen greeting ⇄ Slint properties.

use cherry_git_domain::DayPeriod;

use crate::ui::{GreetingData, GreetingPeriod, MainWindow};

/// The Slint value for `period`.
pub(crate) fn greeting_period_to_slint(period: DayPeriod) -> GreetingPeriod {
    match period {
        DayPeriod::Morning => GreetingPeriod::Morning,
        DayPeriod::Afternoon => GreetingPeriod::Afternoon,
        DayPeriod::Evening => GreetingPeriod::Evening,
        DayPeriod::Night => GreetingPeriod::Night,
    }
}

/// Sets the part of the day the greeting is for, keeping the name. Must be
/// called on the Slint event loop thread.
pub(crate) fn apply_greeting_period(window: &MainWindow, period: DayPeriod) {
    let greeting = window.get_greeting();
    let period = greeting_period_to_slint(period);
    if greeting.period != period {
        window.set_greeting(GreetingData { period, ..greeting });
    }
}

/// Shows this build's version on the Welcome screen. Must be called on the
/// Slint event loop thread.
pub(crate) fn apply_app_version(window: &MainWindow) {
    window.set_app_version(env!("CARGO_PKG_VERSION").into());
}

/// Sets the name to greet (`None` for a greeting without a name) and shows
/// the greeting. Must be called on the Slint event loop thread.
pub(crate) fn apply_greeting_name(window: &MainWindow, name: Option<&str>) {
    window.set_greeting(GreetingData {
        user_name: name.unwrap_or_default().into(),
        ready: true,
        ..window.get_greeting()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_period_has_a_greeting_period() {
        let cases = [
            (DayPeriod::Morning, GreetingPeriod::Morning),
            (DayPeriod::Afternoon, GreetingPeriod::Afternoon),
            (DayPeriod::Evening, GreetingPeriod::Evening),
            (DayPeriod::Night, GreetingPeriod::Night),
        ];
        for (period, expected) in cases {
            assert_eq!(greeting_period_to_slint(period), expected);
        }
    }
}
