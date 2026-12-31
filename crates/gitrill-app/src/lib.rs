//! GitRill application crate.

pub mod app;
pub mod cli;
mod datetime;
pub mod demo;
pub mod hidden;
mod history;
mod sidebar;
pub mod translations;
mod update;
#[cfg(windows)]
mod windows_icon;
pub mod workspace;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use cpui::Options;
use cpui_desktop::{Acquired, SingleInstance};
use gitrill_state::Preferences;

use cli::Cli;

pub fn main_entry() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let launch_as_askpass = std::env::var_os("GITRILL_LAUNCH_AS_ASKPASS").is_some();
    match cli::parse_args(args, launch_as_askpass) {
        Ok(Cli::Help) => {
            print_help();
            ExitCode::SUCCESS
        }
        Ok(Cli::Copyright) => {
            println!("{}", env!("GITRILL_COPYRIGHT"));
            ExitCode::SUCCESS
        }
        Ok(Cli::Version) => {
            println!("gitrill {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Cli::Askpass { prompt }) => ExitCode::from(hidden::run_askpass(prompt) as u8),
        Ok(Cli::Editor { kind, path }) => ExitCode::from(hidden::run_editor(kind, path) as u8),
        Ok(Cli::UpdateHelper) => match update::install::helper() {
            Ok(()) => ExitCode::SUCCESS,
            Err(key) => {
                eprintln!("GitRill: {key}");
                ExitCode::FAILURE
            }
        },
        Ok(Cli::Main { path }) => run_main(path),
        Err(error) => {
            eprintln!("gitrill: {error}");
            ExitCode::from(2)
        }
    }
}

fn run_main(initial_path: Option<PathBuf>) -> ExitCode {
    translations::install();
    let prefs = Preferences::load();
    if let Some(language) = &prefs.language {
        cpui::i18n::set_language(language);
    }

    let restart = match update::install::resume() {
        Ok(value) => value,
        Err("update-busy") => {
            eprintln!("GitRill is updating");
            return ExitCode::FAILURE;
        }
        Err(_) => None,
    };
    let instance = match SingleInstance::acquire(app::SINGLE_INSTANCE_ID) {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gitrill: running without a single-instance check: {error}");
            None
        }
    };

    let options = Options::new(app::APP_NAME)
        .app_id(app::SINGLE_INSTANCE_ID)
        .decorations(cfg!(target_os = "macos"))
        .integrated_title_bar(cfg!(target_os = "macos"))
        .size(1280, 800)
        .min_size(900, 600)
        .themes(gitrill_ui::light(), gitrill_ui::dark())
        .appearance(app::appearance_to_cpui(prefs.appearance));
    let mut application = app::GitRillApp::new(instance, initial_path);
    if let Some(session) = restart {
        application.resume_update(session);
    }
    match cpui::run(options, application) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gitrill: {error}");
            ExitCode::from(1)
        }
    }
}

fn print_help() {
    println!(
        "\
GitRill — a Rust/CPUI Git client

Usage:
  gitrill [repository]
  gitrill --help | --version | --copyright

Hidden modes used by Git:
  --core-editor FILE
  --rebase-message-editor FILE
  --rebase-todo-editor FILE
  --askpass PROMPT    (or GITRILL_LAUNCH_AS_ASKPASS=1)
"
    );
}
