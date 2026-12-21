#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub wday: u32,
    pub hour: u32,
    pub min: u32,
    pub day_index: i64,
}

impl LocalDate {
    pub fn clock_24h(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.min)
    }

    pub fn iso_day(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(target_env = "msvc")]
pub fn to_local_date(secs: i64) -> LocalDate {
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
    }
    unsafe extern "C" {
        fn _localtime64_s(tm: *mut Tm, time: *const i64) -> i32;
    }
    let mut tm = Tm::default();
    let ok = unsafe { _localtime64_s(&mut tm, &secs) == 0 };
    if !ok {
        return to_utc_date(secs);
    }
    let year = tm.tm_year + 1900;
    let month = (tm.tm_mon + 1).clamp(1, 12) as u32;
    let day = tm.tm_mday.clamp(1, 31) as u32;
    LocalDate {
        year,
        month,
        day,
        wday: tm.tm_wday.rem_euclid(7) as u32,
        hour: tm.tm_hour.clamp(0, 23) as u32,
        min: tm.tm_min.clamp(0, 59) as u32,
        day_index: civil_to_days(year, month, day),
    }
}

#[cfg(not(target_env = "msvc"))]
pub fn to_local_date(secs: i64) -> LocalDate {
    to_utc_date(secs)
}

pub fn civil_to_days(year: i32, month: u32, day: u32) -> i64 {
    let m = month.clamp(1, 12) as u64;
    let d = day.clamp(1, 31) as u64;
    let y = year as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub fn to_utc_date(secs: i64) -> LocalDate {
    let day_index = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let z = day_index as i128 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i128 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year_full = y + if month <= 2 { 1 } else { 0 };
    let year = year_full.clamp(i32::MIN as i128, i32::MAX as i128) as i32;
    let wday = (day_index as i128 + 4).rem_euclid(7) as u32;
    LocalDate {
        year,
        month,
        day,
        wday,
        hour: rem / 3600,
        min: (rem % 3600) / 60,
        day_index,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_shift_moves_the_clock_and_the_day() {
        let utc = civil_to_days(2026, 11, 14) * 86_400 + 18 * 60;
        let there = to_utc_date(utc);
        assert_eq!(there.clock_24h(), "00:18");
        assert_eq!(there.iso_day(), "2026-11-14");
        let central = to_utc_date(utc - 6 * 3600);
        assert_eq!(central.clock_24h(), "18:18");
        assert_eq!(central.iso_day(), "2026-11-13");
        assert_eq!(central.wday, 5);
    }
}
