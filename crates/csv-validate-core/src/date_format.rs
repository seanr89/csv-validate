use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

const FULL_MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

const ABBR_MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AmPm {
    Am,
    Pm,
}

#[derive(Debug, Default)]
struct ParsedParts {
    year: Option<i32>,
    month: Option<u32>,
    day: Option<u32>,
    hour_24: Option<u32>,
    hour_12: Option<u32>,
    am_pm: Option<AmPm>,
    minute: Option<u32>,
    second: Option<u32>,
    nanosecond: Option<u32>,
}

/// Validates whether `format` is syntactically valid for [`parse_dotnet_datetime_exact`].
///
/// Rejects empty/whitespace-only strings, unterminated quoted literals, trailing
/// unescaped backslashes, unsupported specifier repetition counts, and literal-only
/// format strings containing no date/time specifier tokens.
pub fn is_valid_dotnet_format(format: &str) -> bool {
    if format.trim().is_empty() {
        return false;
    }

    let fmt_chars: Vec<char> = format.chars().collect();
    let mut fi = 0;
    let mut has_token = false;

    while fi < fmt_chars.len() {
        let ch = fmt_chars[fi];

        match ch {
            '\'' | '"' => {
                let quote = ch;
                fi += 1;
                let mut closed = false;
                while fi < fmt_chars.len() {
                    let c = fmt_chars[fi];
                    fi += 1;
                    if c == quote {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return false;
                }
            }
            '\\' => {
                fi += 1;
                if fi >= fmt_chars.len() {
                    return false;
                }
                fi += 1;
            }
            'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's' | 'f' | 'F' | 't' | 'z' => {
                let start = fi;
                while fi < fmt_chars.len() && fmt_chars[fi] == ch {
                    fi += 1;
                }
                let count = fi - start;
                let valid_count = match ch {
                    'y' => matches!(count, 1 | 2 | 4),
                    'M' => (1..=4).contains(&count),
                    'd' | 'H' | 'h' | 'm' | 's' | 't' => (1..=2).contains(&count),
                    'f' | 'F' => (1..=7).contains(&count),
                    'z' => (1..=3).contains(&count),
                    _ => false,
                };
                if !valid_count {
                    return false;
                }
                has_token = true;
            }
            'K' => {
                fi += 1;
                has_token = true;
            }
            _ => {
                fi += 1;
            }
        }
    }

    has_token
}

/// Parses `value` strictly against a .NET custom date/time `format` string using
/// `CultureInfo.InvariantCulture` and `DateTimeStyles.None` semantics.
///
/// Missing date components default to `2000-01-01` and missing time components default
/// to `00:00:00.0000000`, matching `DateTime.TryParseExact`.
pub fn parse_dotnet_datetime_exact(value: &str, format: &str) -> bool {
    parse_dotnet_datetime_value(value, format).is_some()
}

