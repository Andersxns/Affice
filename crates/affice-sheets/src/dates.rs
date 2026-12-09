//! Excel date serials (1900 system, including its fictitious 29 February 1900).

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const EPOCH_1899_12_30: i64 = -25569; // days_from_civil(1899, 12, 30)

/// Serial for a date; month and day may overflow (DATE(2024, 14, 35) is valid).
pub fn serial(y: i64, m: i64, d: i64) -> Option<f64> {
    let y = if (0..1900).contains(&y) { y + 1900 } else { y };
    let total_m = y * 12 + (m - 1);
    let (yy, mm) = (total_m.div_euclid(12), total_m.rem_euclid(12) + 1);
    let days = days_from_civil(yy, mm as u32, 1) + d - 1;
    let s = days - EPOCH_1899_12_30;
    // dates before 1 March 1900 are one lower because Excel counts 29 Feb 1900
    let s = if s < 61 { s - 1 } else { s };
    if s < 0 || yy > 9999 {
        return None;
    }
    Some(s as f64)
}

/// (year, month, day) of a serial's integer part.
pub fn ymd(serial: f64) -> (i64, u32, u32) {
    let s = serial.floor() as i64;
    if s == 60 {
        return (1900, 2, 29);
    }
    if s == 0 {
        return (1900, 1, 0);
    }
    let days = if s < 60 { s + 1 } else { s } + EPOCH_1899_12_30;
    civil_from_days(days)
}

/// 0 = Sunday … 6 = Saturday.
pub fn weekday(serial: f64) -> u32 {
    let s = serial.floor() as i64;
    // serial 1 (1900-01-01) was a Sunday in Excel's calendar
    ((s + 6).rem_euclid(7)) as u32
}

pub fn hms(serial: f64) -> (u32, u32, u32, f64) {
    let frac = serial - serial.floor();
    let total = (frac * 86400.0 * 1000.0).round() / 1000.0;
    let secs = total.floor();
    let h = (secs / 3600.0).floor() as u32;
    let m = ((secs % 3600.0) / 60.0).floor() as u32;
    let s = (secs % 60.0) as u32;
    (h % 24, m, s, total - secs)
}

pub fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
    }
}

/// The current local date and time as a serial.
pub fn now() -> f64 {
    use chrono::{Datelike, Local, Timelike};
    let t = Local::now();
    let d = serial(t.year() as i64, t.month() as i64, t.day() as i64).unwrap_or(0.0);
    d + (t.hour() as f64 * 3600.0 + t.minute() as f64 * 60.0 + t.second() as f64) / 86400.0
}

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serials() {
        assert_eq!(serial(1900, 1, 1), Some(1.0));
        assert_eq!(serial(1900, 3, 1), Some(61.0));
        assert_eq!(serial(2024, 1, 15), Some(45306.0));
        assert_eq!(ymd(45306.0), (2024, 1, 15));
        assert_eq!(ymd(60.0), (1900, 2, 29));
        assert_eq!(ymd(59.0), (1900, 2, 28));
        assert_eq!(weekday(45306.0), 1); // Monday
        assert_eq!(serial(2024, 14, 1), serial(2025, 2, 1));
        assert_eq!(serial(2024, 3, 0), serial(2024, 2, 29));
    }
}
