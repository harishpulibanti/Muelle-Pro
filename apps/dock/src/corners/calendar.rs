//! The month shown in the calendar panel.

use chrono::{Datelike, Local, NaiveDate};

pub struct Month {
    /// "November 2026".
    pub title: String,
    /// Weekday of the 1st, Sunday = 0, as the grid's first column is Sunday.
    pub first_column: u32,
    pub days: u32,
    /// Today's date, when this is the current month.
    pub today: Option<u32>,
}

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

pub const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// The month `offset` months from the current one.
pub fn month(offset: i32) -> Month {
    let today = Local::now().date_naive();
    let index = today.year() * 12 + today.month0() as i32 + offset;
    let (year, month0) = (index.div_euclid(12), index.rem_euclid(12) as u32);
    let first = NaiveDate::from_ymd_opt(year, month0 + 1, 1).unwrap_or(today);
    let next = if month0 == 11 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month0 + 2, 1)
    };
    let days = next.map_or(30, |next| (next - first).num_days() as u32);
    Month {
        title: format!("{} {year}", MONTHS[month0 as usize]),
        first_column: first.weekday().num_days_from_sunday(),
        days,
        today: (offset == 0).then_some(today.day()),
    }
}
