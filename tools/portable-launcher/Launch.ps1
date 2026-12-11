# Starts the game with the program in this folder, in its window, and waits for it to end. Started by
# series-x.cmd (the game sees an Xbox Series X) and series-s.cmd (which passes -SeriesS); both hand on
# -Intro, which keeps the game's intro video.
#
# The game's folder, options, shader cache, saves, and logs live in the package's folder by default.
# The standalone launcher can supply a separate writable state directory for these files.
param([switch]$Intro, [switch]$SeriesS, [string]$StateDirectory)
$ErrorActionPreference = 'Stop'
$bin = $PSScriptRoot
$here = if ($StateDirectory) { [IO.Path]::GetFullPath($StateDirectory) } else { Split-Path -Parent $bin }

$gameFile = Join-Path $here 'game-dir.txt'
if (-not (Test-Path -LiteralPath $gameFile -PathType Leaf)) { throw 'no game-dir.txt: run configure.cmd first' }
$gameDir = (Get-Content -LiteralPath $gameFile -Encoding UTF8 -TotalCount 1).Trim()
$title = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title -PathType Leaf)) { throw "no game at ${title}: run configure.cmd again" }

# options.ini: `key = value` lines, `;` starts a comment. A key left out keeps the value below.
$ini = Join-Path $here 'options.ini'
$opt = @{ frame_rate = '60'; stream_budget = 'default' }
if (Test-Path -LiteralPath $ini -PathType Leaf) {
    foreach ($line in Get-Content -LiteralPath $ini -Encoding UTF8) {
        $t = ($line -replace '[;#].*$', '').Trim()
        if (-not $t) { continue }
        $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim().ToLowerInvariant() }
        if ($null -eq $v -or -not $opt.ContainsKey($k)) { throw "${ini}: not an option: $line" }
        $opt[$k] = $v
    }
}
if ($opt['frame_rate'] -notin '30', '40', '60') {
    throw "${ini}: frame_rate is 30, 40 or 60, not $($opt['frame_rate'])"
}
if ($opt['stream_budget'] -notmatch '^(default|[1-9][0-9]{0,6})$') {
    throw "${ini}: stream_budget is default or a number of MB (as 2000), not $($opt['stream_budget'])"
}

# Clear ambient LARP_* switches before applying launcher settings. The runtime
# can still read legacy DARNER_* aliases for options without a LARP_* value.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$env:LARP_CACHE_DIR = Join-Path $here 'cache'
$env:LARP_DATA_DIR = Join-Path $here 'data'
$env:LARP_CONTROLS_INI = Join-Path $here 'controls.ini'
$env:LARP_KEYBOARD_DRIVING = '1'
$env:LARP_MOUSE_CAMERA = 'direct'
$env:LARP_FRAME_RATE = $opt['frame_rate']
$env:LARP_LANGUAGE = 'zh-CN'
$env:LARP_DLSS_PATH = Join-Path $bin 'dlss'
$env:LARP_FSR_PATH = Join-Path $bin 'fsr'
$env:LARP_DS_TRIGGERS = '1'
# The game's saved prompt choice applies unless the launcher sets an explicit override.
$env:LARP_TRAINER = '1'
function Set-LauncherOptions([string]$path, [hashtable]$validOptions) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return }
    foreach ($line in Get-Content -LiteralPath $path -Encoding UTF8) {
        $entry = ($line -replace '[;#].*$', '').Trim()
        if (!$entry) { continue }
        $key, $value = $entry -split '=', 2 | ForEach-Object { $_.Trim() }
        if (!$validOptions.ContainsKey($key) -or $value -notmatch $validOptions[$key]) {
            throw "Invalid launcher startup option in ${path}: $line"
        }
        [Environment]::SetEnvironmentVariable($key, $value, 'Process')
    }
}

# Read manually added ultrawide choices from older profiles. The launcher
# saves new ultrawide overrides separately so older releases can share them.
$ultrawideResolutions = '3440x1440|3840x1200|5120x1440'
Set-LauncherOptions (Join-Path $here 'startup-options.ini') @{
    LARP_DISPLAY_MODE = '^(windowed|borderless)$'
    LARP_RESOLUTION = "^(1280x720|1664x936|1920x1080|2560x1440|3840x2160|$ultrawideResolutions)$"
    LARP_HDR = '^[01]$'
    LARP_STRETCH = '^[01]$'
    LARP_CONTROLS = '^(auto|mnk|pad)$'
    LARP_PROMPTS = '^(auto|xbox|playstation|keys)$'
    LARP_DS_TRIGGERS = '^[01]$'
    LARP_KEYBOARD_DRIVING = '^[01]$'
    LARP_PERF_OVERLAY = '^[01]$'
    LARP_NO_ADVISOR = '^[01]$'
    LARP_PRELOAD_THREADS = '^(low|medium|high|max|[1-9]|[12][0-9]|3[0-2])$'
    LARP_PIPELINE_WAIT_MS = '^(0|4|8|16|32)$'
    LARP_MFG_UNLOCKER = '^[01]$'
    LARP_CVV = '^[01]$'
    LARP_DARK_TITLE = '^(auto|0|1)$'
}
Set-LauncherOptions (Join-Path $here 'ultrawide-options.ini') @{
    LARP_RESOLUTION = "^($ultrawideResolutions)$"
}
Set-LauncherOptions (Join-Path $here 'directstorage-options.ini') @{
    LARP_DSTORAGE_WORKERS = '^(auto|[1-9]|[1-5][0-9]|6[0-4])$'
}
Set-LauncherOptions (Join-Path $here 'residency-options.ini') @{
    LARP_RESIDENCY_ALIAS_POOL = '^[01]$'
}
Set-LauncherOptions (Join-Path $here 'alias-sharing-options.ini') @{
    LARP_ALIAS_SHARE = '^0$'
}
Set-LauncherOptions (Join-Path $here 'streamline-options.ini') @{
    LARP_FG_BACKEND = '^(ngx|streamline)$'
}
Set-LauncherOptions (Join-Path $here 'xefg-options.ini') @{
    LARP_FG_BACKEND = '^xefg$'
}

