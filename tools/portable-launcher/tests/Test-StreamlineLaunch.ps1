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
        foreach (string key in new[] {
            "LARP_FG_BACKEND", "LARP_STREAMLINE_DIR", "LARP_STREAMLINE_VERIFY", "LARP_XESS_PATH",
            "LARP_DISPLAY_MODE", "LARP_RESOLUTION"
        }) {
            Console.WriteLine(key + "=" + (Environment.GetEnvironmentVariable(key) ?? "<unset>"));
        }
    }
}
'@)
    $csc = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $native = Join-Path $bin 'larp.exe'
    & $csc /nologo /target:exe /platform:x64 "/out:$native" $source
    if ($LASTEXITCODE) { throw "Could not compile the launcher fixture ($LASTEXITCODE)" }
    $shell = Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $options = Join-Path $profile 'streamline-options.ini'
    $xefgOptions = Join-Path $profile 'xefg-options.ini'
    $displayOptions = Join-Path $profile 'startup-options.ini'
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
        $start.Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$launch`" -StateDirectory `"$profile`""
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
    if ($automatic -cnotcontains 'LARP_FG_BACKEND=<unset>' -or $automatic -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        $automatic -cnotcontains 'LARP_XESS_PATH=<unset>') {
        throw 'Automatic mode must ignore ambient frame-generation settings.'
    }
    $ngx = @(Launch-ForTest 'LARP_FG_BACKEND=ngx' 0)
    if ($ngx -cnotcontains 'LARP_FG_BACKEND=ngx' -or $ngx -cnotcontains 'LARP_STREAMLINE_DIR=<unset>') {
        throw 'Explicit NGX selection was not passed to the process.'
    }
    $incomplete = @(Launch-ForTest 'LARP_FG_BACKEND=streamline' 0)
    if ($incomplete -cnotcontains 'LARP_FG_BACKEND=ngx' -or $incomplete -cnotcontains 'LARP_STREAMLINE_DIR=<unset>' -or
        !($incomplete -cmatch 'Streamline runtime incomplete.*using NGX')) {
        throw 'Missing optional Streamline files did not fall back to NGX with a log message.'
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

    Write-Output 'Frame-generation and display launch tests passed, including all ultrawide choices and both console profiles.'
} finally {
    $absolute = (Resolve-Path -LiteralPath $work).ProviderPath
    $prefix = Join-Path $tempRoot 'LarpStreamlineLaunchTest-'
    if ($absolute -ine $work -or !$absolute.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $absolute).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe fixture cleanup path $absolute"
    }
    Remove-Item -LiteralPath $absolute -Recurse -Force
}
