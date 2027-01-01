# Run only disposable installer-test processes. Do not let one stuck child
# consume the entire build and prevent the runner from uploading diagnostics.
function Invoke-KehptTrialProcess {
    param(
        [Parameter(Mandatory)][string] $File,
        [Parameter(Mandatory)][string[]] $Options,
        [Parameter(Mandatory)][string] $Step,
        [ValidateRange(1, 120)][int] $TimeoutSeconds = 60
    )
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Resolve-Path -LiteralPath $File -ErrorAction Stop).ProviderPath
    $start.UseShellExecute = $false
    foreach ($option in $Options) {
        $start.ArgumentList.Add($option)
    }
    $label = "[$Step] $(Split-Path -Leaf $File)"
    Write-Host "$label starting"
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        if (-not $process.WaitForExit(1000 * $TimeoutSeconds)) {
            Write-Host "$label timed out after $TimeoutSeconds seconds (PID $($process.Id))"
            $process.Kill($true)
            if (-not $process.WaitForExit(5000)) {
                throw "$label failed to stop after timeout"
            }
            throw "$label exceeded its $TimeoutSeconds second limit"
        }
        if ($process.ExitCode -ne 0) {
            throw "$label failed with exit code $($process.ExitCode)"
        }
        Write-Host "$label finished"
    } finally {
        $process.Dispose()
    }
}
