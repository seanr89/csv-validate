use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::date_format::{
    is_valid_dotnet_format, parse_dotnet_datetime_exact, parse_dotnet_datetime_value,
};

/// Default date formats used when `formats` is omitted on a `date` column.
pub const DEFAULT_DATE_FORMATS: [&str; 3] = ["yyyy-MM-dd", "MM/dd/yyyy", "dd/MM/yyyy"];
/// Default datetime formats used when `formats` is omitted on a `datetime` column.
pub const DEFAULT_DATETIME_FORMATS: [&str; 3] = [
    "yyyy-MM-dd HH:mm:ss",
    "MM/dd/yyyy HH:mm:ss",
    "dd/MM/yyyy HH:mm:ss",
];

/// All supported column type names (matched case-insensitively).
pub const SUPPORTED_TYPES: [&str; 12] = [
    "int", "i64", "long", "string", "bool", "date", "datetime", "double", "decimal", "uuid",
    "guid", "email",
];

/// Returns `true` if `kind` matches a supported column type name (case-insensitively).
pub fn is_supported_type(kind: &str) -> bool {
    let lower = kind.trim().to_ascii_lowercase();
    SUPPORTED_TYPES.contains(&lower.as_str())
}

/// Abstraction for culture-invariant field type validation.
pub trait TypeValidatorTrait: Send + Sync {
    fn validate_type(&self, value: &str, expected_type: &str, formats: Option<&[String]>) -> bool;

    /// Returns the default date formats used when a `date` column omits `formats`.
    fn default_date_formats(&self) -> Vec<String> {
        DEFAULT_DATE_FORMATS
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    }

    /// Returns the default datetime formats used when a `datetime` column omits `formats`.
    fn default_datetime_formats(&self) -> Vec<String> {
        DEFAULT_DATETIME_FORMATS
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    }
}

/// Culture-invariant validator for primitive, numeric, identifier, email, and date/time column types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeValidator {
    default_date_formats: Vec<String>,
    default_datetime_formats: Vec<String>,
}

impl Default for TypeValidator {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeValidator {
    pub fn new() -> Self {
        Self {
            default_date_formats: DEFAULT_DATE_FORMATS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            default_datetime_formats: DEFAULT_DATETIME_FORMATS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }

    /// Creates a [`TypeValidator`] overriding default `date` and/or `datetime` formats.
    /// When either override is `None` or empty, the built-in default list is preserved.
    pub fn with_default_formats(
        date_formats: Option<Vec<String>>,
        datetime_formats: Option<Vec<String>>,
    ) -> Self {
        let default_date_formats = match date_formats {
            Some(list) if !list.is_empty() => list,
            _ => DEFAULT_DATE_FORMATS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        };
        let default_datetime_formats = match datetime_formats {
            Some(list) if !list.is_empty() => list,
            _ => DEFAULT_DATETIME_FORMATS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        };
        Self {
            default_date_formats,
            default_datetime_formats,
        }
    }

    /// Validates all supplied default `date` and `datetime` format strings with
    /// [`is_valid_dotnet_format`] before constructing the [`TypeValidator`].
    pub fn try_with_default_formats(
        date_formats: Option<Vec<String>>,
        datetime_formats: Option<Vec<String>>,
    ) -> Result<Self, String> {
        if let Some(ref fmts) = date_formats {
            for fmt in fmts {
                if fmt.trim().is_empty() || !is_valid_dotnet_format(fmt) {
                    return Err(format!("Invalid default date format '{fmt}'."));
                }
            }
        }
        if let Some(ref fmts) = datetime_formats {
            for fmt in fmts {
                if fmt.trim().is_empty() || !is_valid_dotnet_format(fmt) {
                    return Err(format!("Invalid default datetime format '{fmt}'."));
                }
            }
        }
        Ok(Self::with_default_formats(date_formats, datetime_formats))
    }

    /// Returns the active default date formats for this validator.
    pub fn default_date_formats(&self) -> &[String] {
        &self.default_date_formats
    }

    /// Returns the active default datetime formats for this validator.
    pub fn default_datetime_formats(&self) -> &[String] {
        &self.default_datetime_formats
    }

    /// Validates `value` against `expected_type` (case-insensitive).
    /// Returns `false` if `expected_type` is empty/whitespace or unknown.
    pub fn validate_type(
        &self,
        value: &str,
        expected_type: &str,
        formats: Option<&[String]>,
    ) -> bool {
        if expected_type.trim().is_empty() {
            return false;
        }

        match expected_type.to_ascii_lowercase().as_str() {
            "int" => self.validate_int(value),
            "i64" | "long" => self.validate_i64(value),
            "string" => true,
            "bool" => self.validate_bool(value),
            "date" => self.validate_date(value, formats),
            "datetime" => self.validate_datetime(value, formats),
            "double" => self.validate_double(value),
            "decimal" => self.validate_decimal(value),
            "uuid" | "guid" => self.validate_uuid(value),
            "email" => self.validate_email(value),
            _ => false,
        }
    }

    pub fn validate_int(&self, value: &str) -> bool {
        let trimmed = value.trim();
        !trimmed.is_empty() && trimmed.parse::<i32>().is_ok()
    }

    pub fn validate_i64(&self, value: &str) -> bool {
        let trimmed = value.trim();
        !trimmed.is_empty() && trimmed.parse::<i64>().is_ok()
    }

    pub fn validate_bool(&self, value: &str) -> bool {
        matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "false")
    }

