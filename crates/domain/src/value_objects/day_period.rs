//! The [`DayPeriod`] value object.

/// Part of the day, used to greet the user ("Good morning", …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayPeriod {
    /// 05:00–11:59.
    Morning,
    /// 12:00–16:59.
    Afternoon,
    /// 17:00–20:59.
    Evening,
    /// 21:00–04:59.
    Night,
}

impl DayPeriod {
    /// The period containing local `hour` (0–23; larger values wrap around
    /// a 24-hour day).
    #[must_use]
    pub fn from_hour(hour: u8) -> Self {
        match hour % 24 {
            5..=11 => Self::Morning,
            12..=16 => Self::Afternoon,
            17..=20 => Self::Evening,
            _ => Self::Night,
        }
    }
}

/// The first candidate that is not empty after trimming whitespace, trimmed.
///
/// Candidates are produced lazily, so later (possibly slower) lookups run
/// only when earlier ones give nothing usable.
#[must_use]
pub fn first_usable_name<I>(candidates: I) -> Option<String>
where
    I: IntoIterator<Item = Option<String>>,
{
    candidates
        .into_iter()
        .flatten()
        .map(|name| name.trim().to_owned())
        .find(|name| !name.is_empty())
}

/// The first word of `name` ("Ada" for "Ada Lovelace"), used to greet the
/// user informally. A name without spaces (a login name, or a name written
/// without spaces, such as many Chinese names) is kept whole.
#[must_use]
pub fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_map_to_periods_at_every_boundary() {
        let cases = [
            (0, DayPeriod::Night),
            (4, DayPeriod::Night),
            (5, DayPeriod::Morning),
            (11, DayPeriod::Morning),
            (12, DayPeriod::Afternoon),
            (16, DayPeriod::Afternoon),
            (17, DayPeriod::Evening),
            (20, DayPeriod::Evening),
            (21, DayPeriod::Night),
            (23, DayPeriod::Night),
        ];
        for (hour, period) in cases {
            assert_eq!(DayPeriod::from_hour(hour), period, "hour {hour}");
        }
    }

    #[test]
    fn hours_past_a_day_wrap_around() {
        assert_eq!(DayPeriod::from_hour(24), DayPeriod::Night);
        assert_eq!(DayPeriod::from_hour(24 + 13), DayPeriod::Afternoon);
        assert_eq!(DayPeriod::from_hour(u8::MAX), DayPeriod::Afternoon);
    }

    #[test]
    fn first_usable_name_skips_missing_and_blank_candidates() {
        let name = first_usable_name([
            None,
            Some("  ".to_owned()),
            Some(" Ada Lovelace\n".to_owned()),
        ]);
        assert_eq!(name.as_deref(), Some("Ada Lovelace"));
    }

    #[test]
    fn first_name_is_the_first_word() {
        assert_eq!(first_name("Ada Lovelace"), "Ada");
        assert_eq!(first_name("  Ada\tKing Lovelace "), "Ada");
    }

    #[test]
    fn first_name_keeps_a_single_word_whole() {
        assert_eq!(first_name("ada"), "ada");
        assert_eq!(first_name("李小龙"), "李小龙");
        assert_eq!(first_name(""), "");
    }

    #[test]
    fn first_usable_name_keeps_candidate_order() {
        let name = first_usable_name([Some("first".to_owned()), Some("second".to_owned())]);
        assert_eq!(name.as_deref(), Some("first"));
    }

    #[test]
    fn first_usable_name_is_none_without_candidates() {
        assert_eq!(first_usable_name([None, Some(String::new())]), None);
        assert_eq!(first_usable_name(std::iter::empty()), None);
    }

    #[test]
    fn first_usable_name_stops_at_the_first_usable_candidate() {
        let mut calls = 0;
        let candidates = [Some("git"), Some("os")].into_iter().map(|name| {
            calls += 1;
            name.map(str::to_owned)
        });
        assert_eq!(first_usable_name(candidates).as_deref(), Some("git"));
        assert_eq!(calls, 1);
    }
}
