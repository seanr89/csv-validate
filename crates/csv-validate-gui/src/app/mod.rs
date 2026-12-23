//! Modern web SaaS–style `egui`/`eframe` desktop application shell for `csv-validate`.

pub mod components;
pub mod icons;
pub mod sidebar;
pub mod theme;
pub mod views;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, CornerRadius, FontId, Id, Key, KeyboardShortcut,
    LayerId, Layout, Margin, Modifiers, Order, RichText, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Vec2,
};

use csv_validate_core::{
    FileConfig, SpecInferOptions, TemplateEntry, parse_and_validate_spec_json,
};
use csv_validate_gui::changelog::{self, ChangelogRelease};
use csv_validate_gui::engine::{Engine, LoadedSpecs};
use csv_validate_gui::history::{HistoryFilter, RunHistoryStore};
use csv_validate_gui::inspector::{self, ErrorFilter, ErrorRow};
use csv_validate_gui::model::{
    SpecDescriptor, ValidationOptions, ValidationProgress, ValidationReport,
};
use csv_validate_gui::settings::{AppSettings, ThemeMode, TriStateOverride};
use csv_validate_gui::spec_editor::SpecEditorDraft;
use csv_validate_gui::{export, guess_spec, load_app_icon, storage};

use self::components::{icon_button, pill_badge, toast_banner};
use self::icons::Icon;
use self::theme::Palette;

pub const FILE_EXTENSIONS: [&str; 6] = ["csv", "tsv", "txt", "psv", "dat", "dsv"];

/// Primary application navigation screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Validate,
    Specifications,
    History,
    Settings,
    About,
}

impl Route {
    pub fn title(self) -> &'static str {
        match self {
            Self::Validate => "Validate File",
            Self::Specifications => "Specifications",
            Self::History => "Run History",
            Self::Settings => "Configuration",
            Self::About => "About",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Validate => {
                "Drop a delimited file, choose a schema, and inspect validation telemetry"
            }
            Self::Specifications => {
                "Browse column rules, inspect JSON schemas, and infer specs from sample CSVs"
            }
            Self::History => "Review past validation runs, reopen cached reports, and re-run files",
            Self::Settings => {
                "Theme preferences, specification paths, validation defaults, and shortcuts"
            }
            Self::About => "Application version, build metadata, and release changelog",
        }
    }
}

pub enum Msg {
    Specs(Result<LoadedSpecs, String>),
    Progress(ValidationProgress),
    Validated {
        result: Result<Box<ValidationReport>, String>,
        elapsed: Duration,
    },
    SpecInferred(Result<(FileConfig, String), String>),
}

pub enum SpecsState {
    Loading,
    Ready,
    Failed(String),
}

pub enum RunState {
    Idle,
    Running {
        started: Instant,
        spec: String,
        file: PathBuf,
        progress: Option<ValidationProgress>,
        cancel: Arc<AtomicBool>,
    },
    Done {
        report: Arc<ValidationReport>,
        elapsed: Duration,
    },
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ValidateTab {
    Summary,
    Errors,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpecDetailTab {
    Columns,
    Json,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpecViewMode {
    Overview,
    Detail,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TemplateStatusFilter {
    All,
    Valid,
    Empty,
    Invalid,
}

pub struct SelectedFile {
    pub path: PathBuf,
    pub size: Option<u64>,
}

/// Per-run override controls shown in the Validate workbench card.
pub struct RunOverrides {
    pub expanded: bool,
    pub max_errors_text: String,
    pub quoting: TriStateOverride,
    pub map_by_header: TriStateOverride,
}

impl RunOverrides {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            expanded: false,
            max_errors_text: settings
                .default_max_errors
                .filter(|&n| n > 0)
                .map(|n| n.to_string())
                .unwrap_or_default(),
            quoting: settings.default_quoting,
            map_by_header: settings.default_map_by_header,
        }
    }

    pub fn is_customized(&self, settings: &AppSettings) -> bool {
        let default_max = settings
            .default_max_errors
            .filter(|&n| n > 0)
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.max_errors_text.trim() != default_max
            || self.quoting != settings.default_quoting
            || self.map_by_header != settings.default_map_by_header
    }

    pub fn to_validation_options(&self) -> ValidationOptions {
        let max_errors = self
            .max_errors_text
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0);
        ValidationOptions {
            max_errors,
            quoting_override: self.quoting.as_option(),
            map_by_header_override: self.map_by_header.as_option(),
        }
    }
}

/// Cached inspector state, rebuilt when the report or filters change.
#[derive(Default)]
pub struct Inspector {
    pub rows: Vec<ErrorRow>,
    pub fields: Vec<String>,
    pub filtered: Vec<usize>,
    pub filter: ErrorFilter,
    pub applied_filter: Option<ErrorFilter>,
    pub invalid_only: bool,
    pub applied_invalid_only: Option<bool>,
    pub selected: Option<usize>,
}

impl Inspector {
    pub fn reset(&mut self) {
        *self = Self {
            invalid_only: true,
            ..Default::default()
        };
    }

