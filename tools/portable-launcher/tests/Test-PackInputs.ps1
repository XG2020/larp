[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$launcher = Split-Path -Parent $PSScriptRoot
$sourceRepo = (Resolve-Path -LiteralPath (Join-Path $launcher '../..')).ProviderPath
$tokens = $null
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile((Join-Path $launcher 'Pack.ps1'), [ref]$tokens, [ref]$errors)
if ($errors) { throw ($errors | Out-String) }
foreach ($name in 'Resolve-InputFile', 'Resolve-Icon', 'Assert-NativeX64', 'Assert-Dxil', 'Get-PackShaders', 'Get-RuntimeDefinitions', 'Get-PackRuntimes') {
    $definition = $ast.Find({ param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name }, $true)
    if (!$definition) { throw "Missing pack helper $name" }
    . ([scriptblock]::Create($definition.Extent.Text))
}
$repo = $sourceRepo
$definitions = Get-RuntimeDefinitions
if ($definitions.D3D12.Label -cne 'Microsoft Direct3D 12 Agility SDK 1.620.2' -or
    $definitions.DLSS.Files[0].Name -cne 'nvngx_dlss.dll' -or
    $definitions.XeSS.Files.Count -ne 4) { throw 'Pack did not read the VODKA publisher runtime manifest.' }
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('VodkaPackInputs-' + [guid]::NewGuid().ToString('N'))
try {
    $repo = Join-Path $scratch 'source'
    $CompiledShaderDir = Join-Path $scratch 'shaders'
    $runtimeDir = Join-Path $scratch 'runtime'
    foreach ($folder in (Join-Path $repo 'shaders/replace'), $CompiledShaderDir, $runtimeDir) { [void][IO.Directory]::CreateDirectory($folder) }
    $native = Join-Path $scratch 'vodka.exe'
    $pe = [byte[]]::new(80)
    [BitConverter]::GetBytes([uint16]0x5a4d).CopyTo($pe, 0)
    [BitConverter]::GetBytes([uint32]64).CopyTo($pe, 60)
    [BitConverter]::GetBytes([uint32]0x4550).CopyTo($pe, 64)
    [BitConverter]::GetBytes([uint16]0x8664).CopyTo($pe, 68)
    [IO.File]::WriteAllBytes($native, $pe)
    Assert-NativeX64 $native
    [BitConverter]::GetBytes([uint16]0x14c).CopyTo($pe, 68)
    [IO.File]::WriteAllBytes($native, $pe)
    $rejected = $false
    try { Assert-NativeX64 $native } catch { $rejected = $_.Exception.Message -like '*Windows x64*' }
    if (!$rejected) { throw 'An x86 runtime was accepted.' }
    [IO.File]::WriteAllText((Join-Path $repo 'shaders/replace/0123456789abcdef.mesh.hlsl'), '// fixture')
    $shader = Join-Path $CompiledShaderDir '0123456789abcdef.mesh.dxil'
    $bytes = [byte[]]::new(32)
    [BitConverter]::GetBytes([uint32]0x43425844).CopyTo($bytes, 0)
    [BitConverter]::GetBytes([uint32]32).CopyTo($bytes, 24)
    [IO.File]::WriteAllBytes($shader, $bytes)
    $packed = Get-PackShaders
    if ($packed.Count -ne 1 -or !$packed.Contains('0123456789abcdef.mesh.dxil')) { throw 'Flat VODKA mesh shader was not included.' }
    $unrelated = Join-Path $CompiledShaderDir 'fedcba9876543210.mesh.dxil'
    [IO.File]::WriteAllBytes($unrelated, $bytes)
    $rejected = $false
    try { [void](Get-PackShaders) } catch { $rejected = $_.Exception.Message -like 'Foreign file*' }
    if (!$rejected) { throw 'A valid shader container from another source set was accepted.' }
    [IO.File]::Delete($unrelated)
    [BitConverter]::GetBytes([uint32]64).CopyTo($bytes, 24)
    [IO.File]::WriteAllBytes($shader, $bytes)
    $rejected = $false
    try { [void](Get-PackShaders) } catch { $rejected = $_.Exception.Message -like 'Truncated DXIL*' }
    if (!$rejected) { throw 'A truncated shader was accepted.' }
    [BitConverter]::GetBytes([uint32]32).CopyTo($bytes, 24)
    [IO.File]::WriteAllBytes($shader, $bytes)
    $foreign = Join-Path $CompiledShaderDir 'heap-2097152'
    [void][IO.Directory]::CreateDirectory($foreign)
    $rejected = $false
    try { [void](Get-PackShaders) } catch { $rejected = $_.Exception.Message -like 'Foreign file*' }
    if (!$rejected) { throw 'A shader set mixed with an old heap variant was accepted.' }
    [IO.Directory]::Delete($foreign)
    [IO.File]::Delete($shader)
    $rejected = $false
    try { [void](Get-PackShaders) } catch { $rejected = $_.Exception.Message -like 'Missing VODKA shader output*' }
    if (!$rejected) { throw 'An incomplete shader set was accepted.' }
    $repo = $sourceRepo
    $rejected = $false
    try { [void](Get-PackRuntimes) } catch { $rejected = $_.Exception.Message -like '*missing required D3D12*' }
    if (!$rejected) { throw 'An empty runtime folder was accepted.' }
    [void][IO.Directory]::CreateDirectory((Join-Path $runtimeDir 'D3D12'))
    [IO.File]::WriteAllText((Join-Path $runtimeDir 'D3D12/D3D12Core.dll'), 'unverified runtime fixture')
    $rejected = $false
    try { [void](Get-PackRuntimes) } catch { $rejected = $_.Exception.Message -like '*publisher SHA-256 mismatch*' }
    if (!$rejected) { throw 'A tampered publisher runtime was accepted.' }
    # A small manifest exercises destination paths independently of publisher downloads.
    $fixtureDefinitions = @{}
    foreach ($component in 'D3D12', 'DLSS', 'Streamline', 'FSR', 'SDL3') {
        $folder = if ($component -eq 'SDL3') { $null } else { $component.ToLowerInvariant() }
        $leaf = if ($component -eq 'DLSS') { 'nvngx_dlss.dll' } else { "$component.dll" }
        $members = @()
        foreach ($name in $leaf, 'LICENSE.txt') {
            $directory = if ($folder) { Join-Path $runtimeDir $folder } else { $runtimeDir }
            [void][IO.Directory]::CreateDirectory($directory)
            $file = Join-Path $directory $name
            [IO.File]::WriteAllText($file, "$component fixture $name")
            $members += @{ Name = $name; Sha256 = (Get-FileHash -LiteralPath $file).Hash }
        }
        $fixtureDefinitions[$component] = @{ Folder = $folder; Files = $members }
    }
    foreach ($component in 'DLSSRR', 'DLSSINT8', 'MFG', 'XeSS') {
        $fixtureDefinitions[$component] = @{ Folder = $component.ToLowerInvariant(); Files = @(@{ Name = 'absent.dll'; Sha256 = '' }) }
    }
    function Get-RuntimeDefinitions { return $fixtureDefinitions }
    $runtime = Get-PackRuntimes
    foreach ($target in 'bin/d3d12/D3D12.dll', 'bin/dlss/nvngx_dlss.dll', 'bin/SDL3.dll',
        'licenses/d3d12/LICENSE.txt', 'licenses/dlss/LICENSE.txt', 'licenses/sdl3/LICENSE.txt', 'bin/streamline/nvngx_dlss.dll') {
        if (!$runtime.Files.Contains($target)) { throw "Missing pack destination: $target" }
    }
    if ($runtime.Files['bin/streamline/nvngx_dlss.dll'] -cne $runtime.Files['bin/dlss/nvngx_dlss.dll']) {
        throw 'Streamline did not receive the exact verified DLSS runtime.'
    }
    [IO.File]::Delete((Join-Path $runtimeDir 'streamline/LICENSE.txt'))
    $rejected = $false
    try { [void](Get-PackRuntimes) } catch { $rejected = $_.Exception.Message -like 'Missing input file*LICENSE.txt' }
    if (!$rejected) { throw 'A partial optional runtime without its license was accepted.' }
    Write-Output 'PASS VODKA publisher manifest, x64 native check, flat mesh shaders, foreign/incomplete/truncated shader rejection, required/optional runtime validation, DLL/license destinations and Streamline DLSS copy.'
} finally {
    $absolute = [IO.Path]::GetFullPath($scratch)
    $prefix = Join-Path ([IO.Path]::GetTempPath()) 'VodkaPackInputs-'
    if (!$absolute.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { throw "Unsafe fixture cleanup path $absolute" }
    if ([IO.Directory]::Exists($absolute)) { Remove-Item -LiteralPath $absolute -Recurse -Force }
}
