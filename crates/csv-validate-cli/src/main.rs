use std::io;
use std::path::{Path, PathBuf};

use clap::{CommandFactory, Parser};
use csv_validate_cli::headless::{CliArgs, CliSubcommand, HeadlessOptions, HeadlessRunner};
use csv_validate_cli::init_spec::run_init_spec;
use csv_validate_cli::interactive::{InteractiveApp, TerminalPrompter};
use csv_validate_cli::settings::load_run_settings;
use csv_validate_cli::show_spec::run_show_spec;
use csv_validate_core::{FileWriter, SpecificationSelector, resolve_specifications_directory};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if matches!(
        args.first().map(String::as_str),
        Some("init-spec" | "show-spec")
    ) {
        match CliArgs::try_parse() {
            Ok(CliArgs {
                command: Some(CliSubcommand::InitSpec(init_args)),
                ..
            }) => {
                let stdout = io::stdout();
                let stderr = io::stderr();
                let mut out_lock = stdout.lock();
                let mut err_lock = stderr.lock();
                let exit_code = run_init_spec(&init_args, &mut out_lock, &mut err_lock);
                std::process::exit(exit_code);
            }
            Ok(CliArgs {
                command: Some(CliSubcommand::ShowSpec(show_args)),
                ..
            }) => {
                let stdout = io::stdout();
                let stderr = io::stderr();
                let mut out_lock = stdout.lock();
                let mut err_lock = stderr.lock();
                let exit_code = run_show_spec(&show_args, &mut out_lock, &mut err_lock);
                std::process::exit(exit_code);
            }
            Ok(_) => {
                std::process::exit(2);
            }
            Err(err) => {
                let code = err.exit_code();
                let _ = err.print();
                std::process::exit(code);
            }
        }
    }

    // Let clap handle standard --help / -h / --version / -V flags cleanly.
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "-V" | "--version"))
    {
        let _ = CliArgs::command().get_matches();
        return;
    }

    let config_path = extract_config_path(&args);
    let run_settings = load_run_settings(config_path.as_deref());
    let validator_service = match run_settings.build_validator_service() {
        Ok(svc) => svc,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(csv_validate_cli::headless::EXIT_ERROR);
        }
    };

    let options = HeadlessOptions::parse(&args);

    if options.is_headless() {
        let resolved_dir =
            resolve_specifications_directory(options.spec_directory.as_deref().map(Path::new));
        let selector = SpecificationSelector::from_directory(&resolved_dir);

        let stdout = io::stdout();
        let stderr = io::stderr();
        let mut out_lock = stdout.lock();
        let mut err_lock = stderr.lock();

        let mut runner = HeadlessRunner::new(
            validator_service,
            selector,
            &mut out_lock,
            &mut err_lock,
            Some(resolved_dir.display().to_string()),
        );
        let exit_code = runner.run(&options);
        std::process::exit(exit_code);
    }

    let resolved_dir = resolve_specifications_directory(None);
    let selector = SpecificationSelector::from_directory(&resolved_dir);
    let app = InteractiveApp::new(selector, validator_service, FileWriter::new(), run_settings);

    let mut prompter = TerminalPrompter::new();
    let stdout = io::stdout();
    let mut out_lock = stdout.lock();
    if let Err(err) = app.run(&mut prompter, &mut out_lock) {
        eprintln!("Error: {err}");
        std::process::exit(2);
    }
}

fn extract_config_path(args: &[String]) -> Option<PathBuf> {
    for (idx, arg) in args.iter().enumerate() {
        if arg == "--config"
            && let Some(val) = args.get(idx + 1)
        {
            return Some(PathBuf::from(val));
        }
        if let Some(val) = arg.strip_prefix("--config=") {
            return Some(PathBuf::from(val));
        }
    }
    None
}
