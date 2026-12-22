//! Deterministic document dates.
//!
//! A guide may pin its date in frontmatter or `config.json`. When it does not,
//! the engine uses a fixed date instead of the wall clock so the same inputs
//! always produce the same PDF.

/// Date used when neither frontmatter nor config pins one.
pub const DEFAULT_DATE: &str = "2026-10-26";

/// Parse a strict ISO `YYYY-MM-DD` date.
pub fn parse(value: &str) -> Result<(i32, u8, u8), String> {
    let value = value.trim();
    let mut parts = value.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(format!("date {value:?} must be YYYY-MM-DD"));
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return Err(format!("date {value:?} must be YYYY-MM-DD"));
    }
    let year = year
        .parse::<i32>()
        .map_err(|_| format!("date {value:?} has an invalid year"))?;
    let month = month
        .parse::<u8>()
        .map_err(|_| format!("date {value:?} has an invalid month"))?;
    let day = day
        .parse::<u8>()
        .map_err(|_| format!("date {value:?} has an invalid day"))?;
    if !(1..=12).contains(&month) {
        return Err(format!("date {value:?} has month {month}, expected 1-12"));
    }
    let maximum = days_in_month(year, month);
    if day == 0 || day > maximum {
        return Err(format!(
            "date {value:?} has day {day}, expected 1-{maximum} for {year:04}-{month:02}"
        ));
    }
    Ok((year, month, day))
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_valid_iso_date() {
        assert_eq!(parse("2026-10-26"), Ok((2026, 10, 26)));
        assert_eq!(parse(" 2024-02-29 "), Ok((2024, 2, 29)));
    }

    #[test]
    fn rejects_malformed_or_impossible_dates() {
        for value in [
            "",
            "26.10.2026",
            "2026-1-2",
            "2026-13-01",
            "2026-02-30",
            "2023-02-29",
            "2026-00-10",
            "2026-10-00",
        ] {
            assert!(parse(value).is_err(), "{value} must be rejected");
        }
    }

    #[test]
    fn the_fallback_date_is_valid_and_fixed() {
        assert_eq!(parse(DEFAULT_DATE), Ok((2026, 10, 26)));
    }
}
