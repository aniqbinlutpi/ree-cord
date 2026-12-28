# Installs ree-cord, records with the installed app, and uninstalls it.
# Covers the screen for a few seconds and uses the real keyboard.
# usage: powershell -File scripts/test_installer.ps1      (run in the project folder)
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ree-cord'
if (Test-Path $key) { throw 'ree-cord is already installed; this test would remove it' }
$setup = (Get-ChildItem target\release\bundle\nsis\*-setup.exe | Sort-Object LastWriteTime)[-1].FullName
$dir = "$PWD\target\installed"
$recordings = "$PWD\target\installed-recordings"
Remove-Item -Recurse -Force $dir, $recordings -ErrorAction SilentlyContinue
$script:failed = $false
function Check($text, $passed) {
  if ($passed) { "PASS $text" } else { "FAIL $text"; $script:failed = $true }
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type 'using System; using System.Runtime.InteropServices; public static class K { [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e); }'

$p = Start-Process $setup -ArgumentList "/S /D=$dir" -PassThru -Wait
Check "installing without questions (exit code $($p.ExitCode))" ($p.ExitCode -eq 0)
$size = (Get-ChildItem -Recurse $dir | Measure-Object Length -Sum).Sum / 1MB
Check "program, ffmpeg and licenses are there ($([int]$size) MB)" (-not ('ree-cord-app.exe', 'uninstall.exe', 'ffmpeg\ffmpeg.exe', 'ffmpeg\LICENSE.txt', 'LICENSE.txt', 'THIRD-PARTY-LICENSES.txt' | Where-Object { -not (Test-Path "$dir\$_") }))
Check 'it is listed under installed apps' (Test-Path $key)
$menu = Get-ChildItem -Recurse ([Environment]::GetFolderPath('Programs')) -Filter 'ree-cord*.lnk'
Check 'it is in the Start menu' ([bool]$menu)
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$dir\ree-cord-app.exe"))
Check 'it is not the test build' (-not $text.Contains('REE_CORD_TEST_PORT'))

# Only Windows' own programs are on the PATH.
$path = $env:Path
$env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
Check 'no other ffmpeg can be found' (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue))
$app = Start-Process "$dir\ree-cord-app.exe" -ArgumentList "--recordings `"$recordings`"" -PassThru
$cover = $null
try {
  $A = [Windows.Automation.AutomationElement]; $T = [Windows.Automation.TreeScope]
  function Find($name, $seconds) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
      $app.Refresh()
      if ($app.MainWindowHandle -ne 0) {
        $window = $A::FromHandle($app.MainWindowHandle)
        $found = $window.FindFirst($T::Descendants, (New-Object Windows.Automation.PropertyCondition $A::NameProperty, $name))
        if ($found) { return $found }
      }
      Start-Sleep -Milliseconds 100
    }
  }
  $record = Find 'Record' 15
  Check 'the installed app starts' ([bool]$record)
  $cover = Start-Process target\release\examples\test_target.exe -ArgumentList '12 demo' -PassThru
  Start-Sleep 1
  $record.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep 6
  foreach ($k in 0x11, 0x10, 0x78) { [K]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
  foreach ($k in 0x78, 0x10, 0x11) { [K]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
  Check 'recording works, and the editor opens' ([bool](Find 'Export' 15))
  $made = Get-ChildItem $recordings
  $project = Get-Content "$($made.FullName)\project.json" -Raw | ConvertFrom-Json
  Check "the recording is complete ($($project.duration.ToString('0.0')) s)" ($project.duration -gt 3)
} finally {
  $env:Path = $path
  if ($cover) { Stop-Process -Id $cover.Id -ErrorAction SilentlyContinue }
  [void]$app.CloseMainWindow()
  if (-not $app.WaitForExit(5000)) { Stop-Process -Id $app.Id }
  Start-Sleep 1
  Start-Process "$dir\uninstall.exe" -ArgumentList "/S" -Wait
  $end = (Get-Date).AddSeconds(20)
  while ((Test-Path "$dir\ree-cord-app.exe") -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 200 }
  Start-Sleep 1
}
Check 'uninstalling removes the program' (-not (Test-Path $dir))
Check '  and its entries' (-not (Test-Path $key) -and -not (Get-ChildItem -Recurse ([Environment]::GetFolderPath('Programs')) -Filter 'ree-cord*.lnk'))
Check '  but keeps the recordings' (Test-Path "$($made.FullName)\screen.mp4")
exit [int]$script:failed
