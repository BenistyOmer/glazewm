<#
.SYNOPSIS
  Builds GlazeWM from this repo and installs it as the only GlazeWM on this PC.

.DESCRIPTION
  Installs to C:\Program Files\glzr.io\GlazeWM, the same place the official
  installer used, so the Start menu entry, the logon task and the `glazewm`
  CLI on PATH always run what was deployed last. If the new build doesn't
  come up healthy, the previous install is put back automatically.

.EXAMPLE
  deploy.ps1                  # Pull origin/main, build, install, restart.
  deploy.ps1 -Ref feat/thing  # Same, for a branch (or a tag/commit).
  deploy.ps1 -Local           # Build the working tree as it is, no git.
  deploy.ps1 -Rollback        # Put the previous install back.
  deploy.ps1 -Status          # Show what is installed and running.
#>
param(
  [string]$Ref = 'main',
  [switch]$Local,
  [switch]$Rollback,
  [switch]$Status
)

$ErrorActionPreference = 'Continue'
$Repo = Split-Path -Parent $PSScriptRoot
$Install = 'C:\Program Files\glzr.io\GlazeWM'
$Prev = "$Install.prev"
$TaskName = 'GlazeWM-Elevated'
$StartMenuLnk = 'C:\ProgramData\Microsoft\Windows\Start Menu\Programs\GlazeWM.lnk'
$ErrorsLog = Join-Path $env:USERPROFILE '.glzr\glazewm\errors.log'

function Say([string]$m) { Write-Host "[deploy] $m" -ForegroundColor Cyan }
function Fail([string]$m) { Write-Host "[deploy] FAILED: $m" -ForegroundColor Red; exit 1 }

# Writing to Program Files and the elevated logon task both need admin.
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
  [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
  $fwd = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-NoExit', '-File', "`"$PSCommandPath`"", '-Ref', $Ref)
  if ($Local) { $fwd += '-Local' }
  if ($Rollback) { $fwd += '-Rollback' }
  if ($Status) { $fwd += '-Status' }
  Start-Process powershell -Verb RunAs -ArgumentList $fwd
  exit
}

# Sends one IPC message to the running WM. Returns the parsed response, or
# $null when the WM isn't reachable or doesn't answer in time.
function Invoke-Glz([string]$Msg, [int]$TimeoutSec = 4) {
  $ws = New-Object System.Net.WebSockets.ClientWebSocket
  $ct = [Threading.CancellationToken]::None
  try {
    if (-not $ws.ConnectAsync([Uri]'ws://127.0.0.1:6123', $ct).Wait(2000)) { return $null }
    $bytes = [Text.Encoding]::UTF8.GetBytes($Msg)
    [void]$ws.SendAsync([ArraySegment[byte]]$bytes, 'Text', $true, $ct).Wait(2000)
    $buf = New-Object byte[] 262144
    $out = ''
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ($ws.State -eq 'Open') {
      $t = $ws.ReceiveAsync([ArraySegment[byte]]$buf, $ct)
      while (-not $t.Wait(250)) { if ((Get-Date) -gt $deadline) { return $null } }
      if ($t.Result.MessageType -eq 'Close') { return $null }
      $out += [Text.Encoding]::UTF8.GetString($buf, 0, $t.Result.Count)
      if ($t.Result.EndOfMessage) {
        if ($out -match '"messageType"\s*:\s*"client_response"') { return ($out | ConvertFrom-Json) }
        $out = ''
      }
    }
    return $null
  } catch {
    return $null
  } finally {
    $ws.Dispose()
  }
}

function Get-GlzProcess {
  Get-CimInstance Win32_Process -Filter "Name='glazewm.exe'" -ErrorAction SilentlyContinue
}

