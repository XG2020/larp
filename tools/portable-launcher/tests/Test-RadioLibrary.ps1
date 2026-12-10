[CmdletBinding()]
param(
    [switch]$Hold,
    [string]$ModuleDirectory,
    [string]$MusicDirectory,
    [string]$SignalDirectory
)

$ErrorActionPreference = 'Stop'
. (Join-Path (Split-Path -Parent $PSScriptRoot) 'RadioLibrary.ps1')

$musicLabel = [string][char]0x97F3 + [char]0x4E50
$station = [string][char]0x4E2A + [char]0x4EBA + [char]0x7535 + [char]0x53F0
$utf8 = [Text.UTF8Encoding]::new($false, $true)
if ($Hold) {
    $held = Open-OurRadioLibrary -ModuleDirectory $ModuleDirectory -MusicDirectory $MusicDirectory -StationName $station
    try {
        [IO.File]::WriteAllText((Join-Path $SignalDirectory 'ready'), '')
        for ($n = 0; $n -lt 300 -and ![IO.File]::Exists((Join-Path $SignalDirectory 'done')); ++$n) {
            Start-Sleep -Milliseconds 100
        }
    } finally { $held.Dispose() }
    return
}

function Assert-Equal($Expected, $Actual, [string]$Case) {
    if ($Expected -cne $Actual) { throw "$Case (expected '$Expected', received '$Actual')" }
}

function Assert-Rejected([scriptblock]$Action, [string]$Pattern) {
    try { $unexpected = & $Action }
    catch {
        if ($_.Exception.Message -like $Pattern) { return }
        throw
    }
    if ($unexpected -is [IDisposable]) { $unexpected.Dispose() }
    throw "Expected rejection matching $Pattern"
}

