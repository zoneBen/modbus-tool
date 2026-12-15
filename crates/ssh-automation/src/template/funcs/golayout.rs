//! Conversion of Go reference-time layouts (`2006-01-02 15:04:05`) to output.
//!
//! Instead of translating to strftime and relying on `time`'s parser, the
//! layout is scanned token by token and each token is rendered directly from
//! an `OffsetDateTime`. This keeps padding exactly like Go and avoids
//! unsupported specifier surprises.

use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, Weekday};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const MONTHS_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[derive(Clone, Copy)]
enum Piece {
    Year4,
    Year2,
    Month2,
    Month1,
    MonthName,
    MonthAbbr,
    Day2,
    Day1,
    DaySpace,
    WeekdayName,
    WeekdayAbbr,
    Hour24,
    Hour12,
    Hour12One,
    Minute,
    MinuteOne,
    Second,
    SecondOne,
    Fract(u8),
    AmPmUpper,
    AmPmLower,
    ZoneName,
    OffsetCompact,
    OffsetColon,
    OffsetCompactZ,
    OffsetColonZ,
    OffsetShort,
    OffsetShortZ,
}

/// Longest/most specific tokens first so `2006` wins over `2`, `15` over `1`.
const TOKENS: &[(&str, Piece)] = &[
    ("2006", Piece::Year4),
    ("January", Piece::MonthName),
    ("Monday", Piece::WeekdayName),
    ("Z07:00", Piece::OffsetColonZ),
    ("Z0700", Piece::OffsetCompactZ),
    ("-07:00", Piece::OffsetColon),
    ("-0700", Piece::OffsetCompact),
    (".000000000", Piece::Fract(9)),
    (".000000", Piece::Fract(6)),
    (".000", Piece::Fract(3)),
    (",000000000", Piece::Fract(9)),
    (",000000", Piece::Fract(6)),
    (",000", Piece::Fract(3)),
    ("06", Piece::Year2),
    ("01", Piece::Month2),
    ("02", Piece::Day2),
    ("15", Piece::Hour24),
    ("03", Piece::Hour12),
    ("04", Piece::Minute),
    ("05", Piece::Second),
    ("Jan", Piece::MonthAbbr),
    ("Mon", Piece::WeekdayAbbr),
    ("MST", Piece::ZoneName),
    ("Z07", Piece::OffsetShortZ),
    ("-07", Piece::OffsetShort),
    ("PM", Piece::AmPmUpper),
    ("pm", Piece::AmPmLower),
    ("_2", Piece::DaySpace),
    ("3", Piece::Hour12One),
    ("4", Piece::MinuteOne),
    ("5", Piece::SecondOne),
    ("2", Piece::Day1),
    ("1", Piece::Month1),
];

/// Format `dt` using a Go reference-time layout.
pub(super) fn format_go_layout(dt: OffsetDateTime, layout: &str) -> String {
    let mut out = String::with_capacity(layout.len() + 8);
    let mut i = 0;
    while i < layout.len() {
        let rest = &layout[i..];
        let mut matched = false;
        for (token, piece) in TOKENS {
            if rest.starts_with(token) {
                out.push_str(&render(*piece, dt));
                i += token.len();
                matched = true;
                break;
            }
        }
        if !matched {
            let ch = rest.chars().next().expect("non-empty remainder");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Go's default `time.Now()` string: `2006-01-02 15:04:05`.
pub(super) fn format_default(dt: OffsetDateTime) -> String {
    format_go_layout(dt, "2006-01-02 15:04:05")
}

fn render(piece: Piece, dt: OffsetDateTime) -> String {
    match piece {
        Piece::Year4 => format!("{:04}", dt.year()),
        Piece::Year2 => format!("{:02}", dt.year().rem_euclid(100)),
        Piece::Month2 => format!("{:02}", month_number(dt)),
        Piece::Month1 => month_number(dt).to_string(),
        Piece::MonthName => MONTHS[(month_number(dt) as usize) - 1].to_owned(),
        Piece::MonthAbbr => MONTHS_ABBR[(month_number(dt) as usize) - 1].to_owned(),
        Piece::Day2 => format!("{:02}", dt.day()),
        Piece::Day1 => dt.day().to_string(),
        Piece::DaySpace => format!("{:>2}", dt.day()),
        Piece::WeekdayName => WEEKDAYS[weekday_index(dt.weekday())].to_owned(),
        Piece::WeekdayAbbr => WEEKDAYS[weekday_index(dt.weekday())][..3].to_owned(),
        Piece::Hour24 => format!("{:02}", dt.hour()),
        Piece::Hour12 => format!("{:02}", hour12(dt.hour())),
        Piece::Hour12One => hour12(dt.hour()).to_string(),
        Piece::Minute => format!("{:02}", dt.minute()),
        Piece::MinuteOne => dt.minute().to_string(),
        Piece::Second => format!("{:02}", dt.second()),
        Piece::SecondOne => dt.second().to_string(),
        Piece::Fract(n) => {
            let frac = format!("{:09}", dt.nanosecond());
            frac[..(n as usize).min(9)].to_owned()
        }
        Piece::AmPmUpper => {
            if dt.hour() < 12 {
                "AM".to_owned()
            } else {
                "PM".to_owned()
            }
        }
        Piece::AmPmLower => {
            if dt.hour() < 12 {
                "am".to_owned()
            } else {
                "pm".to_owned()
            }
        }
        Piece::ZoneName => {
            if dt.offset().whole_seconds() == 0 {
                "UTC".to_owned()
            } else {
                offset(dt, OffsetStyle::Compact)
            }
        }
        Piece::OffsetCompact => offset(dt, OffsetStyle::Compact),
        Piece::OffsetColon => offset(dt, OffsetStyle::Colon),
        Piece::OffsetCompactZ => {
            if dt.offset().whole_seconds() == 0 {
                "Z".to_owned()
            } else {
                offset(dt, OffsetStyle::Compact)
            }
        }
        Piece::OffsetColonZ => {
            if dt.offset().whole_seconds() == 0 {
                "Z".to_owned()
            } else {
                offset(dt, OffsetStyle::Colon)
            }
        }
        Piece::OffsetShort => offset(dt, OffsetStyle::Short),
        Piece::OffsetShortZ => {
            if dt.offset().whole_seconds() == 0 {
                "Z".to_owned()
            } else {
                offset(dt, OffsetStyle::Short)
            }
        }
    }
}

enum OffsetStyle {
    Compact,
    Colon,
    Short,
}

fn offset(dt: OffsetDateTime, style: OffsetStyle) -> String {
    let total = dt.offset().whole_seconds();
    let sign = if total < 0 { '-' } else { '+' };
    let total = total.abs();
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    match style {
        OffsetStyle::Compact => format!("{sign}{hours:02}{minutes:02}"),
        OffsetStyle::Colon => format!("{sign}{hours:02}:{minutes:02}"),
        OffsetStyle::Short => format!("{sign}{hours:02}"),
    }
}

fn month_number(dt: OffsetDateTime) -> u8 {
    u8::from(dt.month())
}

fn hour12(hour: u8) -> u8 {
    let h = hour % 12;
    if h == 0 { 12 } else { h }
}

fn weekday_index(day: Weekday) -> usize {
    day.number_days_from_monday() as usize
}

/// Current local time, falling back to UTC when the offset is unavailable.
pub(super) fn now_local() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// RFC3339 (`time.RFC3339`) rendering.
pub(super) fn format_rfc3339(dt: OffsetDateTime) -> String {
    dt.format(&Rfc3339).unwrap_or_else(|_| format_default(dt))
}
