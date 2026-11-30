use std::path::Path;

use crate::platform_impl;

/// Whether the WM's own process runs elevated.
#[must_use]
pub fn is_elevated() -> bool {
  platform_impl::is_current_process_elevated()
}

/// Identifier of the current logon session, the same for every process
/// of it and different after the user logs on again.
///
/// # Errors
///
/// Returns an error if the process token can't be queried.
pub fn logon_session_id() -> crate::Result<u64> {
  platform_impl::logon_session_id()
}

/// Launches `program` with `args` as the signed-in user, unelevated, by
/// asking the shell to run it.
///
/// Blocks on Explorer, so call it off the WM's thread.
///
/// # Errors
///
/// Returns [`crate::Error::ShellUnavailable`] while Explorer's desktop is
/// not up yet, and other errors if the launch itself fails.
pub fn launch_unelevated(
  program: &str,
  args: &str,
  directory: &Path,
) -> crate::Result<()> {
  platform_impl::launch_via_shell(program, args, directory)
}
