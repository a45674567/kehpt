# The same per-user AppId is exercised only on a disposable GitHub runner.
$ErrorActionPreference = "Stop"
if ($env:KEHPT_TRIAL_ENVIRONMENT -ne "github-hosted") {
    throw "Use a fresh GitHub-hosted Windows runner for installer transitions"
}
$previous = switch ($env:KEHPT_UPGRADE_BASELINE) {
    "rc1" { "previous" }
    "rc3" { "previous-rc3" }
    "rc4" { "previous-rc4" }
    "rc9" { "previous-rc9" }
    "rc10" { "previous-rc10" }
    "rc11" { "previous-rc11" }
    default { throw "Expected rc1, rc3, rc4, rc9, rc10 or rc11 as the upgrade baseline" }
}
$trial = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString())
$dest = Join-Path $trial "Kehpt Desktop"
$env:KEHPT_TEST_PACKAGE = $dest
$env:KEHPT_UPGRADE_PROJECT = Join-Path $trial "Client shoot"
New-Item -ItemType Directory -Path $env:KEHPT_UPGRADE_PROJECT -Force | Out-Null
. (Join-Path $PSScriptRoot "trial-process.ps1")

function Invoke-KehptSetup($file, $phase, $options) {
    $log = Join-Path $trial "$phase.log"
    $flags = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/LOG=$log") + $options
    try {
        Invoke-KehptTrialProcess -File $file -Options $flags -Step "$env:KEHPT_UPGRADE_BASELINE / $phase"
    } catch {
        if (Test-Path -LiteralPath $log) {
            Get-Content -LiteralPath $log -Tail 25
        }
        throw
    }
}
try {
    foreach ($phase in "initial", "upgrade", "rollback", "reinstall") {
        $package = if ($phase -in "initial", "rollback") { $previous } else { "candidate" }
        $step = "$env:KEHPT_UPGRADE_BASELINE / $phase"
        Invoke-KehptSetup "build\upgrade\$package.exe" $phase @("/DIR=$dest")
        Invoke-KehptTrialProcess -File "$dest\kehpt-desktop.exe" -Options @("--check-install") -Step $step
        $env:KEHPT_UPGRADE_PHASE = $phase
        Invoke-KehptTrialProcess -File ".\build\upgrade\check.exe" -Options @("--ignored", "--nocapture") -Step "$step / saved project and chart"
    }
} finally {
    if (Test-Path "$dest\unins000.exe") {
        Invoke-KehptSetup "$dest\unins000.exe" "remove" @()
        # Inno Setup can delegate removal to a temporary copy and exit.
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        while ((Test-Path "$dest\unins000.exe") -and [DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Milliseconds 200
        }
    }
}
foreach ($file in "kehpt-desktop.exe", "kehpt.exe", "libraw.dll", "unins000.exe") {
    if (Test-Path "$dest\$file") { throw "Uninstaller left $file behind" }
}
foreach ($path in "shoot\photo.dng", "shoot\.kehpt.db", "library\catalog.sqlite3") {
    $file = Get-Item -LiteralPath (Join-Path $env:KEHPT_UPGRADE_PROJECT $path) -Force
    if ($file.Length -eq 0) { throw "Lost $path during removal" }
}
