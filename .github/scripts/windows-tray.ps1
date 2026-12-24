# Manual R6 gate. Never restart the shell or inject input from this script.
param([switch] $IsolatedVM)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not $IsolatedVM -or
    -not [Environment]::UserInteractive -or [Console]::IsInputRedirected) {
    throw 'Requires an isolated Windows VM and an interactive terminal; see docs/r6-windows.md'
}
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
if ($session -le 0) { throw 'Session 0 cannot perform tray acceptance' }
$confirmation = Read-Host 'Disposable VM only. YOU will restart Explorer manually. Type ISOLATED to continue'
if ($confirmation -cne 'ISOLATED') { throw 'Isolated desktop not confirmed' }

Push-Location (Join-Path $PSScriptRoot '../..')
try {
    # Use the executable from this build, never a previous target/release path.
    $exe = @(& cargo build --release --locked -p rui-consumer-tests --example windows_tray --message-format=json-render-diagnostics |
        ForEach-Object {
            $msg = $_ | ConvertFrom-Json
            if ($msg.reason -eq 'compiler-artifact' -and $msg.target.name -eq 'windows_tray' -and $msg.executable) {
                $msg.executable
            }
        })
    if ($LASTEXITCODE -ne 0 -or $exe.Count -ne 1) { throw 'No unique Windows probe executable' }
    $binary = $exe[0]
    $dir = New-Item -ItemType Directory -Force -Path 'target/r6-windows'
    $log = Join-Path $dir.FullName ("tray-{0}.jsonl" -f [guid]::NewGuid())
    Write-Host "Evidence: $log"
    Write-Host 'Click the probe. Use tray #0: Queue updates. Then #8: Hide, wait one second, Restore.'
    Write-Host 'Only when prompted in the VM: manually restart Windows Explorer. Repeat Hide/Restore. Click Finish.'
    & $binary --isolated-vm | ForEach-Object {
        Write-Host $_
        if ($_.StartsWith('RUI_TRAY ')) {
            $_.Substring(9) | Out-File -LiteralPath $log -Encoding utf8 -Append
        }
    }
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $log)) { throw 'Probe failed or did not run' }

    $rows = @(Get-Content -LiteralPath $log -Encoding utf8 | ForEach-Object { $_ | ConvertFrom-Json })
    $expected = 'Start Updating Hide Hiding Restore Showing Restart Hide Hiding Restore Showing Finish Passed'
    $steps = @($rows | Where-Object { $_.PSObject.Properties.Name -contains 'step' })
    if ($rows.Count -ne 17 -or ($steps.step -join ' ') -cne $expected -or
        $rows[0].session -ne $session -or $rows[0].pid -le 0 -or $rows[0].shell -le 0 -or
        $rows[1].first_render_ms -lt 0 -or $rows[4].submit_ms -gt 150 -or
        $rows[-1].passed -ne $true -or $rows[-1].exit_ms -lt 0) {
        throw 'Incomplete or out-of-order evidence'
    }
    $window = $steps[0].hwnd
    $old = $rows[0].shell
    $new = $steps[7].shell
    if ($window -eq 0 -or $old -eq $new -or $new -le 0) { throw 'No independent Explorer restart observed' }
    for ($i = 0; $i -lt $steps.Count; $i++) {
        $s = $steps[$i]
        $round = if ($i -lt 7) { 1 } else { 2 }
        $shell = if ($round -eq 1) { $old } else { $new }
        $visible = $s.step -notin 'Restore','Showing'
        if ($s.pid -ne $rows[0].pid -or $s.hwnd -ne $window -or $s.round -ne $round -or
            $s.shell -ne $shell -or $s.observed_shell -ne $shell -or $s.visible -ne $visible -or
            ($i -gt 0 -and $s.ms -lt $steps[$i - 1].ms) -or
            ($i -ge 2 -and ($s.ack -ne 8 -or -not $s.full -or $s.max_gap_ms -gt 250)) -or
            ($s.step -eq 'Showing' -and ($s.ms - $steps[$i - 1].ms) -lt 500)) {
            throw "Invalid evidence at step $i ($($s.step))"
        }
    }
    Write-Host "PASS: Explorer $old -> $new; HWND $window; submit $($rows[4].submit_ms) ms; max foreground gap $($steps[2].max_gap_ms) ms. $log"
} finally {
    Pop-Location
}