    pub fn refresh(&mut self, report: &ValidationReport) {
        if self.applied_invalid_only != Some(self.invalid_only) {
            self.rows = inspector::build_rows(report, self.invalid_only);
            self.fields = inspector::distinct_fields(&self.rows);
            self.applied_invalid_only = Some(self.invalid_only);
            self.applied_filter = None;
            self.selected = None;
        }
        if self.applied_filter.as_ref() != Some(&self.filter) {
            self.filtered = self.filter.apply(&self.rows);
            self.applied_filter = Some(self.filter.clone());
            if self.selected.is_some_and(|s| !self.filtered.contains(&s)) {
                self.selected = None;
            }
        }
    }
}

/// State for the Specifications browser & JSON inspector.
pub struct SpecBrowserState {
    pub view_mode: SpecViewMode,
    pub status_filter: TemplateStatusFilter,
    pub query: String,
    pub column_query: String,
    pub selected: Option<String>,
    pub detail_tab: SpecDetailTab,
    pub cached_json_for: Option<String>,
    pub cached_json: String,
    pub infer_modal: InferModalState,
    pub editor: Option<SpecEditorDraft>,
}

impl Default for SpecBrowserState {
    fn default() -> Self {
        Self {
            view_mode: SpecViewMode::Overview,
            status_filter: TemplateStatusFilter::All,
            query: String::new(),
            column_query: String::new(),
            selected: None,
            detail_tab: SpecDetailTab::Columns,
            cached_json_for: None,
            cached_json: String::new(),
            infer_modal: InferModalState::default(),
            editor: None,
        }
    }
}

/// State for the "Generate Spec from CSV" wizard modal.
pub struct InferModalState {
    pub open: bool,
    pub sample_file: Option<PathBuf>,
    pub file_type: String,
    pub delimiter: String,
    pub header_line: bool,
    pub quoting: bool,
    pub max_rows: String,
    pub include_length_bounds: bool,
    pub default_nullable: bool,
    pub infer_allowed_values: String,
    pub map_by_header: bool,
    pub has_footer: bool,
    pub running: bool,
    pub inferred_config: Option<FileConfig>,
    pub edited_json: String,
    pub validation_errors: Vec<String>,
    pub error: Option<String>,
}

impl Default for InferModalState {
    fn default() -> Self {
        Self {
            open: false,
            sample_file: None,
            file_type: String::new(),
            delimiter: "auto".into(),
            header_line: true,
            quoting: false,
            max_rows: String::new(),
            include_length_bounds: true,
            default_nullable: false,
            infer_allowed_values: String::new(),
            map_by_header: false,
            has_footer: false,
            running: false,
            inferred_config: None,
            edited_json: String::new(),
            validation_errors: Vec::new(),
            error: None,
        }
    }
}

pub struct Toast {
    pub message: String,
    pub ok: bool,
}

pub struct ClientApp {
    pub route: Route,
    pub data_dir: PathBuf,
    pub settings: AppSettings,
    pub history: RunHistoryStore,
    pub engine: Result<Engine, String>,
    pub specs: Vec<SpecDescriptor>,
    pub templates: Vec<TemplateEntry>,
    pub spec_load_errors: Vec<String>,
    pub specs_state: SpecsState,
    pub selected_spec: Option<String>,
    pub file: Option<SelectedFile>,
    pub run_overrides: RunOverrides,
    pub run: RunState,
    pub active_history_id: Option<u64>,
    pub validate_tab: ValidateTab,
    pub inspector: Inspector,
    pub spec_browser: SpecBrowserState,
    pub history_filter: HistoryFilter,
    pub confirm_clear_history: bool,
    pub max_errors_draft: String,
    pub changelog: Vec<ChangelogRelease>,
    pub brand_icon: Option<TextureHandle>,
    pub toast: Option<Toast>,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
}

impl ClientApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        let data_dir = storage::app_data_dir();
        let settings = AppSettings::load_from(&data_dir).unwrap_or_default();
        let history = RunHistoryStore::load_from(&data_dir).unwrap_or_default();
        let engine = build_engine(&settings);
        let run_overrides = RunOverrides::from_settings(&settings);
        let max_errors_draft = settings
            .default_max_errors
            .filter(|&n| n > 0)
            .map(|n| n.to_string())
            .unwrap_or_default();

