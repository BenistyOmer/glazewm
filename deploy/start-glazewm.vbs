' Start menu launcher: runs GlazeWM through its elevated logon task, so it is
' the same elevated instance as at logon. Does nothing if it is already running.
CreateObject("WScript.Shell").Run "schtasks.exe /run /tn ""GlazeWM-Elevated""", 0, False