    pub fn validate_date(&self, value: &str, formats: Option<&[String]>) -> bool {
        match formats {
            Some(custom) if !custom.is_empty() => custom
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
            _ => self
                .default_date_formats
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
        }
    }

    pub fn validate_datetime(&self, value: &str, formats: Option<&[String]>) -> bool {
        match formats {
            Some(custom) if !custom.is_empty() => custom
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
            _ => self
                .default_datetime_formats
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
        }
    }

    /// Parses `value` into a [`NaiveDate`] using `formats`, falling back to this
    /// validator's `default_date_formats` when `formats` is `None` or empty.
    pub fn parse_date_with_formats(
        &self,
        value: &str,
        formats: Option<&[String]>,
    ) -> Option<NaiveDate> {
        let list = match formats {
            Some(custom) if !custom.is_empty() => custom,
            _ => self.default_date_formats.as_slice(),
        };
        list.iter()
            .find_map(|fmt| parse_dotnet_datetime_value(value, fmt).map(|dt| dt.date()))
    }

    /// Parses `value` into a [`NaiveDateTime`] using `formats`, falling back to this
    /// validator's `default_datetime_formats` when `formats` is `None` or empty.
    pub fn parse_datetime_with_formats(
        &self,
        value: &str,
        formats: Option<&[String]>,
    ) -> Option<NaiveDateTime> {
        let list = match formats {
            Some(custom) if !custom.is_empty() => custom,
            _ => self.default_datetime_formats.as_slice(),
        };
        list.iter()
            .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
    }

    pub fn validate_double(&self, value: &str) -> bool {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.contains(',') || trimmed.contains('_') {
            return false;
        }
        match trimmed.parse::<f64>() {
            Ok(v) if v.is_finite() => true,
            Ok(_) => {
                // Match .NET double.TryParse special values rather than Rust's "inf" shorthand
                trimmed.eq_ignore_ascii_case("NaN")
                    || trimmed.eq_ignore_ascii_case("Infinity")
                    || trimmed.eq_ignore_ascii_case("+Infinity")
                    || trimmed.eq_ignore_ascii_case("-Infinity")
            }
            Err(_) => false,
        }
    }

    pub fn validate_decimal(&self, value: &str) -> bool {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.contains(',') || trimmed.contains('_') {
            return false;
        }
        Decimal::from_str_exact(trimmed).is_ok()
    }

    pub fn validate_uuid(&self, value: &str) -> bool {
        let trimmed = value.trim();
        !trimmed.is_empty() && Uuid::parse_str(trimmed).is_ok()
    }

    pub fn validate_email(&self, value: &str) -> bool {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.len() > 254 {
            return false;
        }
        if trimmed.bytes().any(|b| b.is_ascii_whitespace()) {
            return false;
        }

        let mut parts = trimmed.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };

        if local.is_empty() || local.len() > 64 {
            return false;
        }
        if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
            return false;
        }
        if !local.bytes().all(is_valid_email_local_byte) {
            return false;
        }

        if !domain.contains('.') {
            return false;
        }
        let labels: Vec<&str> = domain.split('.').collect();
        for label in &labels {
            if label.is_empty() || label.len() > 63 {
                return false;
            }
            let bytes = label.as_bytes();
            if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric()
            {
                return false;
            }
            if !bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
            {
                return false;
            }
        }