/// Parses `value` strictly against a .NET custom date/time `format` string and returns
/// the resulting [`NaiveDateTime`] on success, or `None` if parsing fails.
///
/// Missing date components default to `2000-01-01` and missing time components default
/// to `00:00:00.0000000`, matching `DateTime.TryParseExact`.
pub fn parse_dotnet_datetime_value(value: &str, format: &str) -> Option<NaiveDateTime> {
    if format.is_empty() {
        return None;
    }

    let fmt_chars: Vec<char> = format.chars().collect();
    let mut fi = 0;
    let mut rest = value;
    let mut parts = ParsedParts::default();

    while fi < fmt_chars.len() {
        let ch = fmt_chars[fi];

        match ch {
            // Quoted literal: '...' or "..."
            '\'' | '"' => {
                let quote = ch;
                fi += 1;
                let mut closed = false;
                while fi < fmt_chars.len() {
                    let c = fmt_chars[fi];
                    fi += 1;
                    if c == quote {
                        closed = true;
                        break;
                    }
                    rest = rest.strip_prefix(c)?;
                }
                if !closed {
                    return None;
                }
            }
            // Escaped literal: \c
            '\\' => {
                fi += 1;
                if fi >= fmt_chars.len() {
                    return None;
                }
                let literal = fmt_chars[fi];
                fi += 1;
                rest = rest.strip_prefix(literal)?;
            }
            // Format specifiers (grouped by repeated identical token char)
            'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's' | 'f' | 'F' | 't' | 'z' => {
                let start = fi;
                while fi < fmt_chars.len() && fmt_chars[fi] == ch {
                    fi += 1;
                }
                let count = fi - start;
                if !consume_token(ch, count, &mut rest, &mut parts) {
                    return None;
                }
            }
            'K' => {
                fi += 1;
                if !consume_kind_k(&mut rest) {
                    return None;
                }
            }
            _ => {
                fi += 1;
                rest = rest.strip_prefix(ch)?;
            }
        }
    }

    // DateTimeStyles.None does not allow unconsumed trailing characters.
    if !rest.is_empty() {
        return None;
    }

    let year = parts.year.unwrap_or(2000);
    let month = parts.month.unwrap_or(1);
    let day = parts.day.unwrap_or(1);

    let date = NaiveDate::from_ymd_opt(year, month, day)?;

    let hour = match (parts.hour_24, parts.hour_12, parts.am_pm) {
        (Some(h24), _, Some(AmPm::Am)) => {
            if h24 >= 12 {
                return None;
            }
            h24
        }
        (Some(h24), _, Some(AmPm::Pm)) => {
            if h24 < 12 {
                return None;
            }
            h24
        }
        (Some(h24), _, None) => h24,
        (None, Some(h12), Some(AmPm::Am)) => {
            if h12 == 12 {
                0
            } else {
                h12
            }
        }
        (None, Some(h12), Some(AmPm::Pm)) => {
            if h12 == 12 {
                12
            } else {
                h12 + 12
            }
        }
        (None, Some(h12), None) => {
            if h12 == 12 {
                0
            } else {
                h12
            }
        }
        (None, None, _) => 0,
    };

    let minute = parts.minute.unwrap_or(0);
    let second = parts.second.unwrap_or(0);
    let nanos = parts.nanosecond.unwrap_or(0);

    let time = NaiveTime::from_hms_nano_opt(hour, minute, second, nanos)?;
    Some(NaiveDateTime::new(date, time))
}

fn consume_token(ch: char, count: usize, rest: &mut &str, parts: &mut ParsedParts) -> bool {
    match ch {
        'y' => match count {
            4 => {
                let Some(val) = take_exact_digits(rest, 4) else {
                    return false;
                };
                if val == 0 {
                    return false;
                }
                parts.year = Some(val as i32);
                true
            }
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                // .NET default TwoDigitYearMax is 2029 (1930..=2029) or 2049 depending on runtime;
                // 2000 + val covers 2000..=2099 cleanly for modern CSVs, and matches 2000..2029.
                let year = if val <= 49 {
                    2000 + val as i32
                } else {
                    1900 + val as i32
                };
                parts.year = Some(year);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 4) else {
                    return false;
                };
                if val == 0 {
                    return false;
                }
                parts.year = Some(val as i32);
                true
            }
            _ => false,
        },
        'M' => match count {
            4 => consume_month_name(rest, &FULL_MONTHS, parts),
            3 => consume_month_name(rest, &ABBR_MONTHS, parts),
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if !(1..=12).contains(&val) {
                    return false;
                }
                parts.month = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if !(1..=12).contains(&val) {
                    return false;
                }
                parts.month = Some(val);
                true
            }
            _ => false,
        },
        'd' => match count {
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if !(1..=31).contains(&val) {
                    return false;
                }
                parts.day = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if !(1..=31).contains(&val) {
                    return false;
                }
                parts.day = Some(val);
                true
            }
            _ => false,
        },
        'H' => match count {
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if val > 23 {
                    return false;
                }
                parts.hour_24 = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if val > 23 {
                    return false;
                }
                parts.hour_24 = Some(val);
                true
            }
            _ => false,
        },
        'h' => match count {
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if !(1..=12).contains(&val) {
                    return false;
                }
                parts.hour_12 = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if !(1..=12).contains(&val) {
                    return false;
                }
                parts.hour_12 = Some(val);
                true
            }
            _ => false,
        },
        'm' => match count {
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if val > 59 {
                    return false;
                }
                parts.minute = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if val > 59 {
                    return false;
                }
                parts.minute = Some(val);
                true
            }
            _ => false,
        },
        's' => match count {
            2 => {
                let Some(val) = take_exact_digits(rest, 2) else {
                    return false;
                };
                if val > 59 {
                    return false;
                }
                parts.second = Some(val);
                true
            }
            1 => {
                let Some(val) = take_up_to_digits(rest, 1, 2) else {
                    return false;
                };
                if val > 59 {
                    return false;
                }
                parts.second = Some(val);
                true
            }
            _ => false,
        },
        'f' => {
            if !(1..=7).contains(&count) {
                return false;
            }
            let Some(val) = take_exact_digits(rest, count) else {
                return false;
            };
            parts.nanosecond = Some(scale_fraction_to_nanos(val, count));
            true
        }
        'F' => {
            if !(1..=7).contains(&count) {
                return false;
            }
            let bytes = rest.as_bytes();
            let mut len = 0;
            while len < count && len < bytes.len() && bytes[len].is_ascii_digit() {
                len += 1;
            }
            if len == 0 {
                parts.nanosecond = Some(0);
                return true;
            }
            let Ok(val) = rest[..len].parse::<u32>() else {
                return false;
            };
            *rest = &rest[len..];
            parts.nanosecond = Some(scale_fraction_to_nanos(val, len));
            true
        }
        't' => match count {
            2 => {
                if rest.len() < 2 {
                    return false;
                }
                let (head, tail) = rest.split_at(2);
                if head.eq_ignore_ascii_case("am") {
                    parts.am_pm = Some(AmPm::Am);
                    *rest = tail;
                    true
                } else if head.eq_ignore_ascii_case("pm") {
                    parts.am_pm = Some(AmPm::Pm);
                    *rest = tail;
                    true
                } else {
                    false
                }
            }
            1 => {
                let Some(first) = rest.chars().next() else {
                    return false;
                };
                if first.eq_ignore_ascii_case(&'a') {
                    parts.am_pm = Some(AmPm::Am);
                    *rest = &rest[first.len_utf8()..];
                    true
                } else if first.eq_ignore_ascii_case(&'p') {
                    parts.am_pm = Some(AmPm::Pm);
                    *rest = &rest[first.len_utf8()..];
                    true
                } else {
                    false
                }
            }
            _ => false,
        },
        'z' => match count {
            3 => consume_tz_offset_colon(rest),
            2 => consume_tz_hours(rest),
            1 => consume_tz_hours_short(rest),
            _ => false,
        },
        _ => false,
    }
}

