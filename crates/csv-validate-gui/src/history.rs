//! Persistent validation run history, filtering, aggregate KPIs, and bounded report cache.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::model::ValidationReport;
use crate::storage::{read_json_or_default, write_json_atomic};

/// Filename for persisted GUI run history inside [`crate::storage::app_data_dir`].
pub const HISTORY_FILE_NAME: &str = "history.json";
/// Maximum number of run metadata entries retained on disk.
pub const MAX_HISTORY_ENTRIES: usize = 200;
/// Maximum number of full [`ValidationReport`] payloads kept in memory for instant reopening.
pub const MAX_CACHED_REPORTS: usize = 10;

/// Metadata summary for a completed validation run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunHistoryEntry {
    pub id: u64,
    pub ran_at: String,
    pub file_path: PathBuf,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub spec: String,
    pub passed: bool,
    pub truncated: bool,
    pub data_lines: u64,
    pub invalid_lines: u64,
    pub field_errors: u64,
    pub pass_rate: f64,
    pub duration_ms: u64,
    pub elapsed_ms: u64,
}

/// Aggregate KPIs derived across all recorded runs in [`RunHistoryStore`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HistoryStats {
    pub total_runs: usize,
    pub passed_runs: usize,
    pub failed_runs: usize,
    pub total_data_rows: u64,
    pub total_field_errors: u64,
    pub avg_pass_rate: f64,
}

/// Status filter pill options for the Run History screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HistoryStatusFilter {
    #[default]
    All,
    Passed,
    Failed,
    Truncated,
}

impl HistoryStatusFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Truncated => "Truncated",
        }
    }
}

/// Search and filter criteria applied to [`RunHistoryStore::entries`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    pub query: String,
    pub status: HistoryStatusFilter,
    pub spec: Option<String>,
}

impl HistoryFilter {
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty()
            || self.status != HistoryStatusFilter::All
            || self.spec.is_some()
    }

    pub fn matches(&self, entry: &RunHistoryEntry) -> bool {
        match self.status {
            HistoryStatusFilter::All => {}
            HistoryStatusFilter::Passed if !entry.passed || entry.truncated => return false,
            HistoryStatusFilter::Failed if entry.passed => return false,
            HistoryStatusFilter::Truncated if !entry.truncated => return false,
            _ => {}
        }

        if let Some(spec) = &self.spec
            && !entry.spec.eq_ignore_ascii_case(spec)
        {
            return false;
        }

        let needle = self.query.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        entry.file_name.to_lowercase().contains(&needle)
            || entry.spec.to_lowercase().contains(&needle)
            || entry
                .file_path
                .to_string_lossy()
                .to_lowercase()
                .contains(&needle)
    }

    pub fn apply(&self, entries: &[RunHistoryEntry]) -> Vec<usize> {
        entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.matches(e))
            .map(|(i, _)| i)
            .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PersistedHistory {
    next_id: u64,
    entries: Vec<RunHistoryEntry>,
}

/// Manages persisted run history entries and a bounded in-memory cache of full reports.
#[derive(Debug, Clone, Default)]
pub struct RunHistoryStore {
    next_id: u64,
    entries: Vec<RunHistoryEntry>,
    cache: VecDeque<(u64, Arc<ValidationReport>, Duration)>,
}

impl RunHistoryStore {
    /// Returns the `history.json` path under `dir`.
    pub fn file_path(dir: &Path) -> PathBuf {
        dir.join(HISTORY_FILE_NAME)
    }

    /// Loads run history metadata from `dir/history.json`.
    pub fn load_from(dir: &Path) -> Result<Self> {
        let mut persisted: PersistedHistory = read_json_or_default(&Self::file_path(dir))?;
        persisted.entries.truncate(MAX_HISTORY_ENTRIES);
        let max_seen = persisted.entries.iter().map(|e| e.id).max().unwrap_or(0);
        let next_id = persisted.next_id.max(max_seen + 1);
        Ok(Self {
            next_id,
            entries: persisted.entries,
            cache: VecDeque::new(),
        })
    }

    /// Atomically persists run history metadata to `dir/history.json`.
    pub fn save_to(&self, dir: &Path) -> Result<()> {
        let persisted = PersistedHistory {
            next_id: self.next_id,
            entries: self.entries.clone(),
        };
        write_json_atomic(&Self::file_path(dir), &persisted)
    }