        let tld = labels[labels.len() - 1];
        let valid_alpha_tld = tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic());
        let valid_punycode_tld = tld.len() >= 6
            && tld[..4].eq_ignore_ascii_case("xn--")
            && tld[4..].bytes().all(|b| b.is_ascii_alphanumeric());

        valid_alpha_tld || valid_punycode_tld
    }
}

fn is_valid_email_local_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'.' | b'!'
                | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'/'
                | b'='
                | b'?'
                | b'^'
                | b'_'
                | b'`'
                | b'{'
                | b'|'
                | b'}'
                | b'~'
                | b'-'
        )
}

impl TypeValidatorTrait for TypeValidator {
    fn validate_type(&self, value: &str, expected_type: &str, formats: Option<&[String]>) -> bool {
        TypeValidator::validate_type(self, value, expected_type, formats)
    }

    fn default_date_formats(&self) -> Vec<String> {
        self.default_date_formats.clone()
    }

    fn default_datetime_formats(&self) -> Vec<String> {
        self.default_datetime_formats.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_type_returns_false_when_expected_type_is_empty_or_whitespace() {
        let v = TypeValidator::new();
        assert!(!v.validate_type("123", "", None));
        assert!(!v.validate_type("123", "   ", None));
    }

    #[test]
    fn validate_int_works() {
        let v = TypeValidator::new();
        assert!(v.validate_int("123"));
        assert!(v.validate_int("-42"));
        assert!(v.validate_int(" 123 "));
        assert!(!v.validate_int("abc"));
        assert!(!v.validate_int("12.34"));
        assert!(!v.validate_int("1,000"));
        assert!(!v.validate_int("999999999999999"));
    }

    #[test]
    fn validate_bool_works() {
        let v = TypeValidator::new();
        assert!(v.validate_bool("true"));
        assert!(v.validate_bool("false"));
        assert!(v.validate_bool("TRUE"));
        assert!(v.validate_bool(" False "));
        assert!(!v.validate_bool("notabool"));
        assert!(!v.validate_bool("1"));
    }

    #[test]
    fn validate_datetime_works() {
        let v = TypeValidator::new();
        assert!(v.validate_datetime("2025-05-18", Some(&["yyyy-MM-dd".into()])));
        assert!(v.validate_datetime("18/05/2025", Some(&["dd/MM/yyyy".into()])));
        assert!(!v.validate_datetime("05-18-2025", Some(&["yyyy-MM-dd".into()])));
        assert!(v.validate_datetime("05/18/2025 10:30:00", None));
        assert!(!v.validate_datetime("2025-05-18", None));
    }

    #[test]
    fn validate_date_works() {
        let v = TypeValidator::new();
        assert!(v.validate_date("2025-05-18", None));
        assert!(v.validate_date("05/18/2025", None));
        assert!(v.validate_date("18/05/2025", None));
        assert!(!v.validate_date("2025-05-18 10:30:00", None));
        assert!(v.validate_date("18/05/2025", Some(&["dd/MM/yyyy".into()])));
        assert!(!v.validate_date("2025-05-18", Some(&["dd/MM/yyyy".into()])));
    }

    #[test]
    fn validate_double_and_decimal_culture_invariant() {
        let v = TypeValidator::new();
        assert!(v.validate_decimal("1234.56"));
        assert!(v.validate_decimal("65.25"));
        assert!(v.validate_decimal("-100.00"));
        assert!(v.validate_double("1.5"));
        assert!(v.validate_double("1.5e2"));
        assert!(!v.validate_decimal("1,5"));
        assert!(!v.validate_double("1,5"));
        assert!(!v.validate_decimal("1.234,56"));
        assert!(!v.validate_decimal("notadecimal"));
        assert!(!v.validate_double("notadouble"));
        assert!(!v.validate_double("inf"));
    }

    #[test]
    fn validate_type_dispatches_all_supported_types() {
        let v = TypeValidator::new();
        assert!(v.validate_type("123", "int", None));
        assert!(!v.validate_type("abc", "int", None));
        assert!(v.validate_type("true", "bool", None));
        assert!(!v.validate_type("nope", "bool", None));
        assert!(v.validate_type("2025-05-18", "datetime", Some(&["yyyy-MM-dd".into()])));
        assert!(!v.validate_type("notadate", "datetime", Some(&["yyyy-MM-dd".into()])));
        assert!(v.validate_type("2025-05-18", "date", None));
        assert!(!v.validate_type("2025-05-18 10:30:00", "date", None));
        assert!(!v.validate_type("notadate", "date", None));
        assert!(v.validate_type("123.45", "double", None));
        assert!(!v.validate_type("notadouble", "double", None));
        assert!(v.validate_type("123.45", "decimal", None));
        assert!(!v.validate_type("notadecimal", "decimal", None));
        assert!(v.validate_type("any string", "string", None));
        assert!(v.validate_type("9223372036854775807", "i64", None));
        assert!(v.validate_type("-9223372036854775808", "long", None));
        assert!(v.validate_type("550e8400-e29b-41d4-a716-446655440000", "uuid", None));
        assert!(v.validate_type("550E8400E29B41D4A716446655440000", "guid", None));
        assert!(v.validate_type("user.name+tag@sub.example.com", "email", None));
        assert!(!v.validate_type("foo", "unknown", None));
    }

    #[test]
    fn validate_i64_uuid_and_email_boundary_cases() {
        let v = TypeValidator::new();

        // i64 / long
        assert!(v.validate_i64("0"));
        assert!(v.validate_i64(" 9223372036854775807 "));
        assert!(v.validate_i64("-9223372036854775808"));
        assert!(!v.validate_i64("9223372036854775808"));
        assert!(!v.validate_i64("12.34"));
        assert!(!v.validate_i64("1,000"));
        assert!(!v.validate_i64(""));

        // uuid / guid
        assert!(v.validate_uuid("550e8400-e29b-41d4-a716-446655440000"));
        assert!(v.validate_uuid(" {550e8400-e29b-41d4-a716-446655440000} "));
        assert!(v.validate_uuid("urn:uuid:550e8400-e29b-41d4-a716-446655440000"));
        assert!(!v.validate_uuid("not-a-uuid"));
        assert!(!v.validate_uuid("550e8400-e29b-41d4-a716-44665544000z"));
        assert!(!v.validate_uuid(""));

        // email
        assert!(v.validate_email("alice@example.com"));
        assert!(v.validate_email(" alice+tag@sub-domain.example.co.uk "));
        assert!(v.validate_email("user@domain.xn--p1ai"));
        assert!(!v.validate_email(""));
        assert!(!v.validate_email("missing-at.example.com"));
        assert!(!v.validate_email("a@@example.com"));
        assert!(!v.validate_email(".leading@example.com"));
        assert!(!v.validate_email("trailing.@example.com"));
        assert!(!v.validate_email("double..dot@example.com"));
        assert!(!v.validate_email("alice@localhost"));
        assert!(!v.validate_email("alice@-bad.com"));
        assert!(!v.validate_email("alice@bad-.com"));
        assert!(!v.validate_email("alice@example.c"));
        assert!(!v.validate_email("alice bob@example.com"));
        let long_local = format!("{}@example.com", "a".repeat(65));
        assert!(!v.validate_email(&long_local));
    }

    #[test]
    fn custom_default_formats_override_and_validate() {
        let tv = TypeValidator::try_with_default_formats(
            Some(vec!["yyyyMMdd".into()]),
            Some(vec!["yyyyMMdd'T'HHmmss".into()]),
        )
        .unwrap();
        assert_eq!(tv.default_date_formats(), &["yyyyMMdd".to_string()]);
        assert_eq!(
            tv.default_datetime_formats(),
            &["yyyyMMdd'T'HHmmss".to_string()]
        );
        assert!(tv.validate_date("20250518", None));
        assert!(!tv.validate_date("2025-05-18", None));
        // Column-level formats still take precedence over custom defaults
        assert!(tv.validate_date("2025-05-18", Some(&["yyyy-MM-dd".into()])));
        assert!(tv.validate_datetime("20250518T102030", None));
        assert!(!tv.validate_datetime("2025-05-18 10:20:30", None));

        // Empty override falls back to built-in defaults
        let fallback = TypeValidator::with_default_formats(Some(vec![]), None);
        assert_eq!(fallback.default_date_formats(), DEFAULT_DATE_FORMATS);

        // Invalid format string rejected
        assert!(
            TypeValidator::try_with_default_formats(Some(vec!["yyyyy-MM-dd".into()]), None)
                .is_err()
        );
        assert!(TypeValidator::try_with_default_formats(None, Some(vec!["".into()])).is_err());
    }
}
