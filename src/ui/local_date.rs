//! Local calendar boundaries for the desktop's live file metadata.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type DateTime = [i32; 6]; // Year, month, day, hour, minute, second.
const DAY: i64 = 86_400;
pub(super) const SUPPORTED: bool = cfg!(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
));

pub(super) fn cutoff(input: &str) -> Option<SystemTime> {
    let seconds = day_start(parse_midnight(input)?, local_parts)?;
    if seconds < 0 {
        UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
    } else {
        UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
    }
}

pub(super) fn display(time: SystemTime) -> Option<String> {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_secs()).ok()?,
        Err(error) => {
            let duration = error.duration();
            -i64::try_from(duration.as_secs()).ok()? - i64::from(duration.subsec_nanos() != 0)
        }
    };
    let [year, month, day, hour, minute, _] = local_parts(seconds)?;
    Some(format!(
        "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"
    ))
}

fn parse_midnight(input: &str) -> Option<DateTime> {
    let (year, remainder) = input.trim().split_once('-')?;
    let (month, day) = remainder.split_once('-')?;
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day]
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let year = year.parse().ok()?;
    let month: i32 = month.parse().ok()?;
    let day = day.parse().ok()?;
    let month_lengths = [
        31,
        28 + i32::from(leap_year(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let last_day = *month_lengths.get((month - 1) as usize)?;
    (year > 0 && (1..=last_day).contains(&day)).then_some([year, month, day, 0, 0, 0])
}

fn leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

// Interpret the wall clock on a UTC calendar so subtracting the original UTC
// instant gives the timezone offset, including historical offsets in seconds.
fn civil_seconds([year, month, day, hour, minute, second]: DateTime) -> i64 {
    let prior = i64::from(year) - 1;
    let month_start = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let day_of_year =
        month_start[(month - 1) as usize] + day - 1 + i32::from(month > 2 && leap_year(year));
    let days = 365 * prior + prior.div_euclid(4) - prior.div_euclid(100)
        + prior.div_euclid(400)
        + i64::from(day_of_year)
        - 719_162; // Days preceding 1970-01-01.
    days * DAY + i64::from(hour * 3600 + minute * 60 + second)
}

fn day_start(midnight: DateTime, local: impl Fn(i64) -> Option<DateTime>) -> Option<i64> {
    let nominal = civil_seconds(midnight);
    let mut lower = nominal - 2 * DAY;
    let mut upper = nominal + 2 * DAY;
    let before = local(lower)?;
    let after = local(upper)?;
    if before >= midnight || after < midnight {
        return None;
    }

    // When midnight repeats, use its first occurrence. Round-trip candidates
    // using the offsets on both sides of the date, including non-DST changes.
    let candidates = [
        nominal - (civil_seconds(before) - lower),
        nominal - (civil_seconds(after) - upper),
    ];
    if let Some(first) = candidates
        .into_iter()
        .filter(|&instant| local(instant) == Some(midnight))
        .min()
    {
        return Some(first);
    }

    // A forward clock change can skip midnight. Find the first representable
    // time at or after the boundary, even if a zone skipped a calendar day.
    while upper - lower > 1 {
        let middle = lower + (upper - lower) / 2;
        if local(middle)? < midnight {
            lower = middle;
        } else {
            upper = middle;
        }
    }
    Some(upper)
}

#[cfg(all(
    any(target_os = "linux", target_os = "macos"),
    target_pointer_width = "64"
))]
fn local_parts(seconds: i64) -> Option<DateTime> {
    use std::{
        ffi::{c_char, c_int, c_long},
        mem::MaybeUninit,
    };

    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        day: c_int,
        month: c_int,
        year: c_int,
        weekday: c_int,
        yearday: c_int,
        is_dst: c_int,
        offset: c_long,
        zone: *const c_char,
    }
    unsafe extern "C" {
        fn localtime_r(seconds: *const i64, out: *mut Tm) -> *mut Tm;
    }

    let mut out = MaybeUninit::uninit();
    // SAFETY: These match the 64-bit Linux and macOS time_t and struct tm layouts.
    if unsafe { localtime_r(&seconds, out.as_mut_ptr()) }.is_null() {
        return None;
    }
    // SAFETY: A non-null return means localtime_r initialized the output.
    let time = unsafe { out.assume_init() };
    Some([
        time.year.checked_add(1900)?,
        time.month + 1,
        time.day,
        time.hour,
        time.min,
        time.sec,
    ])
}

#[cfg(windows)]
fn local_parts(seconds: i64) -> Option<DateTime> {
    use std::{ffi::c_void, ptr::null};

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct TimeFields {
        year: u16,
        month: u16,
        weekday: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millisecond: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(file_time: *const FileTime, utc: *mut TimeFields) -> i32;
        fn SystemTimeToTzSpecificLocalTimeEx(
            zone: *const c_void,
            utc: *const TimeFields,
            local: *mut TimeFields,
        ) -> i32;
    }

    let ticks = u64::try_from(seconds.checked_add(11_644_473_600)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let file_time = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut utc = TimeFields::default();
    let mut local = TimeFields::default();
    // SAFETY: The pointers refer to correctly laid out inputs and outputs. A
    // null zone requests the system's active timezone with dynamic DST rules.
    if unsafe { FileTimeToSystemTime(&file_time, &mut utc) } == 0
        || unsafe { SystemTimeToTzSpecificLocalTimeEx(null(), &utc, &mut local) } == 0
    {
        return None;
    }
    Some(
        [
            local.year,
            local.month,
            local.day,
            local.hour,
            local.minute,
            local.second,
        ]
        .map(i32::from),
    )
}

#[cfg(not(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
)))]
fn local_parts(_: i64) -> Option<DateTime> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_accepts_only_valid_calendar_dates() {
        assert_eq!(parse_midnight("2000-02-29"), Some([2000, 2, 29, 0, 0, 0]));
        assert_eq!(civil_seconds([1969, 12, 31, 23, 59, 59]), -1);
        for invalid in [
            "",
            "2026-2-01",
            "1900-02-29",
            "2026-04-31",
            "2026-00-01",
            "0000-01-01",
        ] {
            assert_eq!(parse_midnight(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn cutoff_handles_skipped_and_repeated_local_midnights() {
        let midnight = [2024, 6, 15, 0, 0, 0];
        let nominal = civil_seconds(midnight);
        for (transition, before, after, expected) in [
            (0, 3 * 3600, 3 * 3600, -3 * 3600), // Ordinary non-UTC midnight.
            (0, 0, 3600, 0),                    // The day starts at 01:00.
            (-1800, 3600, 0, -3600),            // The clock returns to the previous day.
        ] {
            let local = |instant: i64| {
                let offset = if instant < nominal + transition {
                    before
                } else {
                    after
                };
                let wall = instant + offset - nominal;
                let time = wall.rem_euclid(DAY) as i32;
                Some([
                    2024,
                    6,
                    15 + wall.div_euclid(DAY) as i32,
                    time / 3600,
                    time / 60 % 60,
                    time % 60,
                ])
            };
            assert_eq!(day_start(midnight, local), Some(nominal + expected));
        }
    }
}
