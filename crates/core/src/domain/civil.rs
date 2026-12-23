//! Calendar dates in UTC, for names that are derived and never read back as local time.

use super::EpochMs;

const MS_PER_DAY: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Howard Hinnant's `civil_from_days`, which has no branches on leap years.
pub fn utc(at: EpochMs) -> UtcTime {
    let days = at.div_euclid(MS_PER_DAY);
    let seconds = at.rem_euclid(MS_PER_DAY) / 1000;
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    UtcTime {
        year: year_of_era + era * 400 + i64::from(month <= 2),
        month: month as u32,
        day: (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32,
        hour: (seconds / 3600) as u32,
        minute: (seconds % 3600 / 60) as u32,
        second: (seconds % 60) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: EpochMs) -> (i64, u32, u32, u32, u32, u32) {
        let t = utc(ms);
        (t.year, t.month, t.day, t.hour, t.minute, t.second)
    }

    // The expected values come from `date -u -d @<seconds>`.
    #[test]
    fn agrees_with_date_on_known_instants() {
        assert_eq!(at(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(at(951_782_400_000), (2000, 2, 29, 0, 0, 0));
        assert_eq!(at(1_798_036_200_999), (2026, 12, 23, 14, 30, 0));
        assert_eq!(at(1_798_761_599_000), (2026, 12, 31, 23, 59, 59));
    }
}
