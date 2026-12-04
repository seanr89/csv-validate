use rust_decimal::Decimal;

use crate::date_format::parse_dotnet_datetime_exact;

/// Default date formats used when `formats` is omitted on a `date` column.
pub const DEFAULT_DATE_FORMATS: [&str; 3] = ["yyyy-MM-dd", "MM/dd/yyyy", "dd/MM/yyyy"];
/// Default datetime formats used when `formats` is omitted on a `datetime` column.
pub const DEFAULT_DATETIME_FORMATS: [&str; 3] = [
    "yyyy-MM-dd HH:mm:ss",
    "MM/dd/yyyy HH:mm:ss",
    "dd/MM/yyyy HH:mm:ss",
];

/// All supported column type names (matched case-insensitively).
pub const SUPPORTED_TYPES: [&str; 7] = [
    "int", "string", "bool", "date", "datetime", "double", "decimal",
];

/// Returns `true` if `kind` matches a supported column type name (case-insensitively).
pub fn is_supported_type(kind: &str) -> bool {
    let lower = kind.trim().to_ascii_lowercase();
    SUPPORTED_TYPES.contains(&lower.as_str())
}

/// Abstraction for culture-invariant field type validation.
pub trait TypeValidatorTrait: Send + Sync {
    fn validate_type(&self, value: &str, expected_type: &str, formats: Option<&[String]>) -> bool;
}

/// Culture-invariant validator for primitive, numeric, and date/time column types.
#[derive(Debug, Default, Clone, Copy)]
pub struct TypeValidator;

impl TypeValidator {
    pub fn new() -> Self {
        Self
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
            "string" => true,
            "bool" => self.validate_bool(value),
            "date" => self.validate_date(value, formats),
            "datetime" => self.validate_datetime(value, formats),
            "double" => self.validate_double(value),
            "decimal" => self.validate_decimal(value),
            _ => false,
        }
    }

    pub fn validate_int(&self, value: &str) -> bool {
        let trimmed = value.trim();
        !trimmed.is_empty() && trimmed.parse::<i32>().is_ok()
    }

    pub fn validate_bool(&self, value: &str) -> bool {
        matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "false")
    }

    pub fn validate_date(&self, value: &str, formats: Option<&[String]>) -> bool {
        match formats {
            Some(custom) if !custom.is_empty() => custom
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
            _ => DEFAULT_DATE_FORMATS
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
        }
    }

    pub fn validate_datetime(&self, value: &str, formats: Option<&[String]>) -> bool {
        match formats {
            Some(custom) if !custom.is_empty() => custom
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
            _ => DEFAULT_DATETIME_FORMATS
                .iter()
                .any(|fmt| parse_dotnet_datetime_exact(value, fmt)),
        }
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
}

impl TypeValidatorTrait for TypeValidator {
    fn validate_type(&self, value: &str, expected_type: &str, formats: Option<&[String]>) -> bool {
        TypeValidator::validate_type(self, value, expected_type, formats)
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
        assert!(!v.validate_type("foo", "unknown", None));
    }
}