function Stop-Glz {
  if (-not (Get-GlzProcess)) { return }
  Say 'Stopping GlazeWM (wm-exit, so windows are given back cleanly)...'
  [void](Invoke-Glz 'command wm-exit' 3)
  $deadline = (Get-Date).AddSeconds(10)
  while ((Get-Process glazewm -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
  }
  if (Get-Process glazewm -ErrorAction SilentlyContinue) {
    Say 'It did not exit in time; killing it (the watcher restores hidden windows).'
    Get-Process glazewm -ErrorAction SilentlyContinue | Stop-Process -Force
  }
  # Let the watcher finish its own cleanup before the files are replaced.
  $deadline = (Get-Date).AddSeconds(5)
  while ((Get-Process glazewm-watcher -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
  }
  Get-Process glazewm, glazewm-watcher -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Milliseconds 500
  $task = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
  if ($task -and $task.State -eq 'Running') { Stop-ScheduledTask -TaskName $TaskName }
}

# Starts the WM through the elevated logon task (so it runs in the desktop
# session and above elevated games), then checks it is healthy.
function Start-Glz {
  Say 'Starting GlazeWM via the logon task...'
  Start-ScheduledTask -TaskName $TaskName
  $deadline = (Get-Date).AddSeconds(25)
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 500
    $r = Invoke-Glz 'query monitors' 3
    if ($r -and $r.success) {
      # A build that dies right after starting is not healthy either.
      Start-Sleep -Seconds 3
      $p = Get-GlzProcess
      if ($p -and $p.ExecutablePath -eq "$Install\glazewm.exe") { return $true }
      return $false
    }
  }
  return $false
}

# Makes the task, Start menu entry and PATH point at the install. Idempotent.
function Set-Integration {
  $action = New-ScheduledTaskAction -Execute "$Install\glazewm.exe" -Argument 'start' -WorkingDirectory $Install
  $task = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
  if ($task) {
    $cur = $task.Actions | Select-Object -First 1
    if ($cur.Execute -ne $action.Execute -or $cur.Arguments -ne $action.Arguments) {
      Set-ScheduledTask -TaskName $TaskName -Action $action | Out-Null
      Say "Logon task now runs $Install\glazewm.exe"
    }
  } else {
    # Not $env:USERDOMAIN: on a workgroup PC it is WORKGROUP, which has no SID.
    $acct = "$env:COMPUTERNAME\$env:USERNAME"
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $acct
    $trigger.Delay = 'PT5S'
    $principal = New-ScheduledTaskPrincipal -UserId $acct -LogonType Interactive -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew `
      -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -Principal $principal `
      -Settings $settings -Force | Out-Null
    Say "Registered logon task $TaskName"
  }

  # The Start menu entry runs the same elevated task, so there is never a
  # second, non-elevated instance.
  $wsh = New-Object -ComObject WScript.Shell
  $lnk = $wsh.CreateShortcut($StartMenuLnk)
  $lnk.TargetPath = "$env:SystemRoot\System32\wscript.exe"
  $lnk.Arguments = "`"$Install\start-glazewm.vbs`""
  $lnk.IconLocation = "$Install\glazewm.exe,0"
  $lnk.WorkingDirectory = $Install
  $lnk.Description = 'GlazeWM (our build)'
  $lnk.Save()

  $machinePath = [Environment]::GetEnvironmentVariable('Path', 'Machine')
  $cli = "$Install\cli"
  $parts = $machinePath -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $cli) -and ($_ -notmatch 'glzr\.io\\GlazeWM') }
  $newPath = (@($parts) + $cli) -join ';'
  if ($newPath -ne $machinePath) {
    [Environment]::SetEnvironmentVariable('Path', $newPath, 'Machine')
    Say "PATH: $cli"
  }
}

function Restore-Prev {
  if (-not (Test-Path "$Prev\glazewm.exe")) { Fail 'No previous install to roll back to.' }
  Stop-Glz
  Copy-Item "$Prev\*" $Install -Recurse -Force
  if (Start-Glz) { Say 'Previous build restored and running.' } else { Fail 'Previous build did not start either. Check errors.log.' }
}

function Show-Status {
  Say "Installed: $(Get-Content "$Install\VERSION.txt" -ErrorAction SilentlyContinue)"
  if (Test-Path "$Prev\VERSION.txt") { Say "Previous:  $(Get-Content "$Prev\VERSION.txt")" }
  $p = Get-GlzProcess
  if ($p) { Say "Running:   $($p.ExecutablePath) (pid $($p.ProcessId))" } else { Say 'Running:   not running' }
  $t = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
  if ($t) { Say "Task:      $($t.State) -> $($t.Actions[0].Execute) $($t.Actions[0].Arguments)" }
}

if ($Status) { Show-Status; exit 0 }
if ($Rollback) { Restore-Prev; Show-Status; exit 0 }

# --- Build ---------------------------------------------------------------
Push-Location $Repo
try {
  if (-not $Local) {
    if (git status --porcelain) { Fail 'Uncommitted changes in the repo. Commit them, or deploy with -Local.' }
    Say "Fetching origin and checking out $Ref..."
    git fetch origin --prune
    if ($LASTEXITCODE) { Fail 'git fetch failed.' }
    git show-ref --verify --quiet "refs/remotes/origin/$Ref"
    if ($LASTEXITCODE -eq 0) {
      git show-ref --verify --quiet "refs/heads/$Ref"
      if ($LASTEXITCODE -eq 0) {
        git checkout $Ref
        if ($LASTEXITCODE) { Fail "git checkout $Ref failed." }
        git merge --ff-only "origin/$Ref"
        if ($LASTEXITCODE) { Fail "Local $Ref has diverged from origin/$Ref. Sort it out by hand." }
      } else {
        git checkout -b $Ref --track "origin/$Ref"
        if ($LASTEXITCODE) { Fail "git checkout $Ref failed." }
      }
    } else {
      git checkout --detach $Ref
      if ($LASTEXITCODE) { Fail "Unknown ref: $Ref" }
    }
  }

  $sha = (git rev-parse --short HEAD)
  $branch = (git rev-parse --abbrev-ref HEAD)
  $dirty = if (git status --porcelain) { ' +local changes' } else { '' }

  $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
  if (-not $cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
  Say "Building $branch @ $sha$dirty..."
  & $cargo build --release -p wm -p wm-cli -p wm-watcher
  if ($LASTEXITCODE) { Fail 'cargo build failed. Nothing was installed; the running GlazeWM is untouched.' }
} finally {
  Pop-Location
}

$out = Join-Path $Repo 'target\release'
foreach ($f in 'glazewm.exe', 'glazewm-cli.exe', 'glazewm-watcher.exe') {
  if (-not (Test-Path "$out\$f")) { Fail "Build output missing: $f" }
}

# --- Install -------------------------------------------------------------
New-Item -ItemType Directory -Force -Path "$Install\cli" | Out-Null
if (Test-Path "$Install\glazewm.exe") {
  Remove-Item $Prev -Recurse -Force -ErrorAction SilentlyContinue
  Copy-Item $Install $Prev -Recurse -Force
}

$logSize = if (Test-Path $ErrorsLog) { (Get-Item $ErrorsLog).Length } else { 0 }
Stop-Glz

Say "Installing to $Install..."
Copy-Item "$out\glazewm.exe" "$Install\glazewm.exe" -Force
Copy-Item "$out\glazewm-watcher.exe" "$Install\glazewm-watcher.exe" -Force
Copy-Item "$out\glazewm-cli.exe" "$Install\cli\glazewm.exe" -Force
Copy-Item "$PSScriptRoot\start-glazewm.vbs" "$Install\start-glazewm.vbs" -Force
Copy-Item "$Repo\resources\assets\icon.ico" "$Install\icon.ico" -Force
"$branch @ $sha$dirty, built $(Get-Date -Format 'yyyy-MM-dd HH:mm')" | Set-Content "$Install\VERSION.txt" -Encoding ASCII

Set-Integration

if (Start-Glz) {
  Say "OK: $branch @ $sha$dirty is installed and running."
} else {
  Say 'New build is not healthy. Rolling back...'
  if (Test-Path $ErrorsLog) {
    $log = Get-Item $ErrorsLog
    if ($log.Length -gt $logSize) {
      Say 'New errors.log entries:'
      Get-Content $ErrorsLog -Tail 20 | ForEach-Object { Write-Host "  $_" }
    }
  }
  Restore-Prev
  Fail "$branch @ $sha did not start; the previous build is back."
}
Show-Status
