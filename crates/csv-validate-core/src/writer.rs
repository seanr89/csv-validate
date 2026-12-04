use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Serializer;
use serde_json::ser::PrettyFormatter;
use thiserror::Error;

use crate::models::{LineResult, RecordResult};

/// Errors produced by [`FileWriter`].
#[derive(Debug, Error)]
pub enum WriterError {
    #[error("I/O error writing '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("CSV serialization error: {0}")]
    Csv(#[from] csv::Error),
    #[error("Invalid delimiter '{0}': expected a non-empty single-byte delimiter")]
    InvalidDelimiter(String),
}

/// Service responsible for writing validation results to CSV and JSON files.
#[derive(Debug, Clone)]
pub struct FileWriter {
    pub default_output_directory: PathBuf,
}

impl Default for FileWriter {
    fn default() -> Self {
        Self {
            default_output_directory: PathBuf::from("../files/outputs"),
        }
    }
}

/// Serializable CSV row matching .NET `RecordResult` PascalCase property headers.
#[derive(Serialize)]
struct CsvRecordRow<'a> {
    #[serde(rename = "LineCount")]
    line_count: u64,
    #[serde(rename = "FieldIndex")]
    field_index: Option<i32>,
    #[serde(rename = "FieldName")]
    field_name: Option<&'a str>,
    #[serde(rename = "Key")]
    key: &'a str,
    #[serde(rename = "Valid")]
    valid: bool,
    #[serde(rename = "ErrorMessage")]
    error_message: Option<&'a str>,
}

impl FileWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_default_output_directory(dir: impl Into<PathBuf>) -> Self {
        Self {
            default_output_directory: dir.into(),
        }
    }

    /// Writes `RecordResult` rows to CSV with PascalCase column headers (`LineCount`,
    /// `FieldIndex`, `FieldName`, `Key`, `Valid`, `ErrorMessage`), matching `CsvHelper` output.
    /// Appends without header if the destination file already exists and is non-empty.
    pub fn try_write_or_append_records(
        &self,
        data: &[RecordResult],
        file_name: &str,
        output_directory: Option<&Path>,
        delimiter: &str,
    ) -> Result<PathBuf, WriterError> {
        let rows: Vec<CsvRecordRow<'_>> = data
            .iter()
            .map(|r| CsvRecordRow {
                line_count: r.line_count,
                field_index: r.field_index,
                field_name: r.field_name.as_deref(),
                key: &r.key,
                valid: r.valid,
                error_message: r.error_message.as_deref(),
            })
            .collect();
        self.try_write_or_append_to_file(&rows, file_name, output_directory, delimiter)
    }

    /// Writes any serializable records to CSV, creating with header if missing/empty
    /// or appending without header otherwise.
    pub fn try_write_or_append_to_file<T: Serialize>(
        &self,
        data: &[T],
        file_name: &str,
        output_directory: Option<&Path>,
        delimiter: &str,
    ) -> Result<PathBuf, WriterError> {
        let dir = output_directory.unwrap_or(&self.default_output_directory);
        ensure_dir(dir)?;
        let full_path = dir.join(file_name);
        let exists_and_non_empty = fs::metadata(&full_path).is_ok_and(|m| m.len() > 0);
        if exists_and_non_empty {
            self.append_to_file(data, file_name, delimiter, Some(dir))
        } else {
            self.write_to_file(data, file_name, true, delimiter, Some(dir))
        }
    }

    /// Creates or overwrites a CSV file with `data`.
    pub fn write_to_file<T: Serialize>(
        &self,
        data: &[T],
        file_name: &str,
        write_header: bool,
        delimiter: &str,
        output_directory: Option<&Path>,
    ) -> Result<PathBuf, WriterError> {
        self.write_records_internal(
            data,
            file_name,
            false,
            write_header,
            delimiter,
            output_directory,
        )
    }

    /// Appends `data` to an existing CSV file without writing headers.
    pub fn append_to_file<T: Serialize>(
        &self,
        data: &[T],
        file_name: &str,
        delimiter: &str,
        output_directory: Option<&Path>,
    ) -> Result<PathBuf, WriterError> {
        self.write_records_internal(data, file_name, true, false, delimiter, output_directory)
    }

    /// Serializes `results` as 4-space indented JSON to `{output_dir}/{stem}.json`,
    /// preserving the full `LineResult` list (including the header line entry).
    pub fn write_to_json(
        &self,
        file_path: &str,
        results: &[LineResult],
        output_directory: Option<&Path>,
    ) -> Result<PathBuf, WriterError> {
        let dir = output_directory.unwrap_or(&self.default_output_directory);
        ensure_dir(dir)?;

        let normalized = file_path.replace('\\', "/");
        let source_name = Path::new(&normalized)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("results");
        let mut out_path = dir.join(source_name);
        out_path.set_extension("json");

        let mut buf = Vec::new();
        let formatter = PrettyFormatter::with_indent(b"    ");
        let mut serializer = Serializer::with_formatter(&mut buf, formatter);
        results.serialize(&mut serializer)?;
        buf.push(b'\n');

        let mut file = File::create(&out_path).map_err(|source| WriterError::Io {
            path: out_path.clone(),
            source,
        })?;
        file.write_all(&buf).map_err(|source| WriterError::Io {
            path: out_path.clone(),
            source,
        })?;

        Ok(out_path)
    }

    fn write_records_internal<T: Serialize>(
        &self,
        data: &[T],
        file_name: &str,
        append: bool,
        write_header: bool,
        delimiter: &str,
        output_directory: Option<&Path>,
    ) -> Result<PathBuf, WriterError> {
        let delim_bytes = delimiter.as_bytes();
        if delim_bytes.len() != 1 {
            return Err(WriterError::InvalidDelimiter(delimiter.to_string()));
        }
        let delim_byte = delim_bytes[0];

        let dir = output_directory.unwrap_or(&self.default_output_directory);
        ensure_dir(dir)?;
        let full_path = dir.join(file_name);

        let file = if append {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&full_path)
        } else {
            File::create(&full_path)
        }
        .map_err(|source| WriterError::Io {
            path: full_path.clone(),
            source,
        })?;

        let mut writer = csv::WriterBuilder::new()
            .delimiter(delim_byte)
            .has_headers(write_header)
            .from_writer(file);

        for item in data {
            writer.serialize(item)?;
        }
        writer.flush().map_err(|source| WriterError::Io {
            path: full_path.clone(),
            source,
        })?;

        Ok(full_path)
    }
}

