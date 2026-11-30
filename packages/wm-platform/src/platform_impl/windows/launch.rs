use std::{mem::ManuallyDrop, path::Path};

use windows::{
  core::{ComInterface, BSTR},
  Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{
      GetTokenInformation, TokenElevation, TokenStatistics, TOKEN_QUERY,
      TOKEN_STATISTICS,
    },
    System::{
      Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch,
        IServiceProvider,
        CLSCTX_ALL, COINIT_APARTMENTTHREADED,
      },
      Threading::{GetCurrentProcess, OpenProcessToken},
      Variant::{
        VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR,
        VT_EMPTY, VT_I4,
      },
    },
    UI::{
      Shell::{
        IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
        ShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP,
        SWFO_NEEDDISPATCH,
      },
      WindowsAndMessaging::SW_SHOWNORMAL,
    },
  },
};

use super::token_flag;

/// Whether the WM's own process runs elevated.
pub(crate) fn is_current_process_elevated() -> bool {
  // SAFETY: No preconditions; the pseudo handle needs no closing.
  token_flag(unsafe { GetCurrentProcess() }, TokenElevation) == Some(true)
}

/// Identifier of the logon session the WM runs in, unique until reboot.
pub(crate) fn logon_session_id() -> crate::Result<u64> {
  let mut token = HANDLE::default();
  // SAFETY: `token` outlives the call; the pseudo handle needs no closing.
  unsafe {
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)
  }?;

  let mut statistics = TOKEN_STATISTICS::default();
  let mut length = 0u32;
  // SAFETY: `statistics` outlives the call, and its size is passed along.
  #[allow(clippy::cast_possible_truncation)]
  let result = unsafe {
    GetTokenInformation(
      token,
      TokenStatistics,
      Some((&raw mut statistics).cast()),
      std::mem::size_of::<TOKEN_STATISTICS>() as u32,
      &raw mut length,
    )
  };

  // SAFETY: `token` was opened above.
  let _ = unsafe { CloseHandle(token) };
  result?;

  let luid = statistics.AuthenticationId;
  #[allow(clippy::cast_sign_loss)]
  Ok((u64::from(luid.HighPart as u32) << 32) | u64::from(luid.LowPart))
}

/// Launches `program` through Explorer, so it runs with Explorer's token
/// rather than the WM's.
///
/// An elevated WM would otherwise pass its elevation on to every program
/// it starts. Asking the desktop's shell view to run it (the
/// `IShellDispatch2::ShellExecute` of Explorer's own process) is the
/// documented way out, with no stored credentials or token juggling.
///
/// Fails with `Error::ShellUnavailable` (naming the step) while Explorer's desktop isn't up
/// yet, e.g. right after logon; callers retry.
pub(crate) fn launch_via_shell(
  program: &str,
  args: &str,
  directory: &Path,
) -> crate::Result<()> {
  // SAFETY: Balanced by `CoUninitialize` below, on this same thread. The
  // COM objects are all dropped inside `shell_execute` before it runs.
  unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }?;
  let result = shell_execute(program, args, directory);
  // SAFETY: Paired with the successful `CoInitializeEx` above.
  unsafe { CoUninitialize() };
  result
}

fn shell_execute(
  program: &str,
  args: &str,
  directory: &Path,
) -> crate::Result<()> {
  let shell_dispatch = desktop_shell_dispatch()?;

  // SAFETY: Every `VARIANT` is owned and outlives the call.
  unsafe {
    shell_dispatch.ShellExecute(
      &BSTR::from(program),
      bstr_variant(args),
      bstr_variant(&directory.to_string_lossy()),
      empty_variant(),
      i4_variant(SW_SHOWNORMAL.0),
    )
  }?;

  Ok(())
}

/// The `IShellDispatch2` behind the desktop window's shell view.
fn desktop_shell_dispatch() -> crate::Result<IShellDispatch2> {
  let unavailable = |step: &'static str| {
    move |err: windows::core::Error| {
      crate::Error::ShellUnavailable(format!("{step}: {err}"))
    }
  };

  // SAFETY: Plain COM calls on interfaces owned by this function. A
  // missing desktop is reported, not dereferenced.
  unsafe {
    let shell_windows: IShellWindows =
      CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
        .map_err(unavailable("ShellWindows"))?;

    // The desktop is found by its location, `CSIDL_DESKTOP` (0) as a
    // `VT_I4`; an empty location matches no window.
    let location = i4_variant(0);
    let root = empty_variant();
    let mut hwnd = 0i32;
    let mut dispatch = None;
    shell_windows
      .FindWindowSW(
        &raw const location,
        &raw const root,
        SWC_DESKTOP,
        &raw mut hwnd,
        SWFO_NEEDDISPATCH,
        &raw mut dispatch,
      )
      .map_err(unavailable("FindWindowSW"))?;

    let provider: IServiceProvider = dispatch
      .ok_or_else(|| {
        crate::Error::ShellUnavailable("no desktop window".to_string())
      })?
      .cast()
      .map_err(unavailable("IServiceProvider"))?;

    let browser: IShellBrowser = provider
      .QueryService(&SID_STopLevelBrowser)
      .map_err(unavailable("SID_STopLevelBrowser"))?;

    let view = browser
      .QueryActiveShellView()
      .map_err(unavailable("QueryActiveShellView"))?;
    // Asked for as `IDispatch` first: the view hands out no
    // `IShellFolderViewDual` directly (`E_NOINTERFACE`).
    let folder_view: IShellFolderViewDual = view
      .GetItemObject::<IDispatch>(SVGIO_BACKGROUND)
      .map_err(unavailable("GetItemObject"))?
      .cast()
      .map_err(unavailable("IShellFolderViewDual"))?;

    Ok(folder_view.Application()?.cast()?)
  }
}

fn variant(vt: VARENUM, value: VARIANT_0_0_0) -> VARIANT {
  VARIANT {
    Anonymous: VARIANT_0 {
      Anonymous: ManuallyDrop::new(VARIANT_0_0 {
        vt,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: value,
      }),
    },
  }
}

fn empty_variant() -> VARIANT {
  VARIANT::default()
}

fn i4_variant(value: i32) -> VARIANT {
  variant(VT_I4, VARIANT_0_0_0 { lVal: value })
}

/// A `VT_BSTR` variant. Its string is leaked: these variants are passed
/// by value into a single call, and `VARIANT` in this `windows` version
/// has no `Drop` to free it. The strings are a few command-line bytes per
/// launch, at most once per configured app per logon.
fn bstr_variant(value: &str) -> VARIANT {
  if value.is_empty() {
    return variant(VT_EMPTY, VARIANT_0_0_0::default());
  }

  variant(
    VT_BSTR,
    VARIANT_0_0_0 {
      bstrVal: ManuallyDrop::new(BSTR::from(value)),
    },
  )
}
