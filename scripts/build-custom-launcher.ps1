<#
.SYNOPSIS
Builds the Vodka runtime and packages the Chinese single-file portable launcher.
.DESCRIPTION
Run in a Visual Studio x64 developer shell with Rust 1.98.1 and DXC available.
RuntimeDirectory contains publisher-verified runtimes from get-runtimes.ps1.
Optional trainer, radio and icons are external build inputs, never source files.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$RuntimeDirectory,
    [string]$OutputPath,
    [string]$LauncherIcon,
    [string]$GameWindowIcon,
    [string]$LauncherTitle,
    [string]$TrainerArchive,
    [string]$TrainerSourceDirectory,
    [string]$RadioPlugin,
    [string]$RadioBuildManifest
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath
$revision = (& git -C $repo rev-parse HEAD).Trim()
if ($LASTEXITCODE -or $revision -notmatch '^[0-9a-f]{40}$') { throw 'Cannot determine source revision.' }
$oldEnv = @{}
foreach ($name in 'RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','CARGO_PROFILE_RELEASE_CODEGEN_UNITS','VODKA_BUILD_ID') {
    $oldEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
try {
    $env:RUSTFLAGS = '-C target-cpu=x86-64-v3'
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
    $env:VODKA_BUILD_ID = "$($revision.Substring(0,12))-" + (Get-Date).ToUniversalTime().ToString('yyyyMMddHHmmss')
    Push-Location -LiteralPath $repo
    try {
        $buildPreference = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & cargo build --release --locked -p larp --target x86_64-pc-windows-msvc
        $ErrorActionPreference = $buildPreference
        if ($LASTEXITCODE) { throw 'Vodka release build failed.' }
    } finally { Pop-Location }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
    $native = Join-Path $targetDir 'x86_64-pc-windows-msvc/release/vodka.exe'
    $marker = 'VODKA-BUILD-ID:' + $env:VODKA_BUILD_ID + ';'
    if (![Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($native)).Contains($marker)) {
        throw 'The runtime does not carry this source build identity.'
    }
    $args = @{ RuntimeDirectory=$RuntimeDirectory; NativePath=$native }
    foreach ($name in 'OutputPath','LauncherIcon','GameWindowIcon','LauncherTitle','TrainerArchive','TrainerSourceDirectory','RadioPlugin','RadioBuildManifest') {
        if ($PSBoundParameters.ContainsKey($name)) { $args[$name] = $PSBoundParameters[$name] }
    }
    & (Join-Path $repo 'tools/portable-launcher/Pack.ps1') @args
} finally {
    foreach ($name in $oldEnv.Keys) { [Environment]::SetEnvironmentVariable($name, $oldEnv[$name], 'Process') }
}
