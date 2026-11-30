//! The [`AutoFetchInterval`] value object.

use std::time::Duration;

/// How often the open repository fetches from its remotes automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoFetchInterval {
    /// Every minute.
    #[default]
    OneMinute,
    /// Every five minutes.
    FiveMinutes,
    /// Every fifteen minutes.
    FifteenMinutes,
    /// Every thirty minutes.
    ThirtyMinutes,
}

impl AutoFetchInterval {
    /// Every interval, shortest first (the order the settings list them).
    pub const ALL: [Self; 4] = [
        Self::OneMinute,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::ThirtyMinutes,
    ];

    /// Time between two automatic fetches.
    #[must_use]
    pub fn duration(self) -> Duration {
        Duration::from_secs(60 * u64::from(self.minutes()))
    }

    /// Time between two automatic fetches, in minutes.
    #[must_use]
    pub fn minutes(self) -> u32 {
        match self {
            Self::OneMinute => 1,
            Self::FiveMinutes => 5,
            Self::FifteenMinutes => 15,
            Self::ThirtyMinutes => 30,
        }
    }

    /// The interval of `minutes` minutes, if it is one of [`Self::ALL`].
    #[must_use]
    pub fn from_minutes(minutes: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|interval| interval.minutes() == minutes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_one_minute() {
        assert_eq!(AutoFetchInterval::default(), AutoFetchInterval::OneMinute);
        assert_eq!(
            AutoFetchInterval::default().duration(),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn durations_grow_with_the_list_order() {
        let minutes: Vec<u32> = AutoFetchInterval::ALL.iter().map(|i| i.minutes()).collect();
        assert_eq!(minutes, vec![1, 5, 15, 30]);
        assert_eq!(
            AutoFetchInterval::ThirtyMinutes.duration(),
            Duration::from_secs(30 * 60)
        );
    }

    #[test]
    fn from_minutes_round_trips_and_rejects_other_values() {
        for interval in AutoFetchInterval::ALL {
            assert_eq!(
                AutoFetchInterval::from_minutes(interval.minutes()),
                Some(interval)
            );
        }
        assert_eq!(AutoFetchInterval::from_minutes(0), None);
        assert_eq!(AutoFetchInterval::from_minutes(2), None);
    }
}