fn consume_month_name(rest: &mut &str, names: &[&str; 12], parts: &mut ParsedParts) -> bool {
    let lower = rest.to_ascii_lowercase();
    for (idx, name) in names.iter().enumerate() {
        if lower.starts_with(name) {
            *rest = &rest[name.len()..];
            parts.month = Some((idx + 1) as u32);
            return true;
        }
    }
    false
}

fn consume_kind_k(rest: &mut &str) -> bool {
    if let Some(after) = rest.strip_prefix('Z') {
        *rest = after;
        return true;
    }
    if rest.starts_with('+') || rest.starts_with('-') {
        return consume_tz_offset_colon(rest);
    }
    // DateTimeKind.Unspecified produces empty string for 'K'.
    true
}

fn consume_tz_offset_colon(rest: &mut &str) -> bool {
    if !(rest.starts_with('+') || rest.starts_with('-')) {
        return false;
    }
    let mut temp = &rest[1..];
    let Some(hours) = take_exact_digits(&mut temp, 2) else {
        return false;
    };
    if hours > 14 {
        return false;
    }
    let Some(after_colon) = temp.strip_prefix(':') else {
        return false;
    };
    temp = after_colon;
    let Some(mins) = take_exact_digits(&mut temp, 2) else {
        return false;
    };
    if mins > 59 {
        return false;
    }
    *rest = temp;
    true
}

fn consume_tz_hours(rest: &mut &str) -> bool {
    if !(rest.starts_with('+') || rest.starts_with('-')) {
        return false;
    }
    let mut temp = &rest[1..];
    let Some(hours) = take_exact_digits(&mut temp, 2) else {
        return false;
    };
    if hours > 14 {
        return false;
    }
    *rest = temp;
    true
}

fn consume_tz_hours_short(rest: &mut &str) -> bool {
    if !(rest.starts_with('+') || rest.starts_with('-')) {
        return false;
    }
    let mut temp = &rest[1..];
    let Some(hours) = take_up_to_digits(&mut temp, 1, 2) else {
        return false;
    };
    if hours > 14 {
        return false;
    }
    *rest = temp;
    true
}

