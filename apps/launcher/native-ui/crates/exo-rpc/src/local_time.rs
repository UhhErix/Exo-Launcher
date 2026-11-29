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

    pub fn clock_12h(&self) -> String {
        let suffix = if self.hour >= 12 { "PM" } else { "AM" };
        let h12 = match self.hour % 12 {
            0 => 12,
            n => n,
        };
        format!("{h12}:{:02} {suffix}", self.min)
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

pub fn to_utc_date(secs: i64) -> LocalDate {
    let z = secs.div_euclid(86_400) + 719468;
    let rem = secs.rem_euclid(86_400) as u32;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (y + if month <= 2 { 1 } else { 0 }) as i32;
    let day_index = secs.div_euclid(86_400);
    let wday = (day_index + 4).rem_euclid(7) as u32;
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

pub fn iso_to_epoch_secs(stamp: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| {
        let s = stamp.get(range)?;
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<i64>().ok()
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, min) = (num(11..13)?, num(14..16)?);
    let sec = num(17..19).unwrap_or(0);
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let tail = stamp.get(16..).unwrap_or("");
    let offset = match tail.rfind(['+', '-']) {
        Some(at) => {
            let sign = if tail[at..].starts_with('-') { -1 } else { 1 };
            let zone = &tail[at + 1..];
            let hours_s = zone.get(0..2)?;
            if !hours_s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let hours = hours_s.parse::<i64>().ok()?;
            let mins = zone
                .get(3..5)
                .or_else(|| zone.get(2..4))
                .filter(|m| m.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|m| m.parse::<i64>().ok())
                .unwrap_or(0);
            if !(0..=23).contains(&hours) || !(0..=59).contains(&mins) {
                return None;
            }
            sign * (hours * 3600 + mins * 60)
        }
        None => 0,
    };
    let days = civil_to_days(year as i32, month as u32, day as u32);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_stamps_with_and_without_an_offset_land_on_the_same_instant() {
        let utc = iso_to_epoch_secs("2026-11-18T12:21:00.000Z").expect("utc");
        assert_eq!(to_utc_date(utc).iso_day(), "2026-11-18");
        assert_eq!(to_utc_date(utc).clock_24h(), "12:21");
        assert_eq!(
            iso_to_epoch_secs("2026-11-18T12:21:00.123000+00:00"),
            Some(utc)
        );
        assert_eq!(iso_to_epoch_secs("2026-11-18T06:21:00-06:00"), Some(utc));
        assert_eq!(iso_to_epoch_secs("2026-11-18T17:51:00+05:30"), Some(utc));
        assert_eq!(iso_to_epoch_secs("yesterday"), None);
    }

    #[test]
    fn a_zone_shift_moves_the_clock_and_the_day() {
        let utc = iso_to_epoch_secs("2026-11-14T00:18:00.000Z").expect("utc");
        let there = to_utc_date(utc);
        assert_eq!(there.clock_12h(), "12:18 AM");
        assert_eq!(there.iso_day(), "2026-11-14");
        let central = to_utc_date(utc - 6 * 3600);
        assert_eq!(central.clock_12h(), "6:18 PM");
        assert_eq!(central.clock_24h(), "18:18");
        assert_eq!(central.iso_day(), "2026-11-13");
        assert_eq!(central.wday, 5);
    }
}
