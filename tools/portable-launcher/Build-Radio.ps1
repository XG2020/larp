<#
.SYNOPSIS
Builds the pinned Our Radio v0.2.0 source with saved-volume restoration.
.DESCRIPTION
Run in a Visual Studio x64 developer shell with Rust 1.98.1. The output contains
the exact source, locked test/build logs, plugin and its packaging manifest.
No binaries or downloaded upstream assets belong in the source repository.
#>
[CmdletBinding()]
param([string]$SourceArchive, [string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).ProviderPath
. (Join-Path $PSScriptRoot 'OurRadioBuild.ps1')
$pins = Get-OurRadioPins
if (!$OutputDirectory) { $OutputDirectory = Join-Path $repo 'target/codex-verification/our-radio-custom-build' }
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw "OutputDirectory already exists: $output" }
if (!$SourceArchive) {
    $SourceArchive = Join-Path $repo 'target/codex-verification/our-radio-v0.2.0-source.tar.gz'
    if (!(Test-Path -LiteralPath $SourceArchive)) {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($SourceArchive))
        Invoke-WebRequest -Uri "https://codeload.github.com/Salutatorian/our-radio/tar.gz/$($pins.Commit)" -OutFile $SourceArchive
    }
}
$archive = Get-Item -LiteralPath $SourceArchive -Force
if ($archive.PSIsContainer -or ($archive.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash -cne $pins.ArchiveSha256) {
    throw 'Our Radio source archive does not match the pinned upstream commit.'
}
$rustVersion = (& rustc --version).Trim()
if ($LASTEXITCODE -or $rustVersion -cnotmatch '^rustc 1\.98\.1 ') { throw 'Our Radio build requires Rust 1.98.1.' }
$source = [IO.Directory]::CreateDirectory((Join-Path $output 'source')).FullName
& tar -xzf $archive.FullName -C $source --strip-components=1
if ($LASTEXITCODE) { throw 'Our Radio source extraction failed.' }
[void](Assert-OurRadioSource $source)

function Replace-OurRadioText([string]$Text, [string]$Old, [string]$New) {
    if ([regex]::Matches($Text, [regex]::Escape($Old)).Count -ne 1) { throw "Our Radio patch context differs: $Old" }
    $Text.Replace($Old, $New)
}
$libPath = Join-Path $source 'src/lib.rs'
$lib = [IO.File]::ReadAllText($libPath)
$lib = Replace-OurRadioText $lib "mod media;`n" "mod media;`nmod volume;`n"
$lib = Replace-OurRadioText $lib 'sink.set_volume(f32::from(DEFAULT_VOLUME) / 100.0);' 'volume::apply(&sink, DEFAULT_VOLUME);'
$lib = Replace-OurRadioText $lib "    fn load_current(&mut self, hook: &Hook) {`n" (
    "    fn load_current(&mut self, hook: &Hook) {`n" +
    "        // Reapply before the same-track fast path as well as after a vehicle reentry.`n" +
    "        volume::apply(&self.sink, self.volume);`n")
$lib = Replace-OurRadioText $lib 'self.sink.set_volume(f32::from(self.volume) / 100.0);' 'volume::apply(&self.sink, self.volume);'
$lib = Replace-OurRadioText $lib 'player.sink.set_volume(f32::from(volume) / 100.0);' 'volume::apply(&player.sink, volume);'
$lib = Replace-OurRadioText $lib 'player.sink.play();' 'volume::resume(&player.sink, player.volume);'
[IO.File]::WriteAllText($libPath, $lib, [Text.UTF8Encoding]::new($false))
$module = Join-Path $PSScriptRoot 'OurRadioVolume.rs'
if ((Get-FileHash -LiteralPath $module -Algorithm SHA256).Hash -cne $pins.ModuleSha256) { throw 'Our Radio volume module differs from the approved patch.' }
[IO.File]::Copy($module, (Join-Path $source 'src/volume.rs'))
$cargoPath = Join-Path $source 'Cargo.toml'
[IO.File]::AppendAllText($cargoPath, "`n[workspace]`n", [Text.UTF8Encoding]::new($false))
[void](Assert-OurRadioSource $source -Patched)

function Invoke-OurRadioCargo([string[]]$Command, [string]$Log) {
    $preference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        & cargo @Command 2>&1 | Tee-Object -FilePath $Log
        if ($LASTEXITCODE) { throw "Our Radio cargo command failed: $($Command -join ' ')" }
    } finally { $ErrorActionPreference = $preference }
}
$oldEnv = @{}
foreach ($name in 'CARGO_TARGET_DIR','RUSTFLAGS','RUSTDOCFLAGS','CARGO_ENCODED_RUSTFLAGS','CARGO_PROFILE_RELEASE_CODEGEN_UNITS') {
    $oldEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
try {
    $env:CARGO_TARGET_DIR = Join-Path $output 'cargo-target'
    $env:RUSTFLAGS = $null
    $env:RUSTDOCFLAGS = $null
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $null
    Push-Location -LiteralPath $source
    try {
        Invoke-OurRadioCargo @('test','--locked','--target','x86_64-pc-windows-msvc') (Join-Path $output 'test.log')
        Invoke-OurRadioCargo @('build','--release','--locked','--target','x86_64-pc-windows-msvc') (Join-Path $output 'build.log')
    } finally { Pop-Location }
    $plugin = Join-Path $output 'our-radio.asi'
    [IO.File]::Copy((Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc/release/our_radio.dll'), $plugin)
} finally {
    foreach ($name in $oldEnv.Keys) { [Environment]::SetEnvironmentVariable($name, $oldEnv[$name], 'Process') }
}
$manifest = [ordered]@{
    Schema = 1
    Patch = 'saved-volume-on-resume-v1'
    UpstreamVersion = $pins.Version
    UpstreamCommit = $pins.Commit
    ArchiveSha256 = $pins.ArchiveSha256
    PublisherSha256 = $pins.PublisherSha256
    ModuleSha256 = $pins.ModuleSha256
    Target = 'x86_64-pc-windows-msvc'
    RustVersion = $rustVersion
    CargoVersion = (& cargo --version).Trim()
    SourceDirectory = 'source'
    SourceSha256 = Get-OurRadioSourcePins -Patched
    PluginFile = 'our-radio.asi'
    PluginSha256 = (Get-FileHash -LiteralPath $plugin -Algorithm SHA256).Hash
    TestCommand = 'cargo test --locked --target x86_64-pc-windows-msvc'
    TestsPassed = 8
    VolumeTestsPassed = 2
    TestLog = 'test.log'
    TestLogSha256 = (Get-FileHash -LiteralPath (Join-Path $output 'test.log') -Algorithm SHA256).Hash
    BuildCommand = 'cargo build --release --locked --target x86_64-pc-windows-msvc'
    BuildLog = 'build.log'
    BuildLogSha256 = (Get-FileHash -LiteralPath (Join-Path $output 'build.log') -Algorithm SHA256).Hash
}
$manifestPath = Join-Path $output 'build-manifest.json'
[IO.File]::WriteAllText($manifestPath, (($manifest | ConvertTo-Json -Depth 5) + "`n"), [Text.UTF8Encoding]::new($false))
[void](Assert-OurRadioBuild $manifestPath $plugin)
Write-Output "PASS Our Radio saved-volume regressions and locked x64 release build."
Write-Output "RadioPlugin=$plugin"
Write-Output "RadioBuildManifest=$manifestPath"
Write-Output "SHA-256=$($manifest.PluginSha256)"
