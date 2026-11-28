//! The [`InsightRange`] value object.

/// The time span the repository dashboard summarizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InsightRange {
    /// The last 30 days.
    Days30,
    /// The last 90 days.
    Days90,
    /// The last 365 days.
    #[default]
    Year,
    /// The whole loaded history.
    All,
}

/// The length of one point of an activity chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BucketSize {
    /// One calendar day.
    Day,
    /// One week, starting on Monday.
    Week,
    /// One calendar month.
    Month,
}

impl InsightRange {
    /// Every range, in the order they are offered to the user.
    pub const ALL: [Self; 4] = [Self::Days30, Self::Days90, Self::Year, Self::All];

    /// Number of days covered, or `None` for the whole history.
    #[must_use]
    pub const fn days(self) -> Option<i64> {
        match self {
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
            Self::Year => Some(365),
            Self::All => None,
        }
    }

    /// The first day (days since 1970-01-01) in the range ending on
    /// `today`; for [`Self::All`], `first_day` (the oldest commit's day).
    #[must_use]
    pub fn start_day(self, today: i64, first_day: Option<i64>) -> i64 {
        match self.days() {
            Some(days) => today - days + 1,
            None => first_day.unwrap_or(today).min(today),
        }
    }

    /// How long one chart point lasts when `span_days` days are shown.
    #[must_use]
    pub const fn bucket_size(self, span_days: i64) -> BucketSize {
        match self {
            Self::Days30 => BucketSize::Day,
            Self::Days90 | Self::Year => BucketSize::Week,
            Self::All if span_days <= 120 => BucketSize::Day,
            Self::All if span_days <= 730 => BucketSize::Week,
            Self::All => BucketSize::Month,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_the_last_year() {
        assert_eq!(InsightRange::default(), InsightRange::Year);
        assert_eq!(InsightRange::ALL.len(), 4);
    }

    #[test]
    fn fixed_ranges_end_today() {
        assert_eq!(InsightRange::Days30.start_day(100, Some(0)), 71);
        assert_eq!(InsightRange::Days90.start_day(100, None), 11);
        assert_eq!(InsightRange::Year.start_day(1_000, Some(0)), 636);
    }

    #[test]
    fn the_whole_history_starts_at_the_first_commit() {
        assert_eq!(InsightRange::All.start_day(100, Some(40)), 40);
        assert_eq!(InsightRange::All.start_day(100, None), 100);
        // A commit dated in the future does not start the range after today.
        assert_eq!(InsightRange::All.start_day(100, Some(140)), 100);
    }

    #[test]
    fn longer_spans_use_longer_buckets() {
        assert_eq!(InsightRange::Days30.bucket_size(30), BucketSize::Day);
        assert_eq!(InsightRange::Days90.bucket_size(90), BucketSize::Week);
        assert_eq!(InsightRange::Year.bucket_size(365), BucketSize::Week);
        assert_eq!(InsightRange::All.bucket_size(60), BucketSize::Day);
        assert_eq!(InsightRange::All.bucket_size(400), BucketSize::Week);
        assert_eq!(InsightRange::All.bucket_size(3_000), BucketSize::Month);
    }
}
