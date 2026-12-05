//! Local dates and times for Recent games ("Today", "Sat, Dec 5", "9:42 PM").

/// A moment in the PC's own time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl Local {
    /// Days since 1970-01-01 of this date, to compare dates.
    pub fn day_number(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }
}

/// Unix milliseconds in local time, with the daylight-saving rule of that date.
#[cfg(windows)]
pub fn local(ms: u64) -> Local {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME counts 100 ns steps from 1601-01-01.
    let ticks = ms.saturating_mul(10_000) + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut loc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: both point at valid, writable SYSTEMTIMEs; a null zone means the current one.
    let ok = unsafe { FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc) != 0 };
    if !ok {
        return utc_of(ms);
    }
    Local { year: i64::from(loc.wYear), month: u32::from(loc.wMonth), day: u32::from(loc.wDay), hour: u32::from(loc.wHour), minute: u32::from(loc.wMinute) }
}

#[cfg(not(windows))]
pub fn local(ms: u64) -> Local {
    utc_of(ms)
}

fn utc_of(ms: u64) -> Local {
    let secs = (ms / 1000) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    Local { year, month, day, hour: (rest / 3600) as u32, minute: (rest % 3600 / 60) as u32 }
}

/// "Today", "Yesterday", or "Sat, Dec 5".
pub fn day_label(at: Local, today: Local) -> String {
    match today.day_number() - at.day_number() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            // 1970-01-01 was a Thursday.
            let weekday = (at.day_number() + 4).rem_euclid(7) as usize;
            format!("{}, {} {}", DAYS[weekday], MONTHS[(at.month as usize).clamp(1, 12) - 1], at.day)
        }
    }
}

/// "9:42 PM".
pub fn clock(t: Local) -> String {
    let h = match t.hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{:02} {}", t.minute, if t.hour < 12 { "AM" } else { "PM" })
}

// Howard Hinnant's civil-date algorithms (http://howardhinnant.github.io/date_algorithms.html).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> Local {
        Local { year, month, day, hour, minute }
    }

    #[test]
    fn dates_round_trip_and_name_the_weekday() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 5)), (2026, 12, 5));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        let today = at(2026, 12, 7, 10, 0);
        assert_eq!(day_label(at(2026, 12, 7, 0, 5), today), "Today");
        assert_eq!(day_label(at(2026, 12, 6, 23, 0), today), "Yesterday");
        assert_eq!(day_label(at(2026, 12, 5, 21, 0), today), "Sat, Dec 5");
        assert_eq!(day_label(at(2026, 11, 30, 21, 0), today), "Mon, Nov 30");
    }

    #[test]
    fn clock_reads_like_a_watch() {
        assert_eq!(clock(at(2026, 1, 1, 0, 7)), "12:07 AM");
        assert_eq!(clock(at(2026, 1, 1, 12, 0)), "12:00 PM");
        assert_eq!(clock(at(2026, 1, 1, 21, 42)), "9:42 PM");
    }

    #[test]
    fn utc_fallback_matches_a_known_moment() {
        // 2026-12-05 21:42:00 UTC.
        let ms = (days_from_civil(2026, 12, 5) * 86_400 + 21 * 3600 + 42 * 60) as u64 * 1000;
        assert_eq!(utc_of(ms), at(2026, 12, 5, 21, 42));
    }
}
