$ErrorActionPreference = "Stop"
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$env:KEHPT_VS = "$vs\Common7\Tools\VsDevCmd.bat"
cmd.exe /d /c 'call "%KEHPT_VS%" -arch=x64 && cd build\raw && nmake /f Makefile.msvc COPT_OPT=/DUSE_X3FTOOLS bin\libraw.dll'
if ($LASTEXITCODE) { throw "LibRaw build failed" }
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" packaging\windows\windows.iss
if ($LASTEXITCODE) { throw "Installer build failed" }
$dest = Join-Path $env:RUNNER_TEMP "Kehpt trial"
function Invoke-CheckedProcess($file, $options) {
    $p = Start-Process -FilePath $file -ArgumentList $options -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "$file failed with exit code $($p.ExitCode)" }
}
Invoke-CheckedProcess "build\installers\Kehpt-Windows-x64.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$dest`""
$env:KEHPT_TEST_PACKAGE = $dest
try {
    $expectedIcon = (Get-FileHash "kehpt-native\assets\app-icon\kehpt.ico").Hash
    if ((Get-FileHash "$dest\Kehpt.ico").Hash -ne $expectedIcon) {
        throw "Installed Start menu icon differs from the release artwork"
    }
    Invoke-CheckedProcess "$dest\kehpt-desktop.exe" "--check-install"
    cargo test --locked --offline --release --workspace --test installed --test workflows -- --include-ignored
    if ($LASTEXITCODE) { throw "Installed workflow tests failed" }
} finally {
    Remove-Item Env:KEHPT_TEST_PACKAGE
    Invoke-CheckedProcess "$dest\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
}
if (Test-Path "$dest\kehpt-desktop.exe") { throw "Uninstall failed" }
