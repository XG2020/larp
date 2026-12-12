[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$NativePath,
    [Parameter(Mandatory = $true)][string]$OutputDirectory,
    [string]$CompiledShaderDir,
    [switch]$RequireStreamline,
    [switch]$RequireXeFG,
    [switch]$RequireTrainer,
    [switch]$RequireRadio
)
$ErrorActionPreference = 'Stop'
$launcher = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath
$nativeHash = (Get-FileHash -LiteralPath $NativePath -Algorithm SHA256).Hash
$version = (Get-Item -LiteralPath $launcher).VersionInfo
if ($version.FileVersion -cne '1.1.20.0' -or $version.ProductVersion -cne '1.1.20.0') { throw 'Launcher version metadata differs.' }
$assembly = [Reflection.Assembly]::LoadFile($launcher)
if ($assembly.GetName().Version.ToString() -cne '1.1.20.0') { throw 'Launcher AssemblyVersion differs.' }
$runtime = $assembly.GetType('StandaloneRuntime', $true)
$flags = [Reflection.BindingFlags]'NonPublic,Static'
foreach ($pair in @(
    @('HasBundledStreamline', [bool]$RequireStreamline), @('HasBundledXeFG', [bool]$RequireXeFG),
    @('HasBundledTrainer', [bool]$RequireTrainer), @('HasBundledRadio', [bool]$RequireRadio)
)) {
    if ([bool]$runtime.GetField($pair[0], $flags).GetValue($null) -ne $pair[1]) { throw "Bundle marker differs: $($pair[0])" }
}
if (Test-Path -LiteralPath $OutputDirectory) { throw 'Use a clean OutputDirectory for verification.' }
$prepare = $runtime.GetMethod('Prepare', $flags)
$installed = $prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory)))
$native = Join-Path $installed 'bin/vodka.exe'
if ((Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash -cne $nativeHash) { throw 'Unpacked vodka.exe does not match this build.' }
if (Test-Path -LiteralPath (Join-Path $installed 'bin/larp.exe')) { throw 'The bundle contains the old runtime filename.' }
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
        $other = Join-Path $installed ('bin/shader-replace/' + $file.Name)
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -cne (Get-FileHash -LiteralPath $other).Hash) { throw "Shader differs: $($file.Name)" }
    }
}
$readme = [IO.File]::ReadAllText((Join-Path $installed 'README.txt'))
$build = [IO.File]::ReadAllText((Join-Path $installed 'BUILD.txt'))
if (!$build.StartsWith('GTA6 portable launcher v1.1.20 (Windows x64)') -or !$build.Contains($nativeHash)) { throw 'Bundle manifest differs.' }
if (!$readme.Contains('1.1.20')) { throw 'Bundle README version differs.' }
foreach ($relative in 'bin/vodka.exe', 'bin/launch.ps1') {
    $file = Join-Path $installed $relative
    [IO.File]::Delete($file)
    if ($prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory))) -cne $installed -or !(Test-Path -LiteralPath $file)) {
        throw "Missing runtime file was not repaired: $relative"
    }
}
if ((Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash -cne $nativeHash) { throw 'Repaired native runtime differs.' }
if ($RequireXeFG) {
    $xell = Join-Path $installed 'bin/xess/libxell.dll'
    $digest = (Get-FileHash -LiteralPath $xell).Hash
    [IO.File]::Delete($xell)
    [void]$prepare.Invoke($null, @([IO.Path]::GetFullPath($OutputDirectory)))
    if ((Get-FileHash -LiteralPath $xell).Hash -cne $digest) { throw 'Missing XeLL runtime was not repaired.' }
}
Write-Output "PASS GTA6 1.1.20 launcher metadata, unpacked native SHA-256, $($shaderFiles.Count) matched shaders, bundle markers and missing-file repair."
Write-Output "Runtime verified at $installed"
