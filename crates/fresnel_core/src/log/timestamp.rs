//! Wall-clock timestamps of log records, displayed as ISO 8601 UTC.
//!
//! UTC is used rather than local time: it needs no platform time zone database, and logs sent by players in
//! different countries can be compared directly.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds in one second.
const MILLIS_PER_SECOND: u64 = 1_000;
/// Seconds in one minute.
const SECONDS_PER_MINUTE: u64 = 60;
/// Minutes in one hour.
const MINUTES_PER_HOUR: u64 = 60;
/// Seconds in one day (UTC has no leap seconds in Unix time).
const SECONDS_PER_DAY: u64 = 86_400;

/// A point in time, in milliseconds since the Unix epoch (1970-01-01T00:00:00Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UtcTimestamp {
    unix_millis: u64,
}

impl UtcTimestamp {
    /// Current wall-clock time. A system clock set before 1970 reads as the epoch.
    pub(crate) fn now() -> Self {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self::from_unix_millis(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
    }

    pub(crate) const fn from_unix_millis(unix_millis: u64) -> Self {
        Self { unix_millis }
    }
}

impl fmt::Display for UtcTimestamp {
    /// Formats as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let millis = self.unix_millis % MILLIS_PER_SECOND;
        let unix_seconds = self.unix_millis / MILLIS_PER_SECOND;
        let second_of_day = unix_seconds % SECONDS_PER_DAY;
        let date = CivilDate::from_days_since_epoch(unix_seconds / SECONDS_PER_DAY);
        let hour = second_of_day / (SECONDS_PER_MINUTE * MINUTES_PER_HOUR);
        let minute = second_of_day / SECONDS_PER_MINUTE % MINUTES_PER_HOUR;
        let second = second_of_day % SECONDS_PER_MINUTE;
        write!(
            f,
            "{:04}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z",
            date.year, date.month, date.day
        )
    }
}

/// A proleptic Gregorian calendar date.
struct CivilDate {
    year: u64,
    month: u64,
    day: u64,
}

/// Days from 0000-03-01 to 1970-01-01. The algorithm counts from a March 1st so that the leap day is the
/// last day of its year.
const DAYS_FROM_MARCH_0000_TO_EPOCH: u64 = 719_468;
/// Days in a 400-year Gregorian cycle ("era").
const DAYS_PER_ERA: u64 = 146_097;
/// Years in a Gregorian era.
const YEARS_PER_ERA: u64 = 400;
/// Days in a non-leap year.
const DAYS_PER_YEAR: u64 = 365;
/// Years between two leap years, outside century exceptions.
const YEARS_PER_LEAP_CYCLE: u64 = 4;
/// Years in a century: century years are not leap years, except every era.
const YEARS_PER_CENTURY: u64 = 100;
/// Days in a 4-year cycle, minus one: the day of era at which the first leap correction applies.
const DAYS_PER_4_YEARS_MINUS_1: u64 = 1_460;
/// Days in a 100-year cycle, minus one: the day of era at which the first century correction applies.
const DAYS_PER_100_YEARS_MINUS_1: u64 = 36_524;
/// Days in the five months March to July, the period of the March-based month formula.
const DAYS_PER_5_MONTHS: u64 = 153;
/// Months in a year.
const MONTHS_PER_YEAR: u64 = 12;
/// Index of January in a March-based year, where months are counted from 0 = March.
const MARCH_BASED_JANUARY: u64 = 10;
/// Offset converting a March-based month index (0 = March) to a calendar month (3 = March).
const MARCH_MONTH_NUMBER: u64 = 3;

impl CivilDate {
    /// Converts days since 1970-01-01 to a calendar date.
    ///
    /// Howard Hinnant's `civil_from_days` algorithm, restricted to dates from 1970 on:
    /// <https://howardhinnant.github.io/date_algorithms.html#civil_from_days>.
    fn from_days_since_epoch(days: u64) -> Self {
        let days = days + DAYS_FROM_MARCH_0000_TO_EPOCH;
        let era = days / DAYS_PER_ERA;
        let day_of_era = days % DAYS_PER_ERA;
        let year_of_era = (day_of_era - day_of_era / DAYS_PER_4_YEARS_MINUS_1
            + day_of_era / DAYS_PER_100_YEARS_MINUS_1
            - day_of_era / (DAYS_PER_ERA - 1))
            / DAYS_PER_YEAR;
        let day_of_year = day_of_era
            - (DAYS_PER_YEAR * year_of_era + year_of_era / YEARS_PER_LEAP_CYCLE
                - year_of_era / YEARS_PER_CENTURY);
        // Months from March alternate 31 and 30 days with a period of 5 months / 153 days, which the linear
        // formulas below (coefficients 5 and 2) map exactly.
        let march_based_month = (5 * day_of_year + 2) / DAYS_PER_5_MONTHS;
        let day = day_of_year - (DAYS_PER_5_MONTHS * march_based_month + 2) / 5 + 1;
        let (month, year_offset) = if march_based_month < MARCH_BASED_JANUARY {
            (march_based_month + MARCH_MONTH_NUMBER, 0)
        } else {
            (march_based_month + MARCH_MONTH_NUMBER - MONTHS_PER_YEAR, 1)
        };
        Self {
            year: era * YEARS_PER_ERA + year_of_era + year_offset,
            month,
            day,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatted(unix_millis: u64) -> String {
        UtcTimestamp::from_unix_millis(unix_millis).to_string()
    }

    #[test]
    fn epoch_is_formatted_as_1970() {
        assert_eq!(formatted(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn leap_day_of_a_400_year_is_valid() {
        assert_eq!(formatted(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn century_without_leap_day_goes_from_february_to_march() {
        assert_eq!(formatted(4_107_628_799_999), "2100-03-01T23:59:59.999Z");
    }

    #[test]
    fn last_millisecond_of_a_year_is_formatted() {
        assert_eq!(formatted(946_684_799_999), "1999-12-31T23:59:59.999Z");
    }

    #[test]
    fn time_of_day_and_milliseconds_are_formatted() {
        assert_eq!(formatted(1_796_724_932_123), "2026-12-08T10:15:32.123Z");
    }
}
