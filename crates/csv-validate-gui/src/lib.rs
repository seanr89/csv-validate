//! Core (UI-independent) logic for the `csv-validate` desktop GUI client.
//!
//! Re-exports the canonical domain models from [`csv_validate_core::models`] and provides
//! the in-process validation engine, inspector filtering, and CSV/JSON export helpers.

pub use csv_validate_core::models as model;

pub mod changelog;
pub mod engine;
pub mod export;
pub mod history;
pub mod inspector;
pub mod settings;
pub mod spec_editor;
pub mod storage;

/// Embedded 256×256 RGBA PNG application icon used for native window and dock chrome.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon-256.png");

/// Decode the embedded application icon into [`eframe::egui::IconData`].
pub fn load_app_icon() -> Result<eframe::egui::IconData, String> {
    eframe::icon_data::from_png_bytes(APP_ICON_PNG)
        .map_err(|err| format!("failed to decode embedded application icon: {err}"))
}

/// Format a byte count for display (e.g. `1.5 MB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Format an integer with thousands separators (e.g. `12,345`).
pub fn format_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Format a delimiter string into a human-friendly badge label.
pub fn format_delimiter_badge(delimiter: &str) -> String {
    match delimiter {
        "\t" => "TAB".into(),
        " " => "SPACE".into(),
        "|" => "| (Pipe)".into(),
        "," => ", (Comma)".into(),
        ";" => "; (Semicolon)".into(),
        other => other.to_string(),
    }
}

/// Format a millisecond duration cleanly for display (`ms`, `s`, or `m s`).
pub fn format_duration_ms(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", ms as f64 / 1_000.0)
    } else {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) as f64 / 1_000.0;
        format!("{mins}m {secs:.1}s")
    }
}

/// Guess the specification for a file by matching its stem against spec names
/// (e.g. `transactions_2025.csv` -> `transactions`). Longest match wins.
pub fn guess_spec<'a>(
    file_name: &str,
    specs: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let stem = std::path::Path::new(file_name)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    specs
        .into_iter()
        .filter(|spec| {
            let spec = spec.to_lowercase();
            !spec.is_empty() && (stem == spec || stem.starts_with(&spec) || stem.contains(&spec))
        })
        .max_by_key(|spec| spec.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn formats_counts() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(1234567), "1,234,567");
    }

    #[test]
    fn guesses_spec_from_file_name() {
        let specs = ["account", "transactions", "card", "customer"];
        assert_eq!(guess_spec("account.csv", specs), Some("account"));
        assert_eq!(
            guess_spec("Transactions_2025-01.csv", specs),
            Some("transactions")
        );
        assert_eq!(
            guess_spec("/x/y/customer_cards.txt", specs),
            Some("customer")
        );
        assert_eq!(guess_spec("random.csv", specs), None);
    }

    #[test]
    fn loads_embedded_app_icon() {
        let icon = load_app_icon().expect("embedded icon should decode");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        // Outer corners should be transparent per macOS HIG safe-area padding.
        assert_eq!(icon.rgba[3], 0);
        // Center pixel should be opaque.
        let center_alpha = icon.rgba[((128 * 256 + 128) * 4) + 3];
        assert_eq!(center_alpha, 255);
    }

    #[test]
    fn guess_spec_tie_breaks_by_longest_match_and_ignores_empty_specs() {
        let specs = ["account", "account_summary", ""];
        assert_eq!(
            guess_spec("account_summary_2025.csv", specs),
            Some("account_summary")
        );
        assert_eq!(guess_spec("ACCOUNT.CSV", specs), Some("account"));
        assert_eq!(guess_spec("other.csv", specs), None);
    }

    #[test]
    fn formats_bytes_and_counts_edge_cases() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GB");
        assert_eq!(format_count(1_000_000_000), "1,000,000,000");
    }

    #[test]
    fn formats_delimiter_badges_and_durations() {
        assert_eq!(format_delimiter_badge("\t"), "TAB");
        assert_eq!(format_delimiter_badge(" "), "SPACE");
        assert_eq!(format_delimiter_badge("|"), "| (Pipe)");
        assert_eq!(format_delimiter_badge(","), ", (Comma)");
        assert_eq!(format_delimiter_badge(";"), "; (Semicolon)");
        assert_eq!(format_delimiter_badge("::"), "::");

        assert_eq!(format_duration_ms(0), "0 ms");
        assert_eq!(format_duration_ms(850), "850 ms");
        assert_eq!(format_duration_ms(1250), "1.25 s");
        assert_eq!(format_duration_ms(65_500), "1m 5.5s");
    }
}
