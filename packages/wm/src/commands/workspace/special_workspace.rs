use anyhow::Context;

use super::{
  activate_workspace, focus_workspace, move_workspace_to_monitor,
};
use crate::{
  commands::window::move_window_to_workspace,
  models::{Monitor, WindowContainer, Workspace, WorkspaceTarget},
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::WmState,
};

/// Summons special workspace `name` (the first one if `None`) to the
/// focused monitor and focuses it, or goes back to the previous workspace
/// when it is already focused.
///
/// From another special workspace, it takes that one's place on the
/// monitor.
pub fn focus_special_workspace(
  name: Option<&str>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let name = config.special_workspace_name(name)?;
  let focused_workspace = state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No workspace is currently focused.")?;

  let target_name = toggle_target(&focused_workspace, &name, state)?;

  if target_name == name {
    let monitor = focused_workspace.monitor().context("No monitor.")?;
    summon_special_workspace(&name, &monitor, state, config)?;
  }

  focus_workspace(WorkspaceTarget::Name(target_name), state, config)
}

/// Moves `window` to special workspace `name` (the first one if `None`),
/// or back out of it to the previous workspace. Focus stays where it is.
pub fn move_window_to_special_workspace(
  window: WindowContainer,
  name: Option<&str>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let name = config.special_workspace_name(name)?;
  let workspace = window.workspace().context("No workspace.")?;
  let target_name = toggle_target(&workspace, &name, state)?;

  move_window_to_workspace(
    window,
    WorkspaceTarget::Name(target_name),
    state,
    config,
  )
}

/// Name of the workspace a toggle of special workspace `special_name`
/// from `workspace` goes to: out of it to the workspace before it, else
/// into it.
fn toggle_target(
  workspace: &Workspace,
  special_name: &str,
  state: &WmState,
) -> anyhow::Result<String> {
  if workspace.config().name != special_name {
    return Ok(special_name.to_string());
  }

  let monitor = workspace.monitor().context("No monitor.")?;
  state
    .workspace_before_special(&monitor)
    .context("No workspace to go back to from the special workspace.")
}