        let brand_icon = load_app_icon().ok().map(|icon| {
            let color_image = ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            cc.egui_ctx.load_texture(
                "csv_validate_brand_icon",
                color_image,
                TextureOptions::LINEAR,
            )
        });

        let mut app = Self {
            route: Route::Validate,
            data_dir,
            settings,
            history,
            engine,
            specs: Vec::new(),
            templates: Vec::new(),
            spec_load_errors: Vec::new(),
            specs_state: SpecsState::Loading,
            selected_spec: None,
            file: None,
            run_overrides,
            run: RunState::Idle,
            active_history_id: None,
            validate_tab: ValidateTab::Summary,
            inspector: Inspector {
                invalid_only: true,
                ..Default::default()
            },
            spec_browser: SpecBrowserState::default(),
            history_filter: HistoryFilter::default(),
            confirm_clear_history: false,
            max_errors_draft,
            changelog: changelog::parse_changelog(changelog::EMBEDDED_CHANGELOG),
            brand_icon,
            toast: None,
            tx,
            rx,
        };
        app.load_specs(&cc.egui_ctx);
        app
    }

    pub fn notify(&mut self, message: impl Into<String>, ok: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            ok,
        });
    }

    pub fn save_settings(&mut self) {
        if let Err(err) = self.settings.save_to(&self.data_dir) {
            self.notify(format!("Unable to save settings: {err:#}"), false);
        }
    }

    pub fn save_history(&mut self) {
        if let Err(err) = self.history.save_to(&self.data_dir) {
            self.notify(format!("Unable to save run history: {err:#}"), false);
        }
    }

    pub fn refresh_engine_and_specs(&mut self, ctx: &egui::Context) {
        self.engine = build_engine(&self.settings);
        self.spec_browser.cached_json_for = None;
        self.load_specs(ctx);
    }

    pub fn load_specs(&mut self, ctx: &egui::Context) {
        let engine = match &self.engine {
            Ok(engine) => engine.clone(),
            Err(err) => {
                self.specs_state = SpecsState::Failed(err.clone());
                self.specs.clear();
                self.spec_load_errors.clear();
                return;
            }
        };
        self.specs_state = SpecsState::Loading;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = engine
                .list_specs_with_diagnostics()
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Specs(result));
            ctx.request_repaint();
        });
    }

    pub fn start_validation(&mut self, ctx: &egui::Context) {
        let (Ok(engine), Some(spec), Some(file)) = (&self.engine, &self.selected_spec, &self.file)
        else {
            return;
        };
        if matches!(self.run, RunState::Running { .. }) {
            return;
        }
        let engine = engine.clone();
        let spec = spec.clone();
        let path = file.path.clone();
        let options = self.run_overrides.to_validation_options();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        self.run = RunState::Running {
            started: Instant::now(),
            spec: spec.clone(),
            file: path.clone(),
            progress: None,
            cancel,
        };
        self.active_history_id = None;
        self.toast = None;

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut last_sent: Option<(u64, Instant)> = None;
            let result = engine
                .validate_with_progress(&spec, &path, &options, &worker_cancel, |p| {
                    let now = Instant::now();
                    let should_send = p.truncated
                        || last_sent.is_none_or(|(last_lines, last_at)| {
                            p.lines_processed.saturating_sub(last_lines) >= 2_000
                                || now.duration_since(last_at) >= Duration::from_millis(50)
                        });
                    if should_send {
                        last_sent = Some((p.lines_processed, now));
                        let _ = tx.send(Msg::Progress(p));
                        ctx.request_repaint();
                    }
                })
                .map(Box::new)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Validated {
                result,
                elapsed: started.elapsed(),
            });
            ctx.request_repaint();
        });
    }

    pub fn start_infer_spec(&mut self, ctx: &egui::Context) {
        let (Ok(engine), Some(file)) = (
            &self.engine,
            self.spec_browser.infer_modal.sample_file.clone(),
        ) else {
            return;
        };
        let modal = &mut self.spec_browser.infer_modal;
        if modal.running {
            return;
        }
        let delimiter = match modal.delimiter.as_str() {
            "auto" => None,
            r"\t" => Some("\t".to_string()),
            other => Some(other.to_string()),
        };
        let file_type =
            (!modal.file_type.trim().is_empty()).then(|| modal.file_type.trim().to_string());
        let max_rows = {
            let trimmed = modal.max_rows.trim();
            if trimmed.is_empty() {
                None
            } else {
                match trimmed.parse::<usize>() {
                    Ok(n) if n >= 1 => Some(n),
                    _ => {
                        modal.error = Some(format!(
                            "Invalid max rows '{trimmed}': must be a positive integer (>= 1)."
                        ));
                        return;
                    }
                }
            }
        };
        let infer_allowed_values_max_distinct = {
            let trimmed = modal.infer_allowed_values.trim();
            if trimmed.is_empty() {
                None
            } else {
                match trimmed.parse::<usize>() {
                    Ok(n) if n >= 1 => Some(n),
                    _ => {
                        modal.error = Some(format!(
                            "Invalid allowed values max distinct '{trimmed}': must be a positive integer (>= 1)."
                        ));
                        return;
                    }
                }
            }
        };
        if modal.map_by_header && !modal.header_line {
            modal.error = Some("'Map by header' requires 'Header row' to be enabled.".into());
            return;
        }
        let options = SpecInferOptions {
            file_type,
            delimiter,
            header_line: modal.header_line,
            quoting: modal.quoting.then_some(true),
            max_rows,
            include_length_bounds: modal.include_length_bounds,
            default_nullable: modal.default_nullable,
            infer_allowed_values_max_distinct,
            map_by_header: modal.map_by_header,
            has_footer: modal.has_footer,
        };
        modal.running = true;
        modal.error = None;
        modal.inferred_config = None;
        modal.edited_json.clear();
        modal.validation_errors.clear();

        let engine = engine.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = engine
                .infer_spec(&file, &options)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::SpecInferred(res));
            ctx.request_repaint();
        });
    }

    fn poll_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Specs(Ok(loaded)) => {
                    self.specs = loaded.report.specs;
                    self.templates = loaded.templates;
                    self.spec_load_errors = loaded.load_errors;
                    self.specs_state = SpecsState::Ready;
                    self.spec_browser.cached_json_for = None;

                    let still_valid = self
                        .selected_spec
                        .as_ref()
                        .is_some_and(|s| self.specs.iter().any(|d| &d.file_type == s));
                    if !still_valid {
                        self.selected_spec = self.specs.first().map(|s| s.file_type.clone());
                        self.auto_select_spec();
                    }

                    let browser_valid = self.spec_browser.selected.as_ref().is_some_and(|s| {
                        self.templates.iter().any(|t| t.id.eq_ignore_ascii_case(s))
                    });
                    if !browser_valid {
                        self.spec_browser.selected = self
                            .selected_spec
                            .clone()
                            .or_else(|| self.templates.first().map(|t| t.id.clone()));
                    }
                }
                Msg::Specs(Err(err)) => {
                    self.specs.clear();
                    self.templates.clear();
                    self.spec_load_errors.clear();
                    self.specs_state = SpecsState::Failed(err);
                }
                Msg::Progress(p) => {
                    if let RunState::Running { progress, .. } = &mut self.run {
                        *progress = Some(p);
                    }
                }
                Msg::Validated {
                    result: Ok(report),
                    elapsed,
                } => {
                    let report = *report;
                    self.inspector.reset();
                    let has_errors = report.stats.as_ref().is_some_and(|s| s.invalid_lines > 0);
                    let truncated = report.stats.as_ref().is_some_and(|s| s.truncated);
                    let status_msg = match (has_errors, truncated) {
                        (true, true) => "Validation stopped early with errors (truncated)",
                        (false, true) => "Validation cancelled before completion (truncated)",
                        (true, false) => "Validation completed with rule violations",
                        (false, false) => "Validation passed with zero errors",
                    };
                    let ok = !has_errors && !truncated;
                    self.notify(status_msg, ok);

                    let history_id = self.history.record_run(report.clone(), elapsed);
                    self.save_history();
                    self.active_history_id = Some(history_id);

                    let cached_report = self
                        .history
                        .get_cached_report(history_id)
                        .map(|(r, _)| r)
                        .unwrap_or_else(|| Arc::new(report));
                    self.run = RunState::Done {
                        report: cached_report,
                        elapsed,
                    };
                    self.validate_tab = if has_errors && self.settings.auto_open_errors_on_failure {
                        ValidateTab::Errors
                    } else {
                        ValidateTab::Summary
                    };
                }
                Msg::Validated {
                    result: Err(err), ..
                } => {
                    self.notify(err.clone(), false);
                    self.run = RunState::Failed(err);
                }
                Msg::SpecInferred(result) => {
                    let modal = &mut self.spec_browser.infer_modal;
                    modal.running = false;
                    match result {
                        Ok((cfg, json)) => {
                            modal.validation_errors = parse_and_validate_spec_json(&json)
                                .err()
                                .unwrap_or_default();
                            modal.inferred_config = Some(cfg);
                            modal.edited_json = json;
                            modal.error = None;
                        }
                        Err(err) => {
                            modal.error = Some(err);
                        }
                    }
                }
            }
        }
    }

    pub fn set_file(&mut self, path: PathBuf) {
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        self.file = Some(SelectedFile { path, size });
        self.auto_select_spec();
        if !matches!(self.run, RunState::Running { .. }) {
            self.run = RunState::Idle;
        }
        self.active_history_id = None;
        self.toast = None;
    }

    pub fn clear_file(&mut self) {
        self.file = None;
        if !matches!(self.run, RunState::Running { .. }) {
            self.run = RunState::Idle;
        }
        self.active_history_id = None;
    }

    pub fn auto_select_spec(&mut self) {
        let Some(file) = &self.file else { return };
        let name = file
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(spec) = guess_spec(&name, self.specs.iter().map(|s| s.file_type.as_str())) {
            self.selected_spec = Some(spec.to_string());
        }
    }

    pub fn browse_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select a delimited file to validate")
            .add_filter("Delimited files", &FILE_EXTENSIONS)
            .add_filter("All files", &["*"])
            .pick_file()
        {
            self.set_file(path);
        }
    }

    pub fn can_validate(&self) -> bool {
        self.engine.is_ok()
            && self.selected_spec.is_some()
            && self.file.is_some()
            && !matches!(self.run, RunState::Running { .. })
    }

    pub fn current_spec(&self) -> Option<&SpecDescriptor> {
        let name = self.selected_spec.as_ref()?;
        self.specs.iter().find(|s| &s.file_type == name)
    }

    pub fn open_history_entry(&mut self, id: u64, ctx: &egui::Context) {
        let Some(entry) = self.history.entries().iter().find(|e| e.id == id).cloned() else {
            return;
        };
        if let Some((report, elapsed)) = self.history.get_cached_report(id) {
            self.file = Some(SelectedFile {
                path: entry.file_path,
                size: Some(entry.file_size_bytes),
            });
            if self
                .specs
                .iter()
                .any(|s| s.file_type.eq_ignore_ascii_case(&entry.spec))
            {
                self.selected_spec = Some(entry.spec);
            }
            self.inspector.reset();
            self.active_history_id = Some(id);
            self.run = RunState::Done { report, elapsed };
            self.validate_tab = ValidateTab::Summary;
            self.route = Route::Validate;
        } else {
            self.rerun_history_entry(id, ctx);
        }
    }

    pub fn rerun_history_entry(&mut self, id: u64, ctx: &egui::Context) {
        let Some(entry) = self.history.entries().iter().find(|e| e.id == id).cloned() else {
            return;
        };
        if !entry.file_path.is_file() {
            self.notify(
                format!(
                    "Source file no longer exists: {}",
                    entry.file_path.display()
                ),
                false,
            );
            return;
        }
        self.set_file(entry.file_path);
        if let Some(matched) = self
            .specs
            .iter()
            .find(|s| s.file_type.eq_ignore_ascii_case(&entry.spec))
        {
            self.selected_spec = Some(matched.file_type.clone());
        } else {
            self.notify(
                format!("Specification '{}' is not currently loaded.", entry.spec),
                false,
            );
            self.route = Route::Validate;
            return;
        }
        self.route = Route::Validate;
        self.start_validation(ctx);
    }

    pub fn export_report(&mut self, report: &ValidationReport, kind: ExportKind) {
        let stem = report
            .file_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "report".into());
        let (name, filter, ext) = match kind {
            ExportKind::Json => (format!("{stem}_report.json"), "JSON", "json"),
            ExportKind::Csv => (format!("{stem}_errors.csv"), "CSV", "csv"),
        };
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter(filter, &[ext]);
        if let Some(dir) = self
            .settings
            .default_export_dir
            .as_ref()
            .filter(|p| p.is_dir())
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let result = match kind {
            ExportKind::Json => export::write_json(report, &path),
            ExportKind::Csv => export::write_errors_csv(report, &path),
        };
        match result {
            Ok(()) => self.notify(format!("Saved {}", path.display()), true),
            Err(err) => self.notify(format!("Export failed: {err:#}"), false),
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().find(|p| p.is_file()) {
            self.set_file(path);
            self.route = Route::Validate;
        }

        let nav_1 = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num1);
        let nav_2 = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num2);
        let nav_3 = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num3);
        let nav_4 = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num4);
        let nav_5 = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num5);
        let toggle_sidebar = KeyboardShortcut::new(Modifiers::COMMAND, Key::B);
        let open_file = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
        let run_val = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);
        let reload_specs = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);

        if ctx.input_mut(|i| i.consume_shortcut(&nav_1)) {
            self.route = Route::Validate;
        } else if ctx.input_mut(|i| i.consume_shortcut(&nav_2)) {
            self.route = Route::Specifications;
        } else if ctx.input_mut(|i| i.consume_shortcut(&nav_3)) {
            self.route = Route::History;
        } else if ctx.input_mut(|i| i.consume_shortcut(&nav_4)) {
            self.route = Route::Settings;
        } else if ctx.input_mut(|i| i.consume_shortcut(&nav_5)) {
            self.route = Route::About;
        }

        if ctx.input_mut(|i| i.consume_shortcut(&toggle_sidebar)) {
            self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
            self.save_settings();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&open_file)) {
            self.route = Route::Validate;
            self.browse_file();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&run_val)) && self.can_validate() {
            self.route = Route::Validate;
            self.start_validation(ctx);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&reload_specs)) {
            self.refresh_engine_and_specs(ctx);
            self.notify("Reloaded specifications", true);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(self.route.title())
                        .size(18.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.label(
                    RichText::new(self.route.subtitle())
                        .size(12.0)
                        .color(palette.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let theme_icon = match self.settings.theme {
                    ThemeMode::System => Icon::Monitor,
                    ThemeMode::Dark => Icon::Moon,
                    ThemeMode::Light => Icon::Sun,
                };
                if icon_button(
                    ui,
                    palette,
                    theme_icon,
                    &format!("Theme: {} (click to cycle)", self.settings.theme.label()),
                )
                .clicked()
                {
                    self.settings.theme = self.settings.theme.cycle();
                    self.save_settings();
                }

                if icon_button(ui, palette, Icon::RefreshCw, "Reload specifications (⌘R)").clicked()
                {
                    self.refresh_engine_and_specs(ctx);
                    self.notify("Reloaded specifications", true);
                }

                match &self.engine {
                    Ok(engine) => {
                        let label = format!("{} specs loaded", self.specs.len());
                        pill_badge(
                            ui,
                            Some(Icon::Cpu),
                            &label,
                            palette.success,
                            palette.success_soft,
                        );
                        let _ = ui
                            .label(RichText::new("").size(0.0))
                            .on_hover_text(engine.describe());
                    }
                    Err(_) => {
                        pill_badge(
                            ui,
                            Some(Icon::AlertTriangle),
                            "Specs missing",
                            palette.danger,
                            palette.danger_soft,
                        );
                    }
                }
            });
        });

        if let Some(toast) = &self.toast {
            let msg = toast.message.clone();
            let ok = toast.ok;
            ui.add_space(6.0);
            if toast_banner(ui, palette, &msg, ok) {
                self.toast = None;
            }
        }
    }

    fn paint_drop_overlay(&self, ctx: &egui::Context, palette: &Palette) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            Id::unique("file_drop_overlay"),
        ));
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(180));
        painter.rect_stroke(
            rect.shrink(16.0),
            CornerRadius::same(16),
            Stroke::new(2.5, palette.accent),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center() - Vec2::new(0.0, 12.0),
            Align2::CENTER_CENTER,
            "Drop delimited file to validate",
            FontId::proportional(26.0),
            Color32::WHITE,
        );
        painter.text(
            rect.center() + Vec2::new(0.0, 18.0),
            Align2::CENTER_CENTER,
            "Schema will be auto-selected from the filename",
            FontId::proportional(14.0),
            palette.text_secondary,
        );
    }
}

