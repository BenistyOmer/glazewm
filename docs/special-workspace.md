# Special workspaces

Scratch workspaces for parking windows you want close at hand but out of
the way, like Hyprland's `special:<name>`. You can have several, each
with its own name and layout, shared by all monitors. Summoning one pulls
it onto the focused monitor, and leaving it takes you back to the
workspace you were on.

They work like any other workspace (tiling, stacks, floating windows,
layouts), with these differences:

- They are configured in their own `special_workspaces` section, not in
  `workspaces`.
- Workspace cycling (`--next-active-workspace`, `--prev-workspace`,
  `--next-active-workspace-on-monitor`, `--next-empty-workspace` and so on)
  skips them. Cycling from inside one goes to the first workspace (next)
  or the last one (previous).
- They are never remembered as the recent workspace, so
  `focus --recent-workspace` and `toggle_workspace_on_refocus` work as if
  they weren't there.
- They always sort after every other workspace, in config order.
- Like a dynamic workspace, one is removed once it is empty and you
  leave it.
- `update-workspace-config` can't change them. Edit the config instead.

## Config

```yaml
special_workspaces:
  # Name to address it by (e.g. `focus --special-workspace=special` or
  # `focus --workspace special`). Must be unique, not numeric, and not
  # the name of a workspace in `workspaces`.
  - name: "special"

    # Name shown for it (e.g. in the overview). Defaults to `name`.
    # display_name: "Scratch"

    # Its layout: "scrolling" (default), "split" or "dwindle".
    layout: "scrolling"

  - name: "music"
    layout: "dwindle"
```

The first one is the default: commands without a name go to it. Without
either section there is one, named `special`, with the scrolling layout.

The older single form is still read, as the first special workspace
(before any in `special_workspaces`):

```yaml
special_workspace:
  name: "special"
  layout: "scrolling"
```

A config with an invalid or repeated name fails to load (or to reload).

## Commands

The name goes after `=` (`--special-workspace=music`); without one, the
first special workspace is meant.

| Command | Behaviour |
| --- | --- |
| `focus --special-workspace[=<name>]` (`alt+-` in the sample config) | If that special workspace isn't focused, move it to the focused monitor (creating it if needed) and focus it. If it is focused, go back to the workspace this monitor showed most recently before it, or else to the recent workspace. |
| `move --special-workspace[=<name>]` (`alt+shift+-` in the sample config) | Move the focused window to that special workspace, keeping focus where it is. If the window is already in it, move the window back to the workspace `focus --special-workspace=<name>` would return to. |

Summoning one special workspace while another is shown on the monitor
replaces it, and leaving the new one goes back to the regular workspace
shown before either, not to the other special workspace. Moving a window
from one special workspace to another works the same way: it goes in;
only moving it to the one it is already in sends it back.

Moving a window to an inactive special workspace creates it on the
focused monitor. If it is already active on another monitor, the window
goes there and the special workspace stays put until you summon it.

With the `slide` workspace-switch style, a special workspace slides up
from below the others when summoned and back down when you leave it,
whatever the configured `direction`.

## Window rules

To open an app on a special workspace, use `move --workspace <name>` in
a window rule. Unlike `move --special-workspace`, it doesn't toggle, so it
leaves a window that is already there in place:

```yaml
window_rules:
  - commands: ["move --workspace music"]
    match:
      - window_process: { equals: "Spotify" }
```

## IPC

Workspaces carry an `isSpecial` flag in query responses and events,
`true` for every special workspace; `name` says which one it is.

## Overview

The overview shows each special workspace on every monitor, set apart
from the other workspaces. See [Overview](./overview.md#special-workspace).
