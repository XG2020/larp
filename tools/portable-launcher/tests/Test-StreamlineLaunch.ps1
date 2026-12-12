# Runs the launcher script against a small process that reports its environment.
param([string]$LauncherScript = (Join-Path $PSScriptRoot '../Launch.ps1'))
$ErrorActionPreference = 'Stop'
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = Join-Path $tempRoot ('LarpStreamlineLaunchTest-' + [Guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($work)

function Assert-Equal($Expected, $Actual, [string]$Check) {
    if ($Expected -cne $Actual) { throw "$Check (expected '$Expected', received '$Actual')" }
}

try {
    $bin = Join-Path $work 'bin'
    $game = Join-Path $work 'game'
    $profile = Join-Path $work 'profile'
    foreach ($dir in $bin, $game, $profile) { $null = [IO.Directory]::CreateDirectory($dir) }
    $launch = Join-Path $bin 'launch.ps1'
    Copy-Item -LiteralPath $LauncherScript -Destination $launch
    [IO.File]::WriteAllText((Join-Path $game 'game_scarlett_master.exe'), 'title fixture')
    [IO.File]::WriteAllText((Join-Path $profile 'game-dir.txt'), $game)
    $source = Join-Path $work 'CheckEnvironment.cs'
    [IO.File]::WriteAllText($source, @'
using System;
internal static class CheckEnvironment {
    public static void Main(string[] args) {
        Console.WriteLine("CONSOLE=" + (Array.IndexOf(args, "series-s") >= 0 ? "series-s" : "series-x"));
        foreach (string option in new[] { "--stream-budget", "--card-budget" }) {
            int index = Array.IndexOf(args, option);
            Console.WriteLine(option + "=" + (index >= 0 && index + 1 < args.Length ? args[index + 1] : "<unset>"));
        }
        foreach (string key in new[] {
            "LARP_FG_BACKEND", "LARP_STREAMLINE_DIR", "LARP_STREAMLINE_VERIFY", "LARP_XESS_PATH",
            "LARP_DISPLAY_MODE", "LARP_RESOLUTION", "LARP_CACHE_DIR", "LARP_DATA_DIR",
            "LARP_CONTROLS_INI", "LARP_MNK_BINDINGS", "LARP_SHADER_REPLACE", "LARP_DLSS_PATH", "LARP_FSR_PATH",
            "LARP_MFG_UNLOCKER", "LARP_XESS_FG", "LARP_MODS_DIR", "LARP_HDR", "LARP_PERF_OVERLAY", "LARP_DS_TRIGGERS",
            "LARP_DEPTH_OF_FIELD", "LARP_VIGNETTE", "LARP_AIM_VIGNETTE", "LARP_DARK_EDGES", "LARP_HEAT_HAZE"
        }) {
            Console.WriteLine(key + "=" + (Environment.GetEnvironmentVariable(key) ?? "<unset>"));
        }
    }
}
'@)
    $csc = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $native = Join-Path $bin 'vodka.exe'
    & $csc /nologo /target:exe /platform:x64 "/out:$native" $source
    if ($LASTEXITCODE) { throw "Could not compile the launcher fixture ($LASTEXITCODE)" }
    $shell = Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $options = Join-Path $profile 'streamline-options.ini'
    $xefgOptions = Join-Path $profile 'xefg-options.ini'
    $displayOptions = Join-Path $profile 'startup-options.ini'
    $extendedOptions = Join-Path $profile 'startup-extra.ini'
    $ultrawideOptions = Join-Path $profile 'ultrawide-options.ini'
    $log = Join-Path $profile 'logs/play.log'
    $runtime = Join-Path $bin 'streamline'

    function Launch-ForTest([AllowNull()][string]$Option, [int]$ExpectedExit, [AllowNull()][string]$XeFGOption, [switch]$SeriesS) {
        if ($Option) { [IO.File]::WriteAllText($options, $Option) }
        else { [IO.File]::Delete($options) }
        if ($XeFGOption) { [IO.File]::WriteAllText($xefgOptions, $XeFGOption) }
        else { [IO.File]::Delete($xefgOptions) }
        if ([IO.File]::Exists($log)) { [IO.File]::Delete($log) }
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.FileName = $shell
        $start.Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$launch`" -StateDirectory `"$profile`" -ModsDirectory `"$work\user-mods`""
        if ($SeriesS) { $start.Arguments += ' -SeriesS' }
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $start.EnvironmentVariables['LARP_FG_BACKEND'] = 'streamline'
        $start.EnvironmentVariables['LARP_STREAMLINE_VERIFY'] = '0'
        $start.EnvironmentVariables['LARP_STREAMLINE_DIR'] = (Join-Path $work 'unexpected')
        $start.EnvironmentVariables['LARP_XESS_PATH'] = (Join-Path $work 'unexpected-xess')
        $start.EnvironmentVariables['LARP_RESOLUTION'] = '720p'
        $process = [Diagnostics.Process]::Start($start)
        try {
            $out = $process.StandardOutput.ReadToEndAsync()
            $errorOut = $process.StandardError.ReadToEndAsync()
            if (!$process.WaitForExit(30000)) { $process.Kill(); throw 'Launch fixture timed out.' }
            Assert-Equal $ExpectedExit $process.ExitCode ($out.GetAwaiter().GetResult() + $errorOut.GetAwaiter().GetResult())
            if ($ExpectedExit) { return $errorOut.GetAwaiter().GetResult() }
            return [IO.File]::ReadAllLines($log)
        } finally { $process.Dispose() }
    }

    $automatic = @(Launch-ForTest $null 0)
    if ($automatic -cnotcontains 'LARP_DS_TRIGGERS=<unset>') { throw 'Default launch must let F10 control adaptive triggers.' }
    [IO.File]::WriteAllText($displayOptions, 'LARP_DS_TRIGGERS=0')
    if (@(Launch-ForTest $null 0) -cnotcontains 'LARP_DS_TRIGGERS=0') { throw 'Explicit launcher trigger disable must reach the game.' }
    [IO.File]::WriteAllText($displayOptions, 'LARP_DS_TRIGGERS=1')
    if (@(Launch-ForTest $null 0) -cnotcontains 'LARP_DS_TRIGGERS=1') { throw 'Explicit launcher trigger enable must reach the game.' }
    [IO.File]::Delete($displayOptions)
    if ($automatic -cnotcontains 'LARP_FG_BACKEND=<unset>' -or $automatic -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        $automatic -cnotcontains 'LARP_XESS_PATH=<unset>') {
        throw 'Automatic mode must ignore ambient frame-generation settings.'
    }
    foreach ($pair in @(
        @('LARP_CACHE_DIR', (Join-Path $profile 'cache')), @('LARP_DATA_DIR', (Join-Path $profile 'data')),
        @('LARP_CONTROLS_INI', (Join-Path $profile 'controls.ini')), @('LARP_MNK_BINDINGS', (Join-Path $profile 'bindings.ini')),
        @('LARP_SHADER_REPLACE', (Join-Path $bin 'shader-replace')), @('LARP_DLSS_PATH', (Join-Path $bin 'dlss')),
        @('LARP_FSR_PATH', (Join-Path $bin 'fsr')),
        @('LARP_MODS_DIR', (Join-Path $work 'user-mods'))
    )) {
        if ($automatic -cnotcontains ($pair -join '=')) { throw "Wrong portable state/runtime path: $($pair[0])" }
    }
    $ngx = @(Launch-ForTest 'LARP_FG_BACKEND=ngx' 0)
    if ($ngx -cnotcontains 'LARP_FG_BACKEND=fsr' -or $ngx -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        !($ngx -match '旧 NGX 选择已迁移') -or [IO.File]::ReadAllText($options) -cne 'LARP_FG_BACKEND=streamline') {
        throw 'Legacy NGX must migrate to Streamline and fall back to FSR when its runtime is missing.'
    }
    $incomplete = @(Launch-ForTest 'LARP_FG_BACKEND=streamline' 0)
    if ($incomplete -cnotcontains 'LARP_FG_BACKEND=fsr' -or $incomplete -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        !($incomplete -cmatch 'Streamline runtime incomplete.*using FSR')) {
        throw 'Missing optional Streamline files did not fall back to FSR with a log message.'
    }
    $null = [IO.Directory]::CreateDirectory($runtime)
    foreach ($leaf in 'sl.interposer.dll', 'sl.common.dll', 'sl.dlss_g.dll', 'sl.reflex.dll', 'sl.pcl.dll',
                      'nvngx_dlssg.dll', 'nvngx_dlss.dll') {
        [IO.File]::WriteAllText((Join-Path $runtime $leaf), 'presence fixture, never loaded')
    }
    $streamline = @(Launch-ForTest 'LARP_FG_BACKEND=streamline' 0)
    if ($streamline -cnotcontains 'LARP_FG_BACKEND=streamline' -or
        $streamline -cnotcontains "LARP_STREAMLINE_DIR=$runtime" -or
        $streamline -cnotcontains 'LARP_STREAMLINE_VERIFY=<unset>') {
        throw 'Streamline did not use the bundled runtime or inherited a signature bypass.'
    }
    $migrated = @(Launch-ForTest '  LARP_FG_BACKEND = NgX ; existing setting' 0)
    if ($migrated -cnotcontains 'LARP_FG_BACKEND=streamline' -or $migrated -cnotcontains "LARP_STREAMLINE_DIR=$runtime" -or
        [IO.File]::ReadAllText($options) -cne '  LARP_FG_BACKEND = streamline ; existing setting') {
        throw 'Legacy NGX migration did not preserve comments or select the complete bundled Streamline runtime.'
    }
    $fsr = @(Launch-ForTest 'LARP_FG_BACKEND=fsr' 0)
    if ($fsr -cnotcontains 'LARP_FG_BACKEND=fsr' -or $fsr -cnotcontains 'LARP_STREAMLINE_DIR=<unset>') {
        throw 'Explicit FSR selection did not reach the process.'
    }
    $intelRuntime = Join-Path $bin 'xess'
    $null = [IO.Directory]::CreateDirectory($intelRuntime)
    [IO.File]::WriteAllText((Join-Path $intelRuntime 'libxess_fg.dll'), 'presence fixture, never loaded')
    $missingXeLL = @(Launch-ForTest 'LARP_FG_BACKEND=streamline' 0 'LARP_FG_BACKEND=xefg')
    if ($missingXeLL -cnotcontains 'LARP_FG_BACKEND=xefg' -or $missingXeLL -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        $missingXeLL -cnotcontains "LARP_XESS_PATH=$intelRuntime" -or
        !($missingXeLL -cmatch 'Intel XeFG runtime incomplete.*libxell\.dll.*Presenting without frame generation')) {
        throw 'The selected XeFG backend must report missing XeLL and hand off the XeFG request intact.'
    }
    [IO.File]::WriteAllBytes((Join-Path $intelRuntime 'libxell.dll'), [byte[]]@())
    $emptyXeLL = @(Launch-ForTest $null 0 'LARP_FG_BACKEND=xefg')
    if ($emptyXeLL -cnotcontains 'LARP_FG_BACKEND=xefg' -or !($emptyXeLL -cmatch 'Intel XeFG runtime incomplete.*libxell\.dll')) {
        throw 'An empty XeLL file must be treated as unavailable.'
    }
    [IO.File]::WriteAllText((Join-Path $intelRuntime 'libxell.dll'), 'presence fixture, never loaded')
    $xefg = @(Launch-ForTest 'LARP_FG_BACKEND=streamline' 0 'LARP_FG_BACKEND=xefg')
    if ($xefg -cnotcontains 'LARP_FG_BACKEND=xefg' -or $xefg -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        $xefg -cnotcontains "LARP_XESS_PATH=$intelRuntime" -or
        !($xefg -cmatch 'frame-generation backend requested: Intel XeFG')) {
        throw 'XeFG did not take precedence or use the bundled Intel runtime.'
    }
    $invalid = Launch-ForTest 'LARP_FG_BACKEND=other' 1
    if (!$invalid.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) {
        throw 'An invalid backend reached the launch process.'
    }
    $invalidXeFG = Launch-ForTest $null 1 'LARP_FG_BACKEND=streamline'
    if (!$invalidXeFG.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) {
        throw 'The XeFG option file accepted a legacy backend.'
    }
    if ($xefg -cnotcontains 'LARP_XESS_FG=2') { throw 'The explicit XeFG choice must enable 2x at startup.' }
    [IO.File]::WriteAllText($displayOptions, 'LARP_MFG_UNLOCKER=1')
    $missingMfg = @(Launch-ForTest $null 0)
    if ($missingMfg -cnotcontains 'LARP_MFG_UNLOCKER=<unset>' -or !($missingMfg -match 'MFG Unlocker runtime missing')) {
        throw 'A missing MFG Unlocker must not pass a boolean as a DLL path.'
    }
    $mfg = Join-Path $bin 'mfg/MFGUnlocker.dll'
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($mfg))
    [IO.File]::WriteAllText($mfg, 'presence fixture, never loaded')
    $enabledMfg = @(Launch-ForTest $null 0)
    if ($enabledMfg -cnotcontains "LARP_MFG_UNLOCKER=$mfg") { throw 'MFG must receive its bundled DLL path.' }
    [IO.File]::WriteAllText($displayOptions, 'LARP_MFG_UNLOCKER=0')
    $disabledMfg = @(Launch-ForTest $null 0)
    if ($disabledMfg -cnotcontains 'LARP_MFG_UNLOCKER=<unset>') { throw 'Disabling MFG must clear its DLL path.' }
    [IO.File]::Delete($displayOptions)

    $inherited = @(Launch-ForTest $null 0)
    if ($inherited -cnotcontains 'LARP_RESOLUTION=<unset>') { throw 'Ambient resolution hid the saved title setting.' }
    [IO.File]::WriteAllText($displayOptions, "LARP_DISPLAY_MODE=borderless`nLARP_RESOLUTION=1920x1080`n")
    $legacy = @(Launch-ForTest $null 0)
    if ($legacy -cnotcontains 'LARP_RESOLUTION=1920x1080') { throw 'Standard resolution from the legacy profile was ignored.' }
    foreach ($size in '3440x1440', '3840x1200', '5120x1440') {
        [IO.File]::Delete($ultrawideOptions)
        [IO.File]::WriteAllText($displayOptions, "LARP_DISPLAY_MODE=borderless`nLARP_RESOLUTION=1920x1080`nLARP_RESOLUTION=$size ; manually set`n")
        $legacy = @(Launch-ForTest $null 0)
        if ($legacy -cnotcontains "LARP_RESOLUTION=$size") { throw "A manually set $size was rejected in the legacy file." }
        [IO.File]::WriteAllText($displayOptions, "LARP_DISPLAY_MODE=borderless`nLARP_RESOLUTION=3440x1440`n")
        [IO.File]::WriteAllText($ultrawideOptions, "LARP_RESOLUTION=$size")
        foreach ($seriesS in $false, $true) {
            $chosen = @(Launch-ForTest $null 0 -SeriesS:$seriesS)
            $console = if ($seriesS) { 'series-s' } else { 'series-x' }
            if ($chosen -cnotcontains "CONSOLE=$console" -or $chosen -cnotcontains "LARP_RESOLUTION=$size" -or
                $chosen -cnotcontains 'LARP_DISPLAY_MODE=borderless') {
                throw "$size was not passed to the $console process with its display mode."
            }
        }
    }
    [IO.File]::WriteAllText($ultrawideOptions, 'LARP_RESOLUTION=2560x800')
    $invalidSize = Launch-ForTest $null 1
    if (!$invalidSize.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) {
        throw 'An unsupported ultrawide mode reached the game process.'
    }
    [IO.File]::Delete($ultrawideOptions)
    [IO.File]::WriteAllText($displayOptions, "LARP_DISPLAY_MODE=borderless`nLARP_RESOLUTION=1920x1080`n")
    $legacy = @(Launch-ForTest $null 0)
    if ($legacy -cnotcontains 'LARP_RESOLUTION=1920x1080') { throw 'Removing the override did not restore the legacy resolution.' }
    [IO.File]::WriteAllText($displayOptions, 'LARP_RESOLUTION=2560x800')
    $invalidLegacySize = Launch-ForTest $null 1
    if (!$invalidLegacySize.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) {
        throw 'The legacy file accepted an unsupported resolution.'
    }

    foreach ($size in '1280x800', '1680x1050', '1920x1200', '2560x1600', '3840x2400') {
        [IO.File]::WriteAllText($displayOptions, "LARP_RESOLUTION=$size")
        $result = @(Launch-ForTest $null 0)
        if ($result -cnotcontains "LARP_RESOLUTION=$size") { throw "F10 resolution $size did not reach the native process." }
    }
    $effects = 'LARP_DEPTH_OF_FIELD', 'LARP_VIGNETTE', 'LARP_AIM_VIGNETTE', 'LARP_DARK_EDGES', 'LARP_HEAT_HAZE'
    foreach ($enabled in '0', '1') {
        [IO.File]::WriteAllText($displayOptions, (($effects | ForEach-Object { "$_=$enabled" }) -join "`n"))
        $result = @(Launch-ForTest $null 0)
        foreach ($effect in $effects) { if ($result -cnotcontains "$effect=$enabled") { throw "$effect did not reach the native process." } }
    }
    foreach ($mode in '0', 'mini', '1') {
        [IO.File]::WriteAllText($displayOptions, "LARP_PERF_OVERLAY=$mode")
        $result = @(Launch-ForTest $null 0)
        if ($result -cnotcontains "LARP_PERF_OVERLAY=$mode") { throw "F9 $mode did not reach the native process." }
    }
    [IO.File]::WriteAllText((Join-Path $profile 'options.ini'), "stream_budget=3000`n")
    [IO.File]::Delete($displayOptions)
    $result = @(Launch-ForTest $null 0)
    if ($result -cnotcontains '--stream-budget=3000') { throw 'The existing main streaming budget changed.' }
    foreach ($budget in '1', '1048576', '0004096') {
        [IO.File]::WriteAllText($displayOptions, "LARP_STREAM_BUDGET=$budget`nLARP_CARD_BUDGET=$budget`n")
        $result = @(Launch-ForTest $null 0)
        foreach ($option in '--stream-budget', '--card-budget') {
            if ($result -cnotcontains "$option=$budget") { throw "$option did not receive the explicit advanced budget." }
        }
    }
    [IO.File]::WriteAllText($displayOptions, "LARP_STREAM_BUDGET=default`nLARP_CARD_BUDGET=default`n")
    $result = @(Launch-ForTest $null 0)
    if ($result -cnotcontains '--stream-budget=<unset>' -or $result -cnotcontains '--card-budget=<unset>') {
        throw 'Default budgets did not leave F10 settings in control.'
    }
    foreach ($budget in '0', '-1', '1048577', '18446744073709551615') {
        [IO.File]::WriteAllText($displayOptions, "LARP_CARD_BUDGET=$budget")
        $invalidBudget = Launch-ForTest $null 1
        if (!$invalidBudget.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) {
            throw "The invalid budget $budget reached the native process."
        }
    }

    [IO.File]::WriteAllText($displayOptions, "LARP_RESOLUTION=1920x1080`nLARP_PERF_OVERLAY=1`n")
    [IO.File]::WriteAllText($extendedOptions, "LARP_RESOLUTION=1920x1200`nLARP_PERF_OVERLAY=mini`nLARP_DEPTH_OF_FIELD=0`nLARP_STREAM_BUDGET=4096`nLARP_CARD_BUDGET=8192`n")
    $oldDisplayText = [IO.File]::ReadAllText($displayOptions)
    $result = @(Launch-ForTest $null 0)
    foreach ($expected in 'LARP_RESOLUTION=1920x1200', 'LARP_PERF_OVERLAY=mini', 'LARP_DEPTH_OF_FIELD=0', '--stream-budget=4096', '--card-budget=8192') {
        if ($result -cnotcontains $expected) { throw "Extended startup option did not reach the native process: $expected" }
    }
    if ([IO.File]::ReadAllText($displayOptions) -cne $oldDisplayText) { throw 'Launching 1.1.21 changed the 1.1.19 startup file.' }
    foreach ($invalid in 'LARP_CARD_BUDGET=0', 'LARP_RESOLUTION=2560x800', 'LARP_HDR=1') {
        [IO.File]::WriteAllText($extendedOptions, $invalid)
        $failure = Launch-ForTest $null 1
        if (!$failure.Contains('Invalid launcher startup option') -or [IO.File]::Exists($log)) { throw "Invalid extended option reached the native process: $invalid" }
    }
    Write-Output 'Frame-generation, all F10 resolutions, effects, F9 modes, positive budget CLI and shared-profile extension launch tests passed.'
} finally {
    $absolute = (Resolve-Path -LiteralPath $work).ProviderPath
    $prefix = Join-Path $tempRoot 'LarpStreamlineLaunchTest-'
    if ($absolute -ine $work -or !$absolute.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $absolute).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe fixture cleanup path $absolute"
    }
    Remove-Item -LiteralPath $absolute -Recurse -Force
}
