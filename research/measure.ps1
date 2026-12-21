# Run after building both Release probes as described in research/README.md.
param([ValidateRange(1, 20)][int]$Rounds = 1)

$ErrorActionPreference = 'Stop'
$release = Join-Path $PSScriptRoot '..\target\release'

function Measure-Probe([string]$backend, [int]$round) {
    $file = Get-Item (Join-Path $release "hello-$backend.exe")
    $app = Start-Process -FilePath $file.FullName -PassThru
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $title = "Rui probe - $backend"
        while ($app.MainWindowTitle -ne $title) {
            if ($app.HasExited) { throw "$backend exited on startup: $($app.ExitCode)" }
            if ($timer.Elapsed.TotalSeconds -gt 10) { throw "$backend window not found" }
            Start-Sleep -Milliseconds 50
            $app.Refresh()
        }
        Start-Sleep -Seconds 5
        $app.Refresh()
        if ($app.HasExited) { throw "$backend exited before sampling: $($app.ExitCode)" }
        if ($app.MainWindowTitle -ne $title) { throw "$backend window unavailable" }
        [pscustomobject]@{
            Round = $round
            Backend = $backend
            ExeBytes = $file.Length
            WorkingSetMiB = [Math]::Round($app.WorkingSet64 / 1MB, 2)
            PrivateBytesMiB = [Math]::Round($app.PrivateMemorySize64 / 1MB, 2)
        }
    } finally {
        if (-not $app.HasExited) {
            [void]$app.CloseMainWindow()
            if (-not $app.WaitForExit(5000)) { throw "Close the $backend probe manually" }
        }
        $app.Dispose()
    }
}

foreach ($round in 1..$Rounds) {
    $order = if ($round % 2) { 'gpui', 'cpui' } else { 'cpui', 'gpui' }
    foreach ($backend in $order) { Measure-Probe $backend $round }
}