/// Activates special workspace `name` on `monitor`, or moves it there
/// from another monitor.
pub fn summon_special_workspace(
  name: &str,
  monitor: &Monitor,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  match state.workspace_by_name(name) {
    None => {
      activate_workspace(Some(name), Some(monitor.clone()), state, config)
    }
    Some(workspace)
      if workspace
        .monitor()
        .is_some_and(|other| other.id() != monitor.id()) =>
    {
      move_workspace_to_monitor(&workspace, monitor, state, config)
    }
    Some(_) => Ok(()),
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{
    Layout, ParsedConfig, SpecialWorkspaceConfig, WorkspaceSwitchDirection,
  };
  use wm_platform::Rect;

  use super::{focus_special_workspace, move_window_to_special_workspace};
  use crate::{
    commands::{
      container::set_focused_descendant, window::move_window_to_workspace,
      workspace::focus_workspace,
    },
    models::{
      Container, Monitor, TilingWindow, Workspace, WorkspaceTarget,
    },
    test_utils::{
      mock_workspace_configs, MOCK_MONITOR_HEIGHT, MOCK_MONITOR_WIDTH,
    },
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  /// Config declaring workspaces "1" and "2".
  fn config() -> UserConfig {
    UserConfig::from_parsed(ParsedConfig {
      workspaces: mock_workspace_configs(&["1", "2"]),
      ..ParsedConfig::default()
    })
  }

  /// Two side-by-side monitors showing "1" (holding `window`, if any) and
  /// "2", with "1" focused.
  fn two_monitors(
    window: Option<&TilingWindow>,
  ) -> (WmState, Monitor, Monitor) {
    let first = Workspace::mock()
      .name("1".to_string())
      .tiling_containers(
        window
          .map(|window| window.clone().into())
          .into_iter()
          .collect(),
      )
      .call();
    let left = Monitor::mock().workspaces(vec![first.clone()]).call();

    let bounds = Rect::from_xy(
      MOCK_MONITOR_WIDTH,
      0,
      MOCK_MONITOR_WIDTH,
      MOCK_MONITOR_HEIGHT,
    );
    let right = Monitor::mock()
      .bounds(bounds.clone())
      .working_area(bounds)
      .workspaces(vec![Workspace::mock().name("2".to_string()).call()])
      .call();

    let state = WmState::mock(vec![left.clone(), right.clone()]);
    let focus_target: Container =
      window.map_or_else(|| first.into(), |window| window.clone().into());
    set_focused_descendant(&focus_target, None);

    (state, left, right)
  }

  fn focused_workspace(state: &WmState) -> Workspace {
    state
      .focused_container()
      .and_then(|focused| focused.workspace())
      .expect("focused workspace")
  }

  #[test]
  fn focus_toggles_into_the_special_workspace_and_back() {
    let config = config();
    let (mut state, left, _) = two_monitors(None);

    focus_special_workspace(None, &mut state, &config).unwrap();
    let special = focused_workspace(&state);
    assert!(special.is_special());
    assert_eq!(special.config().name, "special");
    assert_eq!(special.layout(), Layout::Scrolling);
    assert_eq!(special.monitor().map(|m| m.id()), Some(left.id()));
    assert_eq!(state.recent_workspace_name.as_deref(), Some("1"));

    focus_special_workspace(None, &mut state, &config).unwrap();
    assert_eq!(focused_workspace(&state).config().name, "1");
    assert_eq!(
      state.recent_workspace_name.as_deref(),
      Some("1"),
      "the special workspace is never recent"
    );
  }

  #[test]
  fn focus_summons_the_special_workspace_to_the_focused_monitor() {
    let config = config();
    let (mut state, left, right) = two_monitors(None);

    focus_special_workspace(None, &mut state, &config).unwrap();
    focus_workspace(
      WorkspaceTarget::Name("2".to_string()),
      &mut state,
      &config,
    )
    .unwrap();
    assert_eq!(focused_workspace(&state).config().name, "2");

    focus_special_workspace(None, &mut state, &config).unwrap();
    let special = focused_workspace(&state);
    assert!(special.is_special());
    assert_eq!(special.monitor().map(|m| m.id()), Some(right.id()));
    assert_eq!(
      left
        .displayed_workspace()
        .map(|workspace| workspace.config().name)
        .as_deref(),
      Some("1")
    );

    // Back to what this monitor showed before.
    focus_special_workspace(None, &mut state, &config).unwrap();
    assert_eq!(focused_workspace(&state).config().name, "2");
  }

  #[test]
  fn move_sends_a_window_to_the_special_workspace_and_back() {
    let config = config();
    let window = TilingWindow::mock().call();
    let (mut state, _, _) = two_monitors(Some(&window));

    move_window_to_special_workspace(
      window.clone().into(),
      None,
      &mut state,
      &config,
    )
    .unwrap();
    let special = window.workspace().expect("workspace");
    assert!(special.is_special());
    assert_eq!(
      focused_workspace(&state).config().name,
      "1",
      "focus stays"
    );

    move_window_to_special_workspace(
      window.clone().into(),
      None,
      &mut state,
      &config,
    )
    .unwrap();
    assert_eq!(
      window.workspace().map(|w| w.config().name).as_deref(),
      Some("1")
    );
  }

  #[test]
  fn summoning_rises_from_below_and_leaving_sinks_back() {
    let config = config();
    let (mut state, _, _) = two_monitors(None);
    let slide = |state: &WmState| {
      (
        state.pending_sync.workspace_switch_direction(),
        state.pending_sync.workspace_switch_axis().clone(),
      )
    };

    focus_special_workspace(None, &mut state, &config).unwrap();
    assert_eq!(slide(&state), (1, WorkspaceSwitchDirection::Vertical));

    state.pending_sync.clear();
    focus_special_workspace(None, &mut state, &config).unwrap();
    assert_eq!(slide(&state), (-1, WorkspaceSwitchDirection::Vertical));
  }

  /// Config declaring workspaces "1" and "2", and special workspaces "a"
  /// and "b".
  fn two_specials_config() -> UserConfig {
    UserConfig::from_parsed(ParsedConfig {
      workspaces: mock_workspace_configs(&["1", "2"]),
      special_workspaces: vec![
        SpecialWorkspaceConfig {
          name: "a".to_string(),
          ..SpecialWorkspaceConfig::default()
        },
        SpecialWorkspaceConfig {
          name: "b".to_string(),
          layout: Layout::Dwindle,
          ..SpecialWorkspaceConfig::default()
        },
      ],
      ..ParsedConfig::default()
    })
  }

  #[test]
  fn a_named_special_workspace_replaces_the_shown_one() {
    let config = two_specials_config();
    let (mut state, left, _) = two_monitors(None);
    let shown = |state: &WmState| focused_workspace(state).config().name;

    focus_special_workspace(None, &mut state, &config).unwrap();
    assert_eq!(shown(&state), "a", "no name is the first");

    focus_special_workspace(Some("b"), &mut state, &config).unwrap();
    let special = focused_workspace(&state);
    assert_eq!(special.config().name, "b");
    assert!(special.is_special());
    assert_eq!(special.layout(), Layout::Dwindle);
    assert_eq!(special.monitor().map(|m| m.id()), Some(left.id()));
    assert!(state.workspace_by_name("a").is_none(), "empty, so removed");

    // Back to the regular workspace, not to "a".
    focus_special_workspace(Some("b"), &mut state, &config).unwrap();
    assert_eq!(shown(&state), "1");
    assert_eq!(state.recent_workspace_name.as_deref(), Some("1"));

    assert!(
      focus_special_workspace(Some("c"), &mut state, &config).is_err()
    );
    assert_eq!(shown(&state), "1");
  }

  #[test]
  fn move_toggles_a_window_per_named_special_workspace() {
    let config = two_specials_config();
    let window = TilingWindow::mock().call();
    let (mut state, _, _) = two_monitors(Some(&window));
    let workspace_of =
      |window: &TilingWindow| window.workspace().map(|w| w.config().name);
    let move_to = |name: Option<&str>, state: &mut WmState| {
      move_window_to_special_workspace(
        window.clone().into(),
        name,
        state,
        &config,
      )
      .unwrap();
    };

    move_to(Some("b"), &mut state);
    assert_eq!(workspace_of(&window).as_deref(), Some("b"));

    // Into another special workspace, then back out of it.
    move_to(None, &mut state);
    assert_eq!(workspace_of(&window).as_deref(), Some("a"));
    move_to(Some("a"), &mut state);
    assert_eq!(workspace_of(&window).as_deref(), Some("1"));
  }

  /// What a window rule running `move --workspace special` does, on every
  /// event it matches.
  #[test]
  fn moving_by_name_to_the_special_workspace_is_idempotent() {
    let config = config();
    let window = TilingWindow::mock().call();
    let (mut state, _, _) = two_monitors(Some(&window));

    for _ in 0..2 {
      move_window_to_workspace(
        window.clone().into(),
        WorkspaceTarget::Name("special".to_string()),
        &mut state,
        &config,
      )
      .unwrap();
      assert!(window.workspace().is_some_and(|w| w.is_special()));
    }
  }
}