fn ensure_dir(dir: &Path) -> Result<(), WriterError> {
    if !dir.exists() {
        fs::create_dir_all(dir).map_err(|source| WriterError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    } else if !dir.is_dir() {
        return Err(WriterError::Io {
            path: dir.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotADirectory,
                "Path exists and is not a directory",
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_write_or_append_writes_header_once() {
        let root = tempfile::tempdir().unwrap();
        let out_dir = root.path().join("files/outputs");
        let writer = FileWriter::with_default_output_directory(&out_dir);

        writer
            .try_write_or_append_records(
                &[RecordResult::line(1, "A", false, Some("first".into()))],
                "results.csv",
                None,
                "|",
            )
            .unwrap();
        writer
            .try_write_or_append_records(
                &[RecordResult::line(2, "B", false, Some("second".into()))],
                "results.csv",
                None,
                "|",
            )
            .unwrap();

        let text = fs::read_to_string(out_dir.join("results.csv")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("LineCount|"));
        assert!(lines[1].contains("first"));
        assert!(lines[2].contains("second"));
    }

    #[test]
    fn try_write_or_append_writes_header_when_existing_file_is_empty() {
        let root = tempfile::tempdir().unwrap();
        let out_dir = root.path().join("outputs");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("results.csv"), "").unwrap();

        let writer = FileWriter::new();
        writer
            .try_write_or_append_records(
                &[RecordResult::line(1, "A", false, Some("first".into()))],
                "results.csv",
                Some(&out_dir),
                "|",
            )
            .unwrap();

        let text = fs::read_to_string(out_dir.join("results.csv")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("LineCount"));
        assert!(lines[1].contains("first"));
    }

    #[test]
    fn write_to_json_handles_missing_dir_and_windows_paths() {
        let root = tempfile::tempdir().unwrap();
        let out_dir = root.path().join("files/outputs");
        let writer = FileWriter::with_default_output_directory(&out_dir);

        let json_path = writer
            .write_to_json(
                r"..\files\transactions.csv",
                &[LineResult::new(1, true, Some("Line is valid".into()))],
                None,
            )
            .unwrap();
        assert!(json_path.ends_with("transactions.json"));
        let content = fs::read_to_string(&json_path).unwrap();
        assert!(content.contains("Line is valid"));
        assert!(content.contains("    \"lineCount\": 1"));
    }

    #[test]
    fn write_to_file_supports_custom_delimiter() {
        #[derive(Serialize)]
        struct SimpleRow<'a> {
            name: &'a str,
            date: &'a str,
        }

        let root = tempfile::tempdir().unwrap();
        let writer = FileWriter::new();
        let path = writer
            .write_to_file(
                &[SimpleRow {
                    name: "Event1",
                    date: "2025-12-31",
                }],
                "custom.csv",
                true,
                ";",
                Some(root.path()),
            )
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines, vec!["name;date", "Event1;2025-12-31"]);
    }

    #[test]
    fn write_errors_propagate_when_directory_is_a_file() {
        let root = tempfile::tempdir().unwrap();
        let blocker = root.path().join("blocker.txt");
        fs::write(&blocker, "not a directory").unwrap();

        let writer = FileWriter::new();
        assert!(
            writer
                .write_to_file(
                    &[RecordResult::line(1, "Key", true, None)],
                    "output.csv",
                    true,
                    "|",
                    Some(&blocker.join("sub")),
                )
                .is_err()
        );

        assert!(
            writer
                .write_to_json(
                    "test.csv",
                    &[LineResult::new(1, true, Some("valid".into()))],
                    Some(&blocker.join("sub")),
                )
                .is_err()
        );
    }

    #[test]
    fn write_rejects_empty_and_multibyte_delimiters() {
        let root = tempfile::tempdir().unwrap();
        let writer = FileWriter::new();
        let records = [RecordResult::line(1, "Key", true, None)];

        for bad_delim in ["", "||", "§"] {
            let err_write = writer
                .write_to_file(&records, "bad.csv", true, bad_delim, Some(root.path()))
                .unwrap_err();
            assert!(matches!(
                err_write,
                WriterError::InvalidDelimiter(ref d) if d == bad_delim
            ));
            assert!(err_write.to_string().contains("Invalid delimiter"));

            let err_append = writer
                .try_write_or_append_records(&records, "bad.csv", Some(root.path()), bad_delim)
                .unwrap_err();
            assert!(matches!(
                err_append,
                WriterError::InvalidDelimiter(ref d) if d == bad_delim
            ));
            assert!(err_append.to_string().contains("Invalid delimiter"));
        }
    }
}
