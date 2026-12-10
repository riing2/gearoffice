// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Runtime system clock, timezone, locale, and injectable test clock for GearOffice AI
//! and document tools (comment timestamps, date pickers, relative-date resolution).
//!
//! Uses direct OS time APIs on Windows (`kernel32`: `GetLocalTime`, `GetTimeZoneInformation`,
//! `GetUserDefaultLocaleName`) and standard UTC/env fallback elsewhere with zero extra crate
//! dependencies so offline `--offline --locked` builds stay pristine.
#![allow(clippy::disallowed_methods)]

use std::cell::RefCell;

/// Snapshot of real local date, time, timezone, and locale captured at execution time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeClockSnapshot {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
    pub weekday: u8,
    /// Local offset from UTC in minutes (e.g. `+420` for `UTC+07:00`).
    pub utc_offset_minutes: i32,
    /// Human-readable OS timezone name (e.g. `"SE Asia Standard Time"` or `"Asia/Ho_Chi_Minh"`).
    pub timezone_name: String,
    /// BCP-47 locale tag (e.g. `"vi-VN"`, `"en-US"`).
    pub locale: String,
    /// Primary language subtag (e.g. `"vi"`, `"en"`).
    pub language: String,
}

impl RuntimeClockSnapshot {
    /// Constructs a deterministic snapshot (computing the exact weekday automatically via civil calendar math).
    pub fn from_parts(
        year: i32,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        utc_offset_minutes: i32,
        timezone_name: impl Into<String>,
        locale: impl Into<String>,
    ) -> Self {
        let locale_str = locale.into();
        let language = locale_str
            .split(['-', '_'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("vi")
            .to_ascii_lowercase();
        let days = days_from_civil(year as i64, month as u32, day as u32);
        let weekday = weekday_from_days(days);
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            weekday,
            utc_offset_minutes,
            timezone_name: timezone_name.into(),
            locale: locale_str,
            language,
        }
    }

    pub fn iso_date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn vi_slash_date(&self) -> String {
        format!("{:02}/{:02}/{:04}", self.day, self.month, self.year)
    }

    /// Vietnamese administrative document date format per Nghị định 30/2020/NĐ-CP:
    /// days 1–9 and months 1–2 are zero-padded (`ngày 05 tháng 02 năm 2026`, `ngày 15 tháng 3 năm 2026`).
    pub fn vi_admin_date(&self) -> String {
        format_vi_admin_date(self.year, self.month, self.day)
    }

    /// Standard Vietnamese prose date (`ngày 08 tháng 12 năm 2026`).
    pub fn vi_padded_date(&self) -> String {
        format!("ngày {:02} tháng {:02} năm {:04}", self.day, self.month, self.year)
    }

    pub fn iso_time(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    pub fn short_time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn utc_offset_iso(&self) -> String {
        let sign = if self.utc_offset_minutes >= 0 { '+' } else { '-' };
        let abs = self.utc_offset_minutes.unsigned_abs();
        format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
    }

    pub fn iso_datetime(&self) -> String {
        format!("{}T{}{}", self.iso_date(), self.iso_time(), self.utc_offset_iso())
    }

    pub fn weekday_vi(&self) -> &'static str {
        match self.weekday {
            0 => "Chủ nhật",
            1 => "Thứ Hai",
            2 => "Thứ Ba",
            3 => "Thứ Tư",
            4 => "Thứ Năm",
            5 => "Thứ Sáu",
            6 => "Thứ Bảy",
            _ => "Thứ Hai",
        }
    }

    pub fn add_days(&self, delta: i64) -> (i32, u8, u8) {
        let base = days_from_civil(self.year as i64, self.month as u32, self.day as u32);
        civil_from_days(base + delta)
    }

    pub fn start_of_month(&self) -> (i32, u8, u8) {
        (self.year, self.month, 1)
    }

    pub fn end_of_month(&self) -> (i32, u8, u8) {
        (self.year, self.month, days_in_month(self.year, self.month))
    }

    pub fn prev_month_range(&self) -> ((i32, u8, u8), (i32, u8, u8)) {
        let (y, m) = if self.month == 1 {
            (self.year - 1, 12)
        } else {
            (self.year, self.month - 1)
        };
        ((y, m, 1), (y, m, days_in_month(y, m)))
    }

    pub fn next_month_range(&self) -> ((i32, u8, u8), (i32, u8, u8)) {
        let (y, m) = if self.month == 12 {
            (self.year + 1, 1)
        } else {
            (self.year, self.month + 1)
        };
        ((y, m, 1), (y, m, days_in_month(y, m)))
    }

    /// ISO week (Monday..Sunday) containing today.
    pub fn this_week_range(&self) -> ((i32, u8, u8), (i32, u8, u8)) {
        let offset_from_mon = if self.weekday == 0 { 6 } else { (self.weekday - 1) as i64 };
        (self.add_days(-offset_from_mon), self.add_days(6 - offset_from_mon))
    }

    pub fn prev_week_range(&self) -> ((i32, u8, u8), (i32, u8, u8)) {
        let offset_from_mon = if self.weekday == 0 { 6 } else { (self.weekday - 1) as i64 };
        (self.add_days(-offset_from_mon - 7), self.add_days(-offset_from_mon - 1))
    }

    pub fn next_week_range(&self) -> ((i32, u8, u8), (i32, u8, u8)) {
        let offset_from_mon = if self.weekday == 0 { 6 } else { (self.weekday - 1) as i64 };
        (self.add_days(7 - offset_from_mon), self.add_days(13 - offset_from_mon))
    }

    /// Compact reference line enabling accurate relative-date resolution without guessing.
    pub fn relative_dates_summary(&self) -> String {
        let yest = self.add_days(-1);
        let tom = self.add_days(1);
        let eom = self.end_of_month();
        let (w_start, w_end) = self.this_week_range();
        let (pw_start, pw_end) = self.prev_week_range();
        let (nw_start, nw_end) = self.next_week_range();
        let (pm_start, pm_end) = self.prev_month_range();
        format!(
            "Hôm nay: {} ({}, {}, {}) | Hôm qua: {} | Ngày mai: {} | Tuần này: {}..{} | Tuần trước: {}..{} | Tuần sau: {}..{} | Tháng trước: {}..{} | Cuối tháng này: {} | Năm nay: {} | Năm sau: {}",
            self.iso_date(),
            self.weekday_vi(),
            self.vi_slash_date(),
            self.vi_admin_date(),
            fmt_iso(yest),
            fmt_iso(tom),
            fmt_iso(w_start),
            fmt_iso(w_end),
            fmt_iso(pw_start),
            fmt_iso(pw_end),
            fmt_iso(nw_start),
            fmt_iso(nw_end),
            fmt_iso(pm_start),
            fmt_iso(pm_end),
            fmt_iso(eom),
            self.year,
            self.year + 1,
        )
    }
}

/// Injectable clock trait so tests can verify normal days, month-end, year-end, and leap years deterministically.
pub trait RuntimeClock: Send + Sync {
    fn snapshot(&self) -> RuntimeClockSnapshot;
}

/// Production clock backed directly by the host operating system.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl SystemClock {
    pub fn now() -> RuntimeClockSnapshot {
        CLOCK_OVERRIDE.with(|slot| {
            if let Some(fixed) = slot.borrow().as_ref() {
                return fixed.clone();
            }
            read_os_clock_snapshot()
        })
    }
}