    /// All recorded entries, newest first.
    pub fn entries(&self) -> &[RunHistoryEntry] {
        &self.entries
    }

    /// Up to `limit` most recent entries.
    pub fn recent(&self, limit: usize) -> &[RunHistoryEntry] {
        let end = limit.min(self.entries.len());
        &self.entries[..end]
    }

    /// Records a completed validation run, caches its full report, and returns its assigned ID.
    pub fn record_run(&mut self, report: ValidationReport, elapsed: Duration) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;

        let stats = report.stats.as_ref();
        let invalid_lines = stats.map_or(0, |s| s.invalid_lines);
        let truncated = stats.is_some_and(|s| s.truncated);
        let passed = invalid_lines == 0 && !truncated;
        let data_lines = stats.map_or(0, |s| s.data_lines);
        let field_errors = stats.map_or(0, |s| s.field_errors);
        let pass_rate = stats.map_or(0.0, |s| s.pass_rate);

        let file_path = report
            .file_path
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_default();
        let file_name = report
            .summary
            .as_ref()
            .map(|s| s.file_name.clone())
            .filter(|n| !n.is_empty())
            .or_else(|| {
                file_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "unknown".into());
        let ran_at = report
            .summary
            .as_ref()
            .and_then(|s| s.processed_at.clone())
            .unwrap_or_else(|| Local::now().to_rfc3339());

        let entry = RunHistoryEntry {
            id,
            ran_at,
            file_path,
            file_name,
            file_size_bytes: report.file_size_bytes,
            spec: report.spec.clone().unwrap_or_else(|| "unknown".into()),
            passed,
            truncated,
            data_lines,
            invalid_lines,
            field_errors,
            pass_rate,
            duration_ms: report.duration_ms,
            elapsed_ms: elapsed.as_millis() as u64,
        };

        self.entries.insert(0, entry);
        self.entries.truncate(MAX_HISTORY_ENTRIES);

        self.cache.push_front((id, Arc::new(report), elapsed));
        while self.cache.len() > MAX_CACHED_REPORTS {
            self.cache.pop_back();
        }

        id
    }

    /// Returns a cached full report for `id` if it was run in this session and not evicted.
    pub fn get_cached_report(&self, id: u64) -> Option<(Arc<ValidationReport>, Duration)> {
        self.cache
            .iter()
            .find(|(cached_id, _, _)| *cached_id == id)
            .map(|(_, report, elapsed)| (Arc::clone(report), *elapsed))
    }

    /// Whether `id` has a full report currently cached in memory.
    pub fn has_cached_report(&self, id: u64) -> bool {
        self.cache.iter().any(|(cached_id, _, _)| *cached_id == id)
    }

