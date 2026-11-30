# Startup apps

`general.startup_apps` launches programs once per logon and places the
**first** window of each, the way Hyprland's `exec-once = [workspace 2 silent] app`
does. Later windows of the same program open wherever you are, since no
window rule is involved.

```yaml
general:
  startup_apps:
    - run: "%LOCALAPPDATA%/Discord/Update.exe --processStart Discord.exe"
      match:
        - window_process: { equals: "Discord" }
          window_title: { not_regex: "Updater" }
      workspace: "1"
      silent: true
```

| Option         | Default | What it does                                                                                       |
| -------------- | ------- | -------------------------------------------------------------------------------------------------- |
| `run`          |         | Command line, as `shell-exec` takes it (env vars in `%...%` are expanded).                          |
| `match`        |         | Which windows are the app's, same format as a window rule's `match`.                                |
| `workspace`    | unset   | Workspace to move the first window to.                                                             |
| `silent`       | `false` | Move it without following it. Off, focus goes to that workspace and window, like `move` + `focus`. |
| `floating`     | unset   | `true` floats it, `false` tiles it; unset leaves it as it would open anyway.                       |
| `timeout_secs` | `120`   | How long to wait for the window after launch before giving up.                                     |

Notes:

- **Once per logon.** The logon session is recorded in
  `~/.glzr/glazewm/startup-apps.session`, so restarting the WM (a config
  change, an update) never launches them again. Delete that file to launch
  them on the next start.
- **Unelevated.** When the WM runs elevated, apps are launched through
  Explorer, so they don't inherit admin rights. If Explorer isn't up yet at
  logon, the launch is retried for up to 90s.
- **Matched by window, not process ID.** Launchers such as Discord's
  `Update.exe` start the real app as another process, so `match` names the
  app's window. Exclude splash or updater windows, which would otherwise be
  taken as the first window.
- Stacked windows (`stack.auto_stack`) keep the place their stack gives them.
- Turn off the app's own "launch at startup" setting, or it starts twice.