fn scale_fraction_to_nanos(val: u32, digits: usize) -> u32 {
    let mut mult = 1_000_000_000u32;
    for _ in 0..digits {
        mult /= 10;
    }
    val.saturating_mul(mult)
}

fn take_exact_digits(rest: &mut &str, count: usize) -> Option<u32> {
    let bytes = rest.as_bytes();
    if bytes.len() < count || !bytes[..count].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let val = rest[..count].parse::<u32>().ok()?;
    *rest = &rest[count..];
    Some(val)
}

fn take_up_to_digits(rest: &mut &str, min: usize, max: usize) -> Option<u32> {
    let bytes = rest.as_bytes();
    let mut len = 0;
    while len < max && len < bytes.len() && bytes[len].is_ascii_digit() {
        len += 1;
    }
    if len < min {
        return None;
    }
    let val = rest[..len].parse::<u32>().ok()?;
    *rest = &rest[len..];
    Some(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_dates_strictly() {
        assert!(parse_dotnet_datetime_exact("2025-05-18", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-5-18", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-05-18 ", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact(" 2025-05-18", "yyyy-MM-dd"));
        assert!(parse_dotnet_datetime_exact("2025-5-8", "yyyy-M-d"));
        assert!(parse_dotnet_datetime_exact("18/05/2025", "dd/MM/yyyy"));
        assert!(parse_dotnet_datetime_exact("05/18/2025", "MM/dd/yyyy"));
    }

    #[test]
    fn validates_calendar_dates_and_leap_years() {
        assert!(parse_dotnet_datetime_exact("2024-02-29", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-02-29", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-04-31", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-13-01", "yyyy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("2025-00-10", "yyyy-MM-dd"));
    }

    #[test]
    fn parses_datetimes_fractions_and_timezones() {
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18 14:30:59",
            "yyyy-MM-dd HH:mm:ss"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59Z",
            "yyyy-MM-ddTHH:mm:ssZ"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59.123Z",
            "yyyy-MM-ddTHH:mm:ss.fffZ"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59.123+02:00",
            "yyyy-MM-ddTHH:mm:ss.fffzzz"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59-05:30",
            "yyyy-MM-ddTHH:mm:ssK"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18 25:00:00",
            "yyyy-MM-dd HH:mm:ss"
        ));
    }

    #[test]
    fn parses_12h_ampm_and_month_names() {
        assert!(parse_dotnet_datetime_exact(
            "18-May-2025 02:30 PM",
            "dd-MMM-yyyy hh:mm tt"
        ));
        assert!(parse_dotnet_datetime_exact(
            "May 18, 2025 12:00 AM",
            "MMMM dd, yyyy hh:mm tt"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "18-May-2025 13:00 PM",
            "dd-MMM-yyyy hh:mm tt"
        ));
    }

    #[test]
    fn handles_quoted_and_escaped_literals() {
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T10:20:30",
            "yyyy-MM-dd'T'HH:mm:ss"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T10:20:30",
            r"yyyy-MM-dd\THH:mm:ss"
        ));
    }

    #[test]
    fn validates_dotnet_format_syntax() {
        for valid in [
            "yyyy-MM-dd",
            "MM/dd/yyyy",
            "dd/MM/yyyy",
            "yyyy-M-d",
            "yyyy-MM-dd HH:mm:ss",
            "yyyy-MM-ddTHH:mm:ss.fffzzz",
            "yyyy-MM-dd'T'HH:mm:ss",
            r"yyyy-MM-dd\THH:mm:ss",
            "yyyy-MM-ddTHH:mm:ssK",
            "dd-MMM-yyyy hh:mm tt",
            "MMMM dd, yyyy",
            "yy",
            "y",
        ] {
            assert!(is_valid_dotnet_format(valid), "expected valid: {valid}");
        }

        for invalid in [
            "",
            "   ",
            "---",
            "bar",
            "123",
            "yyyyy-MM-dd",
            "yyy-MM-dd",
            "ddd-MM-yyyy",
            "MMMMM",
            "HHH:mm",
            "hhh:mm",
            "mmm",
            "sss",
            "ttt",
            "zzzz",
            "yyyy-MM-dd.ffffffff",
            "yyyy-MM-dd.FFFFFFFF",
            "yyyy-'unterminated",
            "yyyy-\"unterminated",
            "yyyy-MM-dd\\",
        ] {
            assert!(
                !is_valid_dotnet_format(invalid),
                "expected invalid: {invalid}"
            );
        }
    }

    #[test]
    fn parses_two_digit_and_single_digit_years() {
        // <= 49 maps to 2000..=2049; >= 50 maps to 1950..=1999.
        // Leap-year checks verify the century mapping: 2000 & 2024 & 1996 are leap years;
        // 1950, 1999, and 2049 are not.
        assert!(parse_dotnet_datetime_exact("24-02-29", "yy-MM-dd"));
        assert!(parse_dotnet_datetime_exact("00-02-29", "yy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("49-02-29", "yy-MM-dd"));
        assert!(parse_dotnet_datetime_exact("49-12-31", "yy-MM-dd"));
        assert!(parse_dotnet_datetime_exact("50-01-01", "yy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("50-02-29", "yy-MM-dd"));
        assert!(parse_dotnet_datetime_exact("96-02-29", "yy-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("99-02-29", "yy-MM-dd"));

        assert!(parse_dotnet_datetime_exact("2025-05-18", "y-MM-dd"));
        assert!(!parse_dotnet_datetime_exact("0-05-18", "y-MM-dd"));
    }

    #[test]
    fn parses_optional_and_strict_fractional_seconds() {
        assert!(parse_dotnet_datetime_exact("12:00:00", "HH:mm:ssFFF"));
        assert!(parse_dotnet_datetime_exact("12:00:00.5", "HH:mm:ss.FFF"));
        assert!(parse_dotnet_datetime_exact(
            "12:00:00.1234567",
            "HH:mm:ss.FFFFFFF"
        ));
        assert!(!parse_dotnet_datetime_exact("12:00:00.12", "HH:mm:ss.fff"));
        assert!(parse_dotnet_datetime_exact("12:00:00.123", "HH:mm:ss.fff"));
    }

    #[test]
    fn parses_short_timezone_offsets_and_unspecified_kind() {
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+02",
            "yyyy-MM-ddTHH:mm:sszz"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59-14",
            "yyyy-MM-ddTHH:mm:sszz"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+15",
            "yyyy-MM-ddTHH:mm:sszz"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+2",
            "yyyy-MM-ddTHH:mm:sszz"
        ));

        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+2",
            "yyyy-MM-ddTHH:mm:ssz"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59-09",
            "yyyy-MM-ddTHH:mm:ssz"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+14",
            "yyyy-MM-ddTHH:mm:ssz"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+15",
            "yyyy-MM-ddTHH:mm:ssz"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18T14:30:5902",
            "yyyy-MM-ddTHH:mm:ssz"
        ));

        // K accepts empty trailing string (DateTimeKind.Unspecified), Z, or ±HH:mm.
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59",
            "yyyy-MM-ddTHH:mm:ssK"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59Z",
            "yyyy-MM-ddTHH:mm:ssK"
        ));
        assert!(parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+05:30",
            "yyyy-MM-ddTHH:mm:ssK"
        ));
        assert!(!parse_dotnet_datetime_exact(
            "2025-05-18T14:30:59+25:00",
            "yyyy-MM-ddTHH:mm:ssK"
        ));
    }

    #[test]
    fn parses_12h_and_24h_ampm_combinations() {
        assert!(parse_dotnet_datetime_exact("12:00 AM", "hh:mm tt"));
        assert!(parse_dotnet_datetime_exact("12:30 PM", "hh:mm tt"));
        assert!(parse_dotnet_datetime_exact("12:00", "hh:mm"));
        assert!(parse_dotnet_datetime_exact("2:30 P", "h:mm t"));
        assert!(parse_dotnet_datetime_exact("2:30 a", "h:mm t"));
        assert!(!parse_dotnet_datetime_exact("00:00 AM", "hh:mm tt"));

        assert!(parse_dotnet_datetime_exact("09:00 AM", "HH:mm tt"));
        assert!(parse_dotnet_datetime_exact("14:00 PM", "HH:mm tt"));
        assert!(!parse_dotnet_datetime_exact("14:00 AM", "HH:mm tt"));
        assert!(!parse_dotnet_datetime_exact("09:00 PM", "HH:mm tt"));
    }
}
