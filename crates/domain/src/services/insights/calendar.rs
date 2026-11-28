//! Calendar arithmetic on Unix timestamps for the repository insights.
//!
//! Days are counted since 1970-01-01 in a given time zone (as a UTC offset),
//! so the domain needs no date library. Conversions use the proleptic
//! Gregorian calendar (Howard Hinnant's `days_from_civil` algorithms).

/// Seconds in a day.
pub const SECONDS_PER_DAY: i64 = 86_400;

/// A moment together with the UTC offset of the time zone it is seen in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalTime {
    /// Seconds since 1970-01-01 00:00 UTC.
    pub unix: i64,
    /// Offset of the time zone from UTC, in minutes (east is positive).
    pub utc_offset_minutes: i32,
}

impl LocalTime {
    /// Creates a local time.
    #[must_use]
    pub const fn new(unix: i64, utc_offset_minutes: i32) -> Self {
        Self {
            unix,
            utc_offset_minutes,
        }
    }

    /// Seconds since the epoch on the local wall clock.
    #[must_use]
    pub const fn wall_seconds(self) -> i64 {
        self.unix + self.utc_offset_minutes as i64 * 60
    }

    /// The local day, counted since 1970-01-01.
    #[must_use]
    pub const fn day(self) -> i64 {
        self.wall_seconds().div_euclid(SECONDS_PER_DAY)
    }

    /// The local hour of the day, 0–23.
    #[must_use]
    pub const fn hour(self) -> u8 {
        // Always in 0..24, so the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let hour = (self.wall_seconds().rem_euclid(SECONDS_PER_DAY) / 3_600) as u8;
        hour
    }

    /// The local weekday, 0 (Monday) to 6 (Sunday).
    #[must_use]
    pub const fn weekday(self) -> u8 {
        weekday(self.day())
    }
}

/// A calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    /// Year, e.g. 2026.
    pub year: i32,
    /// Month, 1–12.
    pub month: u8,
    /// Day of the month, 1–31.
    pub day: u8,
}

impl std::fmt::Display for CivilDate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        )
    }
}

/// The weekday of `day` (days since 1970-01-01): 0 (Monday) to 6 (Sunday).
#[must_use]
pub const fn weekday(day: i64) -> u8 {
    // 1970-01-01 was a Thursday (3).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let weekday = (day + 3).rem_euclid(7) as u8;
    weekday
}

/// The Monday on or before `day`.
#[must_use]
pub const fn week_start(day: i64) -> i64 {
    day - weekday(day) as i64
}

/// The first day of the month containing `day`.
#[must_use]
pub fn month_start(day: i64) -> i64 {
    let date = civil_from_days(day);
    days_from_civil(date.year, date.month, 1)
}

/// The first day of the month after the one containing `day`.
#[must_use]
pub fn next_month_start(day: i64) -> i64 {
    let date = civil_from_days(day);
    if date.month == 12 {
        days_from_civil(date.year + 1, 1, 1)
    } else {
        days_from_civil(date.year, date.month + 1, 1)
    }
}

/// Days since 1970-01-01 of a calendar date.
#[must_use]
pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The calendar date of `day` (days since 1970-01-01).
#[must_use]
pub fn civil_from_days(day: i64) -> CivilDate {
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    // Month and day are within 1..=12 and 1..=31; years fit in i32 for any
    // timestamp git can store.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    CivilDate {
        year: year as i32,
        month: month as u8,
        day: day_of_month as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_day_zero_and_a_thursday() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(0), 3);
        assert_eq!(
            civil_from_days(0),
            CivilDate {
                year: 1970,
                month: 1,
                day: 1
            }
        );
    }

    #[test]
    fn dates_round_trip_across_leap_years_and_before_the_epoch() {
        for day in [-800_000, -1, 0, 59, 60, 11_016, 20_784, 2_932_896] {
            let date = civil_from_days(day);
            assert_eq!(days_from_civil(date.year, date.month, date.day), day);
        }
        assert_eq!(
            civil_from_days(days_from_civil(2024, 2, 29)).to_string(),
            "2024-02-29"
        );
        assert_eq!(civil_from_days(-1).to_string(), "1969-12-31");
    }

    #[test]
    fn local_time_applies_the_utc_offset() {
        // 2026-11-27 23:30 UTC is already the 28th at 01:30 in UTC+2.
        let unix = days_from_civil(2026, 11, 27) * SECONDS_PER_DAY + 23 * 3_600 + 1_800;
        let utc = LocalTime::new(unix, 0);
        let east = LocalTime::new(unix, 120);
        assert_eq!(civil_from_days(utc.day()).to_string(), "2026-11-27");
        assert_eq!(civil_from_days(east.day()).to_string(), "2026-11-28");
        assert_eq!(utc.hour(), 23);
        assert_eq!(east.hour(), 1);
        assert_eq!(utc.weekday(), 4); // Friday
        assert_eq!(east.weekday(), 5);
    }

    #[test]
    fn negative_times_fall_on_the_previous_day() {
        let time = LocalTime::new(-1, 0);
        assert_eq!(time.day(), -1);
        assert_eq!(time.hour(), 23);
    }

    #[test]
    fn weeks_start_on_monday_and_months_on_the_first() {
        let friday = days_from_civil(2026, 11, 27);
        assert_eq!(week_start(friday), days_from_civil(2026, 11, 23));
        assert_eq!(
            week_start(days_from_civil(2026, 11, 23)),
            days_from_civil(2026, 11, 23)
        );
        assert_eq!(month_start(friday), days_from_civil(2026, 11, 1));
        assert_eq!(next_month_start(friday), days_from_civil(2026, 12, 1));
        assert_eq!(
            next_month_start(days_from_civil(2026, 12, 31)),
            days_from_civil(2027, 1, 1)
        );
    }
}