$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$fixture = [IO.Directory]::CreateDirectory((Join-Path $root ('LarpRadioLibraryTest-' + [guid]::NewGuid().ToString('N')))).FullName
$module = [IO.Directory]::CreateDirectory((Join-Path $fixture "runtime [$musicLabel]/bin/mods")).FullName
$musicA = [IO.Directory]::CreateDirectory((Join-Path $fixture "$musicLabel [A]")).FullName
$musicB = [IO.Directory]::CreateDirectory((Join-Path $fixture "$musicLabel [B]")).FullName
$profile = Join-Path $module 'our-radio'
$link = Join-Path $profile 'music'
$stationFile = Join-Path $profile 'station.txt'
$owner = Join-Path $profile '.larp-library.json'
$cycle = Join-Path $musicA 'cycle'
$leases = [Collections.Generic.List[IDisposable]]::new()
$child = $null
try {
    [IO.File]::WriteAllText((Join-Path $musicA 'a.mp3'), 'A')
    [IO.File]::WriteAllText((Join-Path $musicB 'b.wav'), 'B')
    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA -StationName $station))
    Assert-Equal $musicA ([LarpLauncher.OurRadioJunction]::ReadTarget($link)) 'Literal Unicode and bracket path'
    Assert-Equal 'A' ([IO.File]::ReadAllText((Join-Path $link 'a.mp3'))) 'Read through the junction'
    Assert-Equal ($station + [char]10) ($utf8.GetString([IO.File]::ReadAllBytes($stationFile))) 'Exact BOM-free station name'

    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA -StationName $station))
    Assert-Equal $false ($leases[0].CanWrite -or $leases[1].CanWrite) 'Same configuration gets shared read leases'
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicB -StationName $station } '*Close the game using Our Radio*'
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA -StationName 'Another' } '*Close the game using Our Radio*'
    foreach ($lease in $leases) { $lease.Dispose() }
    $leases.Clear()

    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicB -StationName 'Second'))
    Assert-Equal 'B' ([IO.File]::ReadAllText((Join-Path $link 'b.wav'))) 'Switch after closing the leases'
    Assert-Equal 'A' ([IO.File]::ReadAllText((Join-Path $musicA 'a.mp3'))) 'Switch preserves previous music'
    $leases[0].Dispose()
    $leases.Clear()

    $away = Join-Path $fixture "$musicLabel [moved]"
    [IO.Directory]::Move($musicB, $away)
    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA -StationName $station))
    Assert-Equal 'B' ([IO.File]::ReadAllText((Join-Path $away 'b.wav'))) 'Recover a dangling owned link without changing its old target'
    $leases[0].Dispose()
    $leases.Clear()

    $pending = [ordered]@{ schema = 1; targets = @($away, $musicA); stations = @(("Changed" + [char]10), ($station + [char]10)) }
    [IO.File]::WriteAllText($owner, ($pending | ConvertTo-Json -Compress), $utf8)
    [IO.Directory]::Delete($link, $false)
    [LarpLauncher.OurRadioJunction]::Create($link, $away)
    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $away -StationName 'Changed'))
    Assert-Equal ("Changed" + [char]10) ($utf8.GetString([IO.File]::ReadAllBytes($stationFile))) 'Resume interrupted retarget'
    $leases[0].Dispose()
    $leases.Clear()

    [IO.File]::WriteAllText($stationFile, 'My own station file', $utf8)
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA } '*station file is unmanaged*'
    Assert-Equal 'My own station file' ([IO.File]::ReadAllText($stationFile)) 'Preserve externally edited station file'
    [IO.File]::WriteAllText($stationFile, ("Changed" + [char]10), $utf8)

    $otherModule = [IO.Directory]::CreateDirectory((Join-Path $fixture 'unmanaged/mods')).FullName
    $otherLibrary = [IO.Directory]::CreateDirectory((Join-Path $otherModule 'our-radio/music')).FullName
    [IO.File]::WriteAllText((Join-Path $otherLibrary 'kept.wav'), 'keep')
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $otherModule -MusicDirectory $musicA } '*music directory is unmanaged*'
    Assert-Equal 'keep' ([IO.File]::ReadAllText((Join-Path $otherLibrary 'kept.wav'))) 'Preserve existing regular music folder'

    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $fixture } '*avoid a directory loop*'
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory '\\server\music' } '*absolute local Windows directory*'
    [LarpLauncher.OurRadioJunction]::Create($cycle, $musicA)
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA } '*redirected subdirectories*'
    [IO.Directory]::Delete($cycle, $false)

    $launcher = [Diagnostics.ProcessStartInfo]::new()
    $launcher.FileName = Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $command = -join @('-NoLogo -NoProfile -ExecutionPolicy Bypass -File "', $PSCommandPath, '" -Hold -ModuleDirectory "', $module,
        '" -MusicDirectory "', $musicA, '" -SignalDirectory "', $fixture, '"')
    $launcher.Arguments = $command
    $launcher.UseShellExecute = $false
    $launcher.CreateNoWindow = $true
    $child = [Diagnostics.Process]::Start($launcher)
    for ($n = 0; $n -lt 150 -and !$child.HasExited -and ![IO.File]::Exists((Join-Path $fixture 'ready')); ++$n) {
        Start-Sleep -Milliseconds 100
    }
    Assert-Equal $true ([IO.File]::Exists((Join-Path $fixture 'ready'))) 'Separate PowerShell process holds the active binding'
    $leases.Add((Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $musicA -StationName $station))
    Assert-Rejected { Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $away -StationName 'Changed' } '*Close the game using Our Radio*'
    [IO.File]::WriteAllText((Join-Path $fixture 'done'), '')
    if (!$child.WaitForExit(10000)) { throw 'Fixture child did not release the lease' }
    Assert-Equal 0 $child.ExitCode 'Fixture child exits successfully'
    Write-Output 'Our Radio binding, switching, recovery, preservation and cross-process leases passed.'
} finally {
    foreach ($lease in $leases) { $lease.Dispose() }
    if ($child) {
        if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }
    $resolved = (Resolve-Path -LiteralPath $fixture).ProviderPath
    if ($resolved -cne $fixture -or !$resolved.StartsWith((Join-Path $root 'LarpRadioLibraryTest-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw "Unsafe fixture cleanup directory: $resolved"
    }
    foreach ($ownedLink in $link, $cycle) {
        if ((Get-Item -LiteralPath $ownedLink -Force -ErrorAction SilentlyContinue).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            [IO.Directory]::Delete($ownedLink, $false)
        }
    }
    [IO.Directory]::Delete($resolved, $true)
}