impl eframe::App for ClientApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let palette = theme::apply_theme(&ctx, self.settings.theme);

        self.poll_messages();
        self.handle_input(&ctx);

        sidebar::show(self, ui, &palette);

        egui::Panel::top("app_top_bar")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.0, palette.border_subtle))
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| self.top_bar(ui, &palette, &ctx));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| match self.route {
                Route::Validate => views::validate::show(self, ui, &palette, &ctx),
                Route::Specifications => views::specifications::show(self, ui, &palette, &ctx),
                Route::History => views::history::show(self, ui, &palette, &ctx),
                Route::Settings => views::settings::show(self, ui, &palette, &ctx),
                Route::About => views::about::show(self, ui, &palette, &ctx),
            });

        views::specifications::show_infer_modal(self, &ctx, &palette);
        self.paint_drop_overlay(&ctx, &palette);
    }
}

#[derive(Clone, Copy)]
pub enum ExportKind {
    Json,
    Csv,
}

fn build_engine(settings: &AppSettings) -> Result<Engine, String> {
    if let Some(dir) = &settings.custom_spec_dir {
        Engine::from_spec_dir(dir).map_err(|e| format!("{e:#}"))
    } else {
        Engine::discover().map_err(|e| format!("{e:#}"))
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Trim an ISO timestamp to `YYYY-MM-DD HH:MM:SS` for display.
pub fn pretty_timestamp(ts: &str) -> String {
    let trimmed: String = ts.chars().take(19).collect();
    trimmed.replace('T', " ")
}
