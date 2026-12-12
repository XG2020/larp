[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$NativePath,
    [Parameter(Mandatory = $true)][string]$OutputDirectory,
    [string]$CompiledShaderDir,
    [string]$LauncherIcon,
    [string]$GameWindowIcon,
    [string]$LauncherTitle,
    [switch]$RequireStreamline,
    [switch]$RequireXeFG,
    [switch]$RequireTrainer,
    [switch]$RequireRadio,
    [string]$RadioPlugin,
    [string]$RadioBuildManifest
)
$ErrorActionPreference = 'Stop'
function Remove-VerifiedRuntimeFile([string]$Path) {
    for ($attempt = 0; $attempt -lt 20; $attempt++) {
        try { [IO.File]::Delete($Path); return }
        catch [IO.IOException] { if ($attempt -eq 19) { throw }; Start-Sleep -Milliseconds 100 }
        catch [UnauthorizedAccessException] { if ($attempt -eq 19) { throw }; Start-Sleep -Milliseconds 100 }
    }
}
$launcher = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).ProviderPath
$nativeHash = (Get-FileHash -LiteralPath $NativePath -Algorithm SHA256).Hash
$version = (Get-Item -LiteralPath $launcher).VersionInfo
if ($version.FileVersion -cne '1.1.20.0' -or $version.ProductVersion -cne '1.1.20.0') { throw 'Launcher version metadata differs.' }
if ($LauncherTitle -and ($version.ProductName -cne $LauncherTitle -or $version.FileDescription -cne $LauncherTitle)) {
    throw 'Launcher title metadata differs.'
}
$assembly = [Reflection.Assembly]::LoadFile($launcher)
if ($assembly.GetName().Version.ToString() -cne '1.1.20.0') { throw 'Launcher AssemblyVersion differs.' }
$runtime = $assembly.GetType('StandaloneRuntime', $true)
$flags = [Reflection.BindingFlags]'NonPublic,Static'
foreach ($pair in @(
    @('HasBundledStreamline', [bool]$RequireStreamline), @('HasBundledXeSS', [bool]$RequireXeFG),
    @('HasBundledXeFG', [bool]$RequireXeFG), @('HasBundledTrainer', [bool]$RequireTrainer), @('HasBundledRadio', [bool]$RequireRadio)
)) {
    if ([bool]$runtime.GetField($pair[0], $flags).GetValue($null) -ne $pair[1]) { throw "Bundle marker differs: $($pair[0])" }
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$resource = $assembly.GetManifestResourceStream('LarpRuntime.zip')
$hashResource = $assembly.GetManifestResourceStream('LarpRuntime.sha256')
if (!$resource -or !$hashResource) { throw 'Launcher is missing its embedded ZIP or SHA-256.' }
$hashReader = [IO.StreamReader]::new($hashResource, [Text.Encoding]::ASCII)
try { $bundleHash = $hashReader.ReadToEnd() } finally { $hashReader.Dispose() }
if ($bundleHash -cnotmatch '^[0-9a-f]{64}$' -or (Get-FileHash -InputStream $resource -Algorithm SHA256).Hash -ine $bundleHash) {
    $resource.Dispose()
    throw 'Embedded ZIP SHA-256 differs.'
}
$resource.Position = 0
$entries = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
$digests = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
$texts = @{}
$zip = [IO.Compression.ZipArchive]::new($resource, [IO.Compression.ZipArchiveMode]::Read, $true)
try {
    foreach ($entry in $zip.Entries) {
        $name = $entry.FullName
        if ($name.Contains('\') -or $name.StartsWith('/') -or $name.Contains(':') -or
            @($name.Split('/') | Where-Object { !$_ -or $_ -in '.', '..' -or $_.EndsWith('.') -or $_.EndsWith(' ') }).Count -or
            $entries.ContainsKey($name) -or $entry.Length -eq 0) { throw "Invalid, duplicate or empty bundle entry: $name" }
        if ($name -imatch '(\.exe|\.pdb|\.zip)$' -and $name -cne 'bin/vodka.exe') { throw "Unexpected binary/archive entry: $name" }
        $entries.Add($name, $entry)
        $stream = $entry.Open()
        try { $digests.Add($name, (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash) } finally { $stream.Dispose() }
        if ($name -in 'BUILD.txt', 'README.txt') {
            $reader = [IO.StreamReader]::new($entry.Open(), [Text.UTF8Encoding]::new($false, $true))
            try { $texts[$name] = $reader.ReadToEnd() } finally { $reader.Dispose() }
        }
    }
} finally { $zip.Dispose(); $resource.Dispose() }
foreach ($relative in 'bin/vodka.exe', 'bin/launch.ps1', 'options.ini', 'controls.example.ini', 'LICENSE', 'BUILD.txt', 'README.txt',
    'licenses/D3D12MA-LICENSE.txt', 'licenses/D3D12MA-NOTICES.txt', 'licenses/VI-Ultrawide-CREDITS.txt') {
    if (!$entries.ContainsKey($relative)) { throw "Missing bundle entry: $relative" }
}
if ($digests['bin/vodka.exe'] -cne $nativeHash) { throw 'Embedded vodka.exe does not match this build.' }
foreach ($pair in @(
    @('bin/launch.ps1', 'tools/portable-launcher/Launch.ps1'), @('options.ini', 'tools/portable-launcher/options.ini'),
    @('controls.example.ini', 'tools/portable-launcher/controls.example.ini'), @('LICENSE', 'LICENSE'),
    @('licenses/D3D12MA-LICENSE.txt', 'crates/larp-gpu/d3d12ma/LICENSE.txt'),
    @('licenses/D3D12MA-NOTICES.txt', 'crates/larp-gpu/d3d12ma/NOTICES.txt'),
    @('licenses/VI-Ultrawide-CREDITS.txt', 'crates/larp-ultrawide/CREDITS.txt')
)) {
    if ($digests[$pair[0]] -cne (Get-FileHash -LiteralPath (Join-Path $repo $pair[1])).Hash) { throw "Bundle source differs: $($pair[0])" }
}
$build = $texts['BUILD.txt']
if (!$build.StartsWith('GTA6 portable launcher v1.1.20 (Windows x64)') -or !$build.Contains($nativeHash)) { throw 'Bundle manifest differs.' }
if (!$texts['README.txt'].Contains('1.1.20')) { throw 'Bundle README version differs.' }
$manifest = [regex]::Match($build, '(?m)^Publisher runtimes: (.+)\r?$')
if (!$manifest.Success) { throw 'Bundle manifest has no publisher runtime list.' }
$components = @($manifest.Groups[1].Value.Trim() -split ', ')
foreach ($required in 'D3D12', 'DLSS', 'FSR', 'SDL3') {
    if ($components -cnotcontains $required) { throw "Missing required publisher component: $required" }
}
if (($components -ccontains 'Streamline') -ne [bool]$RequireStreamline -or ($components -ccontains 'XeSS') -ne [bool]$RequireXeFG) {
    throw 'Publisher component list differs from the bundle markers.'
}
# Load only the publisher manifest helpers, without downloading or executing a pack.
$tokens = $null
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile((Join-Path $repo 'tools/portable-launcher/Pack.ps1'), [ref]$tokens, [ref]$parseErrors)
if ($parseErrors) { throw ($parseErrors | Out-String) }
$helper = $ast.Find({ param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq 'Get-RuntimeDefinitions' }, $true)
if (!$helper) { throw 'Missing runtime manifest helper.' }
. ([scriptblock]::Create($helper.Extent.Text))
$definitions = Get-RuntimeDefinitions
$publisherFiles = 0
foreach ($component in $components) {
    $definition = $definitions[$component]
    if (!$definition) { throw "Unknown publisher component: $component" }
    foreach ($member in $definition.Files) {
        $relative = $member.Name.Replace('\', '/')
        $name = if ([IO.Path]::GetExtension($relative) -in '.dll', '.ini') {
            if ($definition.Folder) { "bin/$($definition.Folder)/$relative" } else { "bin/$relative" }
        } else { "licenses/$($component.ToLowerInvariant())/$relative" }
        if (!$digests.ContainsKey($name) -or $digests[$name] -ine $member.Sha256) { throw "Publisher pin differs or file missing: $name" }
        if (!$build.Contains("$name SHA-256 $($digests[$name])")) { throw "Manifest SHA-256 differs: $name" }
        $publisherFiles++
    }
}
if ($RequireStreamline -and $digests['bin/streamline/nvngx_dlss.dll'] -cne $digests['bin/dlss/nvngx_dlss.dll']) {
    throw 'Streamline does not contain the verified DLSS runtime copy.'
}
foreach ($pair in @(
    @('optional/kerosene/bin/mods/Kerosene.asi', [bool]$RequireTrainer),
    @('optional/our-radio/bin/mods/our-radio.asi', [bool]$RequireRadio)
)) {
    if ($entries.ContainsKey($pair[0]) -ne $pair[1]) { throw "Optional component differs: $($pair[0])" }
}
if ($RequireTrainer) {
    foreach ($name in 'optional/kerosene/mods/ViceHook.dll', 'optional/kerosene/bin/mods/Kerosene/settings.ini',
        'optional/kerosene/bin/mods/Kerosene/locales/zh-CN.ini', 'optional/kerosene/bin/mods/Kerosene/themes/compact.ini',
        'licenses/kerosene/Kerosene-LICENSE.txt', 'licenses/kerosene/ViceHook-LICENSE.txt', 'licenses/kerosene/MinHook-LICENSE.txt') {
        if (!$entries.ContainsKey($name)) { throw "Missing Kerosene component/license: $name" }
    }
    if (!$build.Contains("Custom Kerosene.asi SHA-256 $($digests['optional/kerosene/bin/mods/Kerosene.asi'])")) { throw 'Kerosene menu manifest digest differs.' }
}
if ($RequireRadio) {
    if (!$RequireTrainer -or !$entries.ContainsKey('optional/our-radio/bin/RadioLibrary.ps1')) { throw 'Our Radio is missing its binder or shared ViceHook bridge.' }
    $expectedRadioHash = 'AEE32DE6D9623A5D93B7508A1EEF138C4CAEF1E3273005374A17F9173CC356E7'
    if ($RadioBuildManifest) {
        if (!$RadioPlugin) { throw '-RadioBuildManifest requires -RadioPlugin.' }
        . (Join-Path $repo 'tools/portable-launcher/OurRadioBuild.ps1')
        $radioBuild = Assert-OurRadioBuild $RadioBuildManifest $RadioPlugin
        $expectedRadioHash = $radioBuild.PluginSha256
        $manifestHash = (Get-FileHash -LiteralPath $radioBuild.ManifestPath -Algorithm SHA256).Hash
        if ($digests['licenses/our-radio/build-manifest.json'] -cne $manifestHash -or
            $digests['licenses/our-radio/volume.rs'] -cne $radioBuild.Manifest.ModuleSha256 -or
            !$build.Contains("Our Radio build manifest SHA-256 $manifestHash") -or
            !$build.Contains("Custom Our Radio patch $($radioBuild.Manifest.Patch), upstream $($radioBuild.Manifest.UpstreamCommit)")) {
            throw 'Embedded Our Radio patch provenance differs from the verified source build.'
        }
    } elseif ($entries.ContainsKey('licenses/our-radio/build-manifest.json')) {
        throw 'Custom Our Radio requires its source build manifest for verification.'
    }
    if ($digests['optional/our-radio/bin/mods/our-radio.asi'] -cne $expectedRadioHash -or
        !$build.Contains("our-radio.asi SHA-256 $expectedRadioHash")) { throw 'Our Radio digest differs.' }
}
if ($LauncherIcon -or $GameWindowIcon) {
    if (!$LauncherIcon -or !$GameWindowIcon) { throw 'Verify both external icons together.' }
    & (Join-Path $PSScriptRoot 'Test-LauncherIcons.ps1') -LauncherExe $launcher -LauncherIcon $LauncherIcon -GameWindowIcon $GameWindowIcon
}
if (Test-Path -LiteralPath $OutputDirectory) { throw 'Use a clean OutputDirectory for verification.' }
$prepare = $runtime.GetMethod('Prepare', $flags)
$installed = $prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory)))
$native = Join-Path $installed 'bin/vodka.exe'
if ((Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash -cne $nativeHash) { throw 'Unpacked vodka.exe does not match this build.' }
$nativeVersion = @(& $native --version)
if ($LASTEXITCODE -ne 0 -or $nativeVersion -cnotcontains 'vodka 1.1.20') { throw "Unpacked runtime version differs: $nativeVersion" }
$shaderFiles = @(Get-ChildItem -LiteralPath (Join-Path $installed 'bin/shader-replace') -File)
if ($shaderFiles.Count -eq 0 -or @($shaderFiles | Where-Object Name -cnotmatch '^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface)$').Count) {
    throw 'Unpacked VODKA shader set is empty or contains foreign files.'
}
if ($CompiledShaderDir) {
    $expected = @(Get-ChildItem -LiteralPath $CompiledShaderDir -File)
    if ($expected.Count -ne $shaderFiles.Count) { throw 'Unpacked shader count differs from this build.' }
    foreach ($file in $expected) {
        $name = 'bin/shader-replace/' + $file.Name
        if ($digests[$name] -cne (Get-FileHash -LiteralPath $file.FullName).Hash) { throw "Shader differs: $($file.Name)" }
    }
}
foreach ($name in $digests.Keys | Where-Object { !$_.StartsWith('optional/', [StringComparison]::Ordinal) }) {
    if ((Get-FileHash -LiteralPath (Join-Path $installed $name)).Hash -cne $digests[$name]) { throw "Extraction differs: $name" }
}
foreach ($relative in 'bin/vodka.exe', 'bin/launch.ps1', 'bin/SDL3.dll', 'bin/D3D12/D3D12Core.dll', 'bin/fsr/amd_fidelityfx_framegeneration_dx12.dll') {
    $file = Join-Path $installed $relative
    Remove-VerifiedRuntimeFile $file
    if ($prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory))) -cne $installed -or !(Test-Path -LiteralPath $file) -or
        (Get-FileHash -LiteralPath $file).Hash -cne $digests[$relative]) { throw "Missing runtime file was not repaired: $relative" }
}
if ($RequireXeFG) {
    $xell = Join-Path $installed 'bin/xess/libxell.dll'
    Remove-VerifiedRuntimeFile $xell
    [void]$prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory)))
    if ((Get-FileHash -LiteralPath $xell).Hash -cne $digests['bin/xess/libxell.dll']) { throw 'Missing XeLL runtime was not repaired.' }
}
Write-Output "PASS GTA6 1.1.20 launcher/native metadata, embedded ZIP SHA-256, $publisherFiles publisher DLL/license pins, $($shaderFiles.Count) matched shaders, optional markers, complete extraction and missing-file repair."
Write-Output "Runtime verified at $installed"