$backendMessage = $null
if ($env:LARP_FG_BACKEND -eq 'streamline') {
    $streamline = Join-Path $bin 'streamline'
    $required = 'sl.interposer.dll', 'sl.common.dll', 'sl.dlss_g.dll', 'sl.reflex.dll', 'sl.pcl.dll',
        'nvngx_dlssg.dll', 'nvngx_dlss.dll'
    $missing = @($required | Where-Object { ![IO.File]::Exists((Join-Path $streamline $_)) })
    if ($missing.Count) {
        $env:LARP_FG_BACKEND = 'ngx'
        $backendMessage = "launcher: Streamline runtime incomplete (missing $($missing -join ', ')); using NGX."
    } else {
        $env:LARP_STREAMLINE_DIR = $streamline
        $backendMessage = 'launcher: DLSS frame-generation backend requested: NVIDIA Streamline.'
    }
} elseif ($env:LARP_FG_BACKEND -eq 'xefg') {
    $xess = Join-Path $bin 'xess'
    $env:LARP_XESS_PATH = $xess
    $required = 'libxess_fg.dll', 'libxell.dll'
    $missing = @($required | Where-Object {
        $file = [IO.FileInfo]::new((Join-Path $xess $_))
        !$file.Exists -or $file.Length -eq 0
    })
    if ($missing.Count) {
        $backendMessage = "launcher: Intel XeFG runtime incomplete (missing $($missing -join ', ')). Presenting without frame generation."
    } else {
        $backendMessage = 'launcher: frame-generation backend requested: Intel XeFG (2x).'
    }
} elseif ($env:LARP_FG_BACKEND -eq 'ngx') {
    $backendMessage = 'launcher: DLSS frame-generation backend requested: NGX.'
}

$logs = Join-Path $here 'logs'
foreach ($folder in $env:LARP_CACHE_DIR, $env:LARP_DATA_DIR, $logs) {
    $null = [IO.Directory]::CreateDirectory($folder)
}
$log = Join-Path $logs 'play.log'
$args_ = @('run', "`"$title`"", '--execute')
if ($SeriesS) { $args_ += @('--console', 'series-s') }
if ($opt['stream_budget'] -ne 'default') { $args_ += @('--stream-budget', $opt['stream_budget']) }
$args_ += '--'
if (-not $Intro) { $args_ += '-skipToIIS' }
Write-Host "game: $title, as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })"
Write-Host "options.ini: $($opt['frame_rate']) frames a second, stream budget $($opt['stream_budget'])"
Write-Host "log:  $log"
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = Join-Path $bin 'larp.exe'
$start.WorkingDirectory = $here
$start.Arguments = $args_ -join ' '
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true

# Use literal filesystem paths rather than PowerShell's wildcard path provider.
$process = [Diagnostics.Process]::new()
$process.StartInfo = $start
$errorLog = "$log.err"
$output = $null
$errors = $null
$radioLease = $null
try {
    $radioBinder = Join-Path $bin 'RadioLibrary.ps1'
    if ([IO.File]::Exists($radioBinder)) {
        . $radioBinder
        $music = if ($env:OUR_RADIO_MUSIC_DIR) { $env:OUR_RADIO_MUSIC_DIR } else { Join-Path $here 'CustomRadio' }
        $station = if ($env:OUR_RADIO_STATION_NAME) { $env:OUR_RADIO_STATION_NAME } else { 'My Station' }
        $null = [IO.Directory]::CreateDirectory($music)
        $radioLease = Open-OurRadioLibrary -ModuleDirectory (Join-Path $bin 'mods') -MusicDirectory $music -StationName $station
    }
    $output = [IO.File]::Open($log, 'Create', 'Write', 'Read')
    if ($backendMessage) {
        $messageBytes = [Text.Encoding]::UTF8.GetBytes($backendMessage + "`n")
        $output.Write($messageBytes, 0, $messageBytes.Length)
        $output.Flush()
    }
    $errors = [IO.File]::Open($errorLog, 'Create', 'Write', 'Read')
    if (!$process.Start()) { throw 'Could not start larp.exe' }
    $copyOutput = $process.StandardOutput.BaseStream.CopyToAsync($output)
    $copyErrors = $process.StandardError.BaseStream.CopyToAsync($errors)
    $process.WaitForExit()
    [void]$copyOutput.GetAwaiter().GetResult()
    [void]$copyErrors.GetAwaiter().GetResult()
    $code = $process.ExitCode

    $errors.Dispose()
    $errors = $null
    $errorReader = [IO.File]::OpenRead($errorLog)
    try { $errorReader.CopyTo($output) } finally { $errorReader.Dispose() }
} finally {
    if ($radioLease) { $radioLease.Dispose() }
    if ($errors) { $errors.Dispose() }
    if ($output) { $output.Dispose() }
    $process.Dispose()
}
[IO.File]::Delete($errorLog)
Write-Host "exit $code"
exit $code