impl RuntimeClock for SystemClock {
    fn snapshot(&self) -> RuntimeClockSnapshot {
        Self::now()
    }
}

/// Deterministic clock for anti-regression testing.
#[derive(Clone, Debug)]
pub struct FixedClock(pub RuntimeClockSnapshot);

impl RuntimeClock for FixedClock {
    fn snapshot(&self) -> RuntimeClockSnapshot {
        self.0.clone()
    }
}

thread_local! {
    static CLOCK_OVERRIDE: RefCell<Option<RuntimeClockSnapshot>> = const { RefCell::new(None) };
}

/// Temporarily overrides `SystemClock::now()` on the current thread (used by `system_*` tool tests).
pub fn with_clock_override<T>(snapshot: RuntimeClockSnapshot, f: impl FnOnce() -> T) -> T {
    struct Guard(Option<RuntimeClockSnapshot>);
    impl Drop for Guard {
        fn drop(&mut self) {
            CLOCK_OVERRIDE.with(|slot| {
                *slot.borrow_mut() = self.0.take();
            });
        }
    }
    let prev = CLOCK_OVERRIDE.with(|slot| slot.borrow_mut().replace(snapshot));
    let _guard = Guard(prev);
    f()
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub fn format_vi_admin_date(year: i32, month: u8, day: u8) -> String {
    let d = if day < 10 { format!("0{day}") } else { day.to_string() };
    let m = if month <= 2 { format!("0{month}") } else { month.to_string() };
    format!("ngày {d} tháng {m} năm {year:04}")
}

pub fn fmt_iso(d: (i32, u8, u8)) -> String {
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

pub fn fmt_vi_slash(d: (i32, u8, u8)) -> String {
    format!("{:02}/{:02}/{:04}", d.2, d.1, d.0)
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Howard Hinnant's days-to-civil algorithm (days since 1970-01-01 -> `(year, month, day)`).
pub fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as i32, m as u8, d as u8)
}

/// 1970-01-01 was Thursday (4); returns 0=Sunday..6=Saturday.
pub fn weekday_from_days(days: i64) -> u8 {
    (days + 4).rem_euclid(7) as u8
}

#[cfg(windows)]
fn read_os_clock_snapshot() -> RuntimeClockSnapshot {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SystemTimeWin {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TimeZoneInfoWin {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTimeWin,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTimeWin,
        daylight_bias: i32,
    }

    impl Default for TimeZoneInfoWin {
        fn default() -> Self {
            Self {
                bias: 0,
                standard_name: [0; 32],
                standard_date: SystemTimeWin::default(),
                standard_bias: 0,
                daylight_name: [0; 32],
                daylight_date: SystemTimeWin::default(),
                daylight_bias: 0,
            }
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
        fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInfoWin) -> u32;
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }

    let mut st = SystemTimeWin::default();
    let mut tzi = TimeZoneInfoWin::default();
    let mut locale_buf = [0u16; 85];

    let tz_state = unsafe {
        GetLocalTime(&mut st);
        let state = GetTimeZoneInformation(&mut tzi);
        let _ = GetUserDefaultLocaleName(locale_buf.as_mut_ptr(), locale_buf.len() as i32);
        state
    };

    // TIME_ZONE_ID_DAYLIGHT == 2; TIME_ZONE_ID_STANDARD == 1; UTC = Local + Bias + sub-bias
    let effective_bias = match tz_state {
        2 => tzi.bias + tzi.daylight_bias,
        1 => tzi.bias + tzi.standard_bias,
        _ => tzi.bias,
    };
    let utc_offset_minutes = -effective_bias;

    let raw_tz_slice = if tz_state == 2 {
        &tzi.daylight_name[..]
    } else {
        &tzi.standard_name[..]
    };
    let tz_len = raw_tz_slice.iter().position(|&c| c == 0).unwrap_or(raw_tz_slice.len());
    let mut tz_name = String::from_utf16_lossy(&raw_tz_slice[..tz_len]).trim().to_string();
    if tz_name.is_empty() {
        let sign = if utc_offset_minutes >= 0 { '+' } else { '-' };
        let abs = utc_offset_minutes.unsigned_abs();
        tz_name = format!("UTC{sign}{:02}:{:02}", abs / 60, abs % 60);
    }

    let loc_len = locale_buf.iter().position(|&c| c == 0).unwrap_or(0);
    let mut locale = String::from_utf16_lossy(&locale_buf[..loc_len]).trim().to_string();
    if locale.is_empty() {
        locale = "vi-VN".to_string();
    }

    RuntimeClockSnapshot::from_parts(
        st.year as i32,
        st.month.clamp(1, 12) as u8,
        st.day.clamp(1, 31) as u8,
        st.hour.min(23) as u8,
        st.minute.min(59) as u8,
        st.second.min(59) as u8,
        utc_offset_minutes,
        tz_name,
        locale,
    )
}

#[cfg(not(windows))]
fn read_os_clock_snapshot() -> RuntimeClockSnapshot {
    let secs = unix_seconds();
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .ok()
        .and_then(|s| s.split('.').next().map(|x| x.replace('_', "-")))
        .filter(|s| !s.is_empty() && s != "C" && s != "POSIX")
        .unwrap_or_else(|| "vi-VN".to_string());
    let tz = std::env::var("TZ").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "UTC".to_string());
    RuntimeClockSnapshot::from_parts(
        y,
        m,
        d,
        (rest / 3600) as u8,
        ((rest % 3600) / 60) as u8,
        (rest % 60) as u8,
        0,
        tz,
        locale,
    )
}

/// Seconds since 1970-01-01 UTC.
pub(crate) fn unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The time now as `w:date` writes it (`2026-10-01T09:00:00Z`), to the minute as Word does.
pub(crate) fn now_utc() -> String {
    let secs = unix_seconds() / 60 * 60;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}
