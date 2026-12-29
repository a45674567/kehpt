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
    default { throw "Expected rc1, rc3, rc4 or rc9 as the upgrade baseline" }
}
$trial = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString())
$dest = Join-Path $trial "Kehpt Desktop"
$env:KEHPT_TEST_PACKAGE = $dest
$env:KEHPT_UPGRADE_PROJECT = Join-Path $trial "Client shoot"
New-Item -ItemType Directory -Path $env:KEHPT_UPGRADE_PROJECT -Force | Out-Null
function Invoke-KehptTrialProcess($file, $options) {
    Write-Host "[$env:KEHPT_UPGRADE_BASELINE / $phase] Starting $(Split-Path -Leaf $file)"
    $process = Start-Process -FilePath $file -ArgumentList $options -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$file failed with exit code $($process.ExitCode)" }
    Write-Host "[$env:KEHPT_UPGRADE_BASELINE / $phase] Finished $(Split-Path -Leaf $file)"
}
$flags = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
try {
    foreach ($phase in "initial", "upgrade", "rollback", "reinstall") {
        $package = if ($phase -in "initial", "rollback") { $previous } else { "candidate" }
        Invoke-KehptTrialProcess "build\upgrade\$package.exe" "$flags /DIR=`"$dest`""
        Invoke-KehptTrialProcess "$dest\kehpt-desktop.exe" "--check-install"
        $env:KEHPT_UPGRADE_PHASE = $phase
        Write-Host "[$env:KEHPT_UPGRADE_BASELINE / $phase] Checking the saved project and chart"
        & .\build\upgrade\check.exe --ignored --nocapture
        if ($LASTEXITCODE) { throw "Project check failed after $phase" }
    }
} finally {
    $phase = "remove"
    if (Test-Path "$dest\unins000.exe") {
        Invoke-KehptTrialProcess "$dest\unins000.exe" $flags
    }
}
foreach ($file in "kehpt-desktop.exe", "kehpt.exe", "libraw.dll") {
    if (Test-Path "$dest\$file") { throw "Uninstaller left $file behind" }
}
foreach ($path in "shoot\photo.dng", "shoot\.kehpt.db", "library\catalog.sqlite3") {
    $file = Get-Item -LiteralPath (Join-Path $env:KEHPT_UPGRADE_PROJECT $path) -Force
    if ($file.Length -eq 0) { throw "Lost $path during removal" }
}