    /// Removes the entry with `id` from both persisted history and the in-memory cache.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.cache.retain(|(cached_id, _, _)| *cached_id != id);
        self.entries.len() != before
    }

    /// Clears all entries and cached reports.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.cache.clear();
    }

    /// Distinct specification names appearing in recorded history, sorted alphabetically.
    pub fn distinct_specs(&self) -> Vec<String> {
        let mut specs: Vec<String> = self.entries.iter().map(|e| e.spec.clone()).collect();
        specs.sort();
        specs.dedup();
        specs
    }

    /// Computes aggregate KPI metrics across all recorded entries.
    pub fn aggregate_stats(&self) -> HistoryStats {
        let total_runs = self.entries.len();
        if total_runs == 0 {
            return HistoryStats::default();
        }
        let passed_runs = self.entries.iter().filter(|e| e.passed).count();
        let failed_runs = total_runs.saturating_sub(passed_runs);
        let total_data_rows = self.entries.iter().map(|e| e.data_lines).sum();
        let total_field_errors = self.entries.iter().map(|e| e.field_errors).sum();
        let pass_rate_sum: f64 = self.entries.iter().map(|e| e.pass_rate).sum();
        HistoryStats {
            total_runs,
            passed_runs,
            failed_runs,
            total_data_rows,
            total_field_errors,
            avg_pass_rate: pass_rate_sum / (total_runs as f64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ReportStats, Summary};

    fn make_report(
        spec: &str,
        file: &str,
        invalid_lines: u64,
        truncated: bool,
        pass_rate: f64,
    ) -> ValidationReport {
        ValidationReport {
            success: true,
            spec: Some(spec.into()),
            file_path: Some(format!("/data/{file}")),
            file_size_bytes: 2048,
            duration_ms: 15,
            stats: Some(ReportStats {
                total_lines: 101,
                data_lines: 100,
                valid_lines: 101 - invalid_lines,
                invalid_lines,
                field_errors: invalid_lines * 2,
                header_valid: true,
                pass_rate,
                truncated,
                ..Default::default()
            }),
            summary: Some(Summary {
                total_records: 100,
                valid_records: 100 - invalid_lines,
                invalid_records: invalid_lines,
                file_name: file.into(),
                processed_at: Some("2026-12-13T10:00:00Z".into()),
                truncated,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn record_run_evicts_cache_and_caps_history() {
        let mut store = RunHistoryStore::default();
        let mut ids = Vec::new();
        for i in 0..15 {
            let id = store.record_run(
                make_report(
                    "account",
                    &format!("acc_{i}.csv"),
                    i as u64 % 2,
                    false,
                    99.0,
                ),
                Duration::from_millis(25),
            );
            ids.push(id);
        }

        assert_eq!(store.entries().len(), 15);
        assert_eq!(store.recent(4).len(), 4);
        assert_eq!(store.entries()[0].id, ids[14]);

        // Only the 10 newest reports remain in memory.
        for id in &ids[..5] {
            assert!(!store.has_cached_report(*id));
            assert!(store.get_cached_report(*id).is_none());
        }
        for id in &ids[5..] {
            assert!(store.has_cached_report(*id));
            assert!(store.get_cached_report(*id).is_some());
        }

        // Fill past MAX_HISTORY_ENTRIES to verify truncation.
        for i in 0..MAX_HISTORY_ENTRIES {
            store.record_run(
                make_report("card", &format!("bulk_{i}.csv"), 0, false, 100.0),
                Duration::from_millis(5),
            );
        }
        assert_eq!(store.entries().len(), MAX_HISTORY_ENTRIES);
    }

    #[test]
    fn filter_aggregate_remove_clear_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = RunHistoryStore::load_from(dir.path()).unwrap();
        assert!(store.entries().is_empty());

        let id1 = store.record_run(
            make_report("account", "account_ok.csv", 0, false, 100.0),
            Duration::from_millis(12),
        );
        let id2 = store.record_run(
            make_report("transactions", "tx_bad.csv", 5, false, 95.0),
            Duration::from_millis(40),
        );
        let id3 = store.record_run(
            make_report("card", "card_trunc.csv", 0, true, 100.0),
            Duration::from_millis(8),
        );

        let stats = store.aggregate_stats();
        assert_eq!(stats.total_runs, 3);
        assert_eq!(stats.passed_runs, 1);
        assert_eq!(stats.failed_runs, 2);
        assert_eq!(stats.total_data_rows, 300);
        assert_eq!(stats.total_field_errors, 10);
        assert_eq!(
            store.distinct_specs(),
            vec!["account", "card", "transactions"]
        );

        let passed_filter = HistoryFilter {
            status: HistoryStatusFilter::Passed,
            ..Default::default()
        };
        assert_eq!(passed_filter.apply(store.entries()), vec![2]);

        let failed_filter = HistoryFilter {
            status: HistoryStatusFilter::Failed,
            ..Default::default()
        };
        assert_eq!(failed_filter.apply(store.entries()), vec![0, 1]);

        let trunc_filter = HistoryFilter {
            status: HistoryStatusFilter::Truncated,
            ..Default::default()
        };
        assert_eq!(trunc_filter.apply(store.entries()), vec![0]);

        let spec_query = HistoryFilter {
            query: "TX_BAD".into(),
            spec: Some("transactions".into()),
            ..Default::default()
        };
        assert!(spec_query.is_active());
        assert_eq!(spec_query.apply(store.entries()), vec![1]);

        // Persist and reload.
        store.save_to(dir.path()).unwrap();
        let mut reloaded = RunHistoryStore::load_from(dir.path()).unwrap();
        assert_eq!(reloaded.entries().len(), 3);
        assert!(!reloaded.has_cached_report(id1));

        assert!(reloaded.remove(id2));
        assert!(!reloaded.remove(id2));
        assert_eq!(reloaded.entries().len(), 2);

        reloaded.clear();
        assert!(reloaded.entries().is_empty());
        assert!(!reloaded.has_cached_report(id3));
    }
}
