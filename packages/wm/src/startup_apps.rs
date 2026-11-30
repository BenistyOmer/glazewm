//! Programs launched once per logon, with their first window placed as
//! `general.startup_apps` says.
//!
//! Unlike a window rule, which applies to every window it matches, a
//! startup app's placement is spent on the first matching window after
//! its launch, so later windows of the same program open where the user
//! is.

use std::{
  path::{Path, PathBuf},
  time::{Duration, Instant},
};

use anyhow::Context;
use clap::Parser;
use tracing::{info, warn};
use wm_common::{InvokeCommand, StartupAppConfig};
use wm_platform::Error as PlatformError;

use crate::{
  commands::{general::parse_command, window::run_window_commands},
  models::WindowContainer,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// How often, and for how long, a launch is retried while Explorer's
/// desktop isn't up yet (the WM can start before it at logon).
const SHELL_RETRY_INTERVAL: Duration = Duration::from_secs(1);
const SHELL_RETRY_LIMIT: u32 = 90;

/// Startup apps launched and still waiting for their first window.
#[derive(Debug, Default)]
pub struct StartupApps {
  pending: Vec<PendingApp>,
}

#[derive(Debug)]
struct PendingApp {
  config: StartupAppConfig,
  deadline: Instant,
}

impl StartupApps {
  /// Drops apps whose window never came, logging each.
  pub fn prune_expired(&mut self) {
    let now = Instant::now();

    self.pending.retain(|app| {
      let is_live = app.deadline > now;
      if !is_live {
        warn!(
          "Startup app '{}' opened no matching window in {}s; it won't be \
           placed.",
          app.config.run, app.config.timeout_secs
        );
      }
      is_live
    });
  }

  /// Takes the first live pending app that `window` belongs to.
  fn claim(&mut self, window: &WindowContainer) -> Option<StartupAppConfig> {
    let properties = window.native_properties();
    let now = Instant::now();

    let index = self.pending.iter().position(|app| {
      app.deadline > now
        && app
          .config
          .match_window
          .iter()
          .any(|config| UserConfig::window_matches(config, &properties))
    })?;

    Some(self.pending.remove(index).config)
  }
}

/// Launches the configured startup apps, unless this logon session has
/// launched them already (e.g. the WM restarted for an update).
pub fn launch_startup_apps(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let apps = &config.value.general.startup_apps;
  if apps.is_empty() {
    return Ok(());
  }

  let session_file = session_file()?;
  let session = wm_platform::logon_session_id()?;
  let recorded = std::fs::read_to_string(&session_file).ok();

  if !is_new_logon(recorded.as_deref(), session) {
    info!("Startup apps already launched this logon session.");
    return Ok(());
  }

  if let Err(err) = std::fs::write(&session_file, session.to_string()) {
    warn!(
      "Unable to record startup apps' launch in {}: {err}",
      session_file.display()
    );
  }

  let home_dir =
    std::env::home_dir().context("Unable to get home directory.")?;

  for app in apps {
    let (program, args) = match parse_command(&app.run, state) {
      Ok(parsed) => parsed,
      Err(err) => {
        warn!("Skipping startup app: {err}");
        continue;
      }
    };

    state.startup_apps.pending.push(PendingApp {
      config: app.clone(),
      deadline: Instant::now() + Duration::from_secs(app.timeout_secs),
    });

    spawn_launch(program, args, home_dir.clone());
  }

  Ok(())
}

/// Places `window` as its startup app says, if it is the first window of
/// one waiting for it. Returns the window if it's still attached.
pub fn place_startup_app_window(
  window: WindowContainer,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<Option<WindowContainer>> {
  let Some(app) = state.startup_apps.claim(&window) else {
    return Ok(Some(window));
  };

  info!("Placing first window of startup app '{}': {window}", app.run);

  let commands = placement_args(&app, &window.id().to_string())
    .into_iter()
    .map(|args| {
      InvokeCommand::try_parse_from(std::iter::once("").chain(
        args.iter().map(String::as_str),
      ))
      .with_context(|| format!("Invalid placement command {args:?}."))
    })
    .collect::<anyhow::Result<Vec<_>>>()?;

  run_window_commands(window, &commands, state, config)
}

/// Arguments of the commands placing a startup app's window, in order.
fn placement_args(
  app: &StartupAppConfig,
  window_id: &str,
) -> Vec<Vec<String>> {
  let args = |parts: &[&str]| {
    parts.iter().map(|&part| part.to_string()).collect::<Vec<_>>()
  };

  let mut commands = Vec::new();

  match app.floating {
    Some(true) => commands.push(args(&["set-floating"])),
    Some(false) => commands.push(args(&["set-tiling"])),
    None => {}
  }

  if let Some(workspace) = &app.workspace {
    commands.push(args(&["move", "--workspace", workspace]));

    if !app.silent {
      commands.push(args(&["focus", "--workspace", workspace]));
      commands.push(args(&["focus", "--container-id", window_id]));
    }
  }

  commands
}

/// Whether `current` is a logon session other than the `recorded` one.
fn is_new_logon(recorded: Option<&str>, current: u64) -> bool {
  recorded.and_then(|text| text.trim().parse::<u64>().ok()) != Some(current)
}

/// File recording the logon session startup apps were last launched in.
fn session_file() -> anyhow::Result<PathBuf> {
  Ok(
    std::env::home_dir()
      .context("Unable to get home directory.")?
      .join(".glzr/glazewm/startup-apps.session"),
  )
}

/// Launches `program` off the WM's thread: the shell call blocks on
/// Explorer, which may still be starting.
fn spawn_launch(program: String, args: String, directory: PathBuf) {
  let spawned = std::thread::Builder::new()
    .name("startup-app".to_string())
    .spawn(move || launch_with_retry(&program, &args, &directory));

  if let Err(err) = spawned {
    warn!("Unable to start launcher thread: {err}");
  }
}

fn launch_with_retry(program: &str, args: &str, directory: &Path) {
  for attempt in 0..SHELL_RETRY_LIMIT {
    match wm_platform::launch_unelevated(program, args, directory) {
      Ok(()) => {
        info!("Launched startup app '{program}'.");
        return;
      }
      Err(PlatformError::ShellUnavailable(reason)) => {
        if attempt == 0 {
          warn!(
            "Can't launch '{program}' through Explorer yet ({reason}); \
             retrying."
          );
        }
        std::thread::sleep(SHELL_RETRY_INTERVAL);
      }
      Err(err) => {
        warn!("Failed to launch startup app '{program}': {err}");
        return;
      }
    }
  }

  warn!(
    "Gave up launching startup app '{program}': Explorer's desktop never \
     became available."
  );
}

#[cfg(test)]
mod tests {
  use wm_common::StartupAppConfig;

  use super::{is_new_logon, placement_args};

  fn app(
    workspace: Option<&str>,
    silent: bool,
    floating: Option<bool>,
  ) -> StartupAppConfig {
    StartupAppConfig {
      run: "spotify".to_string(),
      match_window: vec![],
      workspace: workspace.map(str::to_string),
      silent,
      floating,
      timeout_secs: 120,
    }
  }

  #[test]
  fn launches_once_per_logon() {
    assert!(is_new_logon(None, 7));
    assert!(is_new_logon(Some("6"), 7));
    assert!(is_new_logon(Some("garbage"), 7));
    assert!(!is_new_logon(Some("7\r\n"), 7));
  }

  #[test]
  fn a_silent_move_leaves_focus_alone() {
    assert_eq!(
      placement_args(&app(Some("5"), true, None), "id"),
      vec![vec!["move", "--workspace", "5"]]
    );
  }

  #[test]
  fn a_loud_move_follows_the_window() {
    assert_eq!(
      placement_args(&app(Some("2"), false, Some(true)), "id"),
      vec![
        vec!["set-floating"],
        vec!["move", "--workspace", "2"],
        vec!["focus", "--workspace", "2"],
        vec!["focus", "--container-id", "id"],
      ]
    );
  }

  #[test]
  fn tiles_without_moving() {
    assert_eq!(
      placement_args(&app(None, false, Some(false)), "id"),
      vec![vec!["set-tiling"]]
    );
  }

  #[test]
  fn every_placement_command_parses() {
    use clap::Parser;
    use wm_common::InvokeCommand;

    let id = uuid::Uuid::new_v4().to_string();
    for args in placement_args(&app(Some("2"), false, Some(true)), &id) {
      let argv = std::iter::once("").chain(args.iter().map(String::as_str));
      assert!(InvokeCommand::try_parse_from(argv).is_ok(), "{args:?}");
    }
  }
}
