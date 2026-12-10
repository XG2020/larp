[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$OfficialArchive,
    [string]$NativePath,
    [string]$CompiledShaderDir,
    [string]$OutputPath,
    [string]$LauncherIcon,
    [string]$GameWindowIcon,
    [ValidateLength(1, 63)][ValidatePattern('\A(?=.*\S)[^\p{Cc}]+\z')][string]$LauncherTitle
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).ProviderPath
$baseVersion = 'v1.1.12'
$baseCommit = '0890fd3009923a129944a3ae8eff21adc47c72c7'
$officialHash = '26EAB6AF6213767B671CA43051541E0BAD38EE9A826B1352A8AA4A9D1E2B02BD'
$version = '1.1.17'
if (!$NativePath) { $NativePath = Join-Path $repo 'target/release/larp.exe' }
if (!$CompiledShaderDir) { $CompiledShaderDir = Join-Path $repo 'target/shader-replace' }
if (!$OutputPath) { $OutputPath = Join-Path $repo "target/dist/LarpLauncher-v$version.exe" }

function Resolve-InputFile([string]$Path) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Missing input file: $Path" }
    (Resolve-Path -LiteralPath $Path).ProviderPath
}

function Resolve-Icon([string]$Path) {
    $icon = Resolve-InputFile $Path
    if ([IO.Path]::GetExtension($icon) -ine '.ico') { throw "Expected an .ico file: $Path" }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($icon))
    try {
        if ($reader.BaseStream.Length -lt 6 -or $reader.ReadUInt16() -ne 0 -or
            $reader.ReadUInt16() -ne 1 -or $reader.ReadUInt16() -eq 0) {
            throw "Invalid ICO header: $Path"
        }
    } finally { $reader.Dispose() }
    $icon
}

function Assert-Dxil([string]$Path) {
    $file = Resolve-InputFile $Path
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($file))
    try {
        if ($reader.BaseStream.Length -lt 32 -or $reader.ReadUInt32() -ne 0x43425844) {
            throw "Invalid DXIL container: $Path"
        }
        $reader.BaseStream.Position = 24
        if ($reader.ReadUInt32() -ne $reader.BaseStream.Length) {
            throw "Truncated DXIL container: $Path"
        }
    } finally { $reader.Dispose() }
}

function Get-PackShaders {
    $entries = [ordered]@{}
    foreach ($source in Get-ChildItem -LiteralPath (Join-Path $repo 'shaders/replace') -File | Sort-Object Name) {
        if ($source.Extension -eq '.hlsl') {
            $dxil = $source.BaseName + '.dxil'
            $names = @($dxil)
            $wide = Select-String -LiteralPath $source.FullName -Pattern '^\s*#include\s+"view_heap_layout.hlsli"\s*$' -Quiet
            if ($wide) { $names += "heap-2097152/$dxil" }
            if ($source.BaseName -eq '191ecaed66eea3b1.compute') {
                $names += "nvidia-od/$dxil"
                if ($wide) { $names += "nvidia-od/heap-2097152/$dxil" }
            }
            foreach ($name in $names) {
                $file = Join-Path $CompiledShaderDir $name
                Assert-Dxil $file
                $entries[$name] = $file
            }
        } elseif ($source.Extension -in '.interface', '.views') {
            $entries[$source.Name] = $source.FullName
        }
    }
    if ($entries.Count -eq 0) { throw 'No shader replacements were found in this checkout.' }
    return ,$entries
}

$archiveFile = Resolve-InputFile $OfficialArchive
$archiveHash = (Get-FileHash -LiteralPath $archiveFile -Algorithm SHA256).Hash
if ($archiveHash -cne $officialHash) {
    throw "Official $baseVersion Windows NVIDIA FULL ZIP SHA-256 mismatch. Expected $officialHash, got $archiveHash."
}
$native = Resolve-InputFile $NativePath
$nativeHash = (Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash
$CompiledShaderDir = (Resolve-Path -LiteralPath $CompiledShaderDir).ProviderPath
$shaders = Get-PackShaders
$launcherIco = if ($LauncherIcon) { Resolve-Icon $LauncherIcon }
$gameIco = if ($GameWindowIcon) { Resolve-Icon $GameWindowIcon }
$csc = Resolve-InputFile (Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe')
$sources = @(Get-ChildItem -LiteralPath $PSScriptRoot -File -Filter '*.cs' | Sort-Object Name | Select-Object -ExpandProperty FullName)
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ([IO.Path]::GetExtension($output) -ine '.exe') { throw 'OutputPath must end in .exe.' }
if (Test-Path -LiteralPath $output) { throw "Output already exists: $output" }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Add-PackStream([string]$Name, [IO.Stream]$Source) {
    $entry = $bundle.CreateEntry($Name)
    $entry.LastWriteTime = $entryTime
    $destination = $entry.Open()
    try { $Source.CopyTo($destination) } finally { $destination.Dispose() }
}

function Add-PackFile([string]$Name, [string]$File) {
    $source = [IO.File]::OpenRead($File)
    try { Add-PackStream $Name $source } finally { $source.Dispose() }
}

function Add-PackText([string]$Name, [string]$Text) {
    $entry = $bundle.CreateEntry($Name)
    $entry.LastWriteTime = $entryTime
    $writer = [IO.StreamWriter]::new($entry.Open(), [Text.UTF8Encoding]::new($false))
    try { $writer.Write($Text) } finally { $writer.Dispose() }
}

$outputDir = Split-Path -Parent $output
$staging = Join-Path $outputDir ('.larp-pack-' + [Guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($staging)
$bundlePath = Join-Path $staging 'LarpRuntime.zip'
$hashPath = Join-Path $staging 'LarpRuntime.sha256'
$stagedExe = Join-Path $staging ([IO.Path]::GetFileName($output))
$titleSource = Join-Path $staging 'LauncherTitle.cs'
$entryTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
try {
    $official = [IO.Compression.ZipFile]::OpenRead($archiveFile)
    try {
        $dlls = @($official.Entries | Where-Object FullName -match '^Larp/bin/(?:D3D12/|dlss/|fsr/)?[\w.-]+\.dll$' | Sort-Object FullName)
        foreach ($required in 'D3D12/D3D12Core.dll', 'dlss/nvngx_dlss.dll', 'fsr/amd_fidelityfx_loader_dx12.dll', 'vcruntime140.dll') {
            if ($dlls.FullName -cnotcontains "Larp/bin/$required") { throw "Official archive is missing $required." }
        }

        $bundle = [IO.Compression.ZipFile]::Open($bundlePath, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($dll in $dlls) {
                $source = $dll.Open()
                try { Add-PackStream $dll.FullName.Substring(5) $source } finally { $source.Dispose() }
            }
            Add-PackFile 'bin/larp.exe' $native
            if ($gameIco) { Add-PackFile 'bin/window.ico' $gameIco }
            foreach ($name in $shaders.Keys) { Add-PackFile "bin/shader-replace/$name" $shaders[$name] }
            Add-PackFile 'bin/launch.ps1' (Join-Path $PSScriptRoot 'Launch.ps1')
            Add-PackFile 'options.ini' (Join-Path $PSScriptRoot 'options.ini')
            $controls = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $repo 'docs/controls.example.ini')
            Add-PackText 'controls.example.ini' ($controls.Replace('keyboard_driving = 0', 'keyboard_driving = 1'))
            Add-PackFile 'LICENSE' (Join-Path $repo 'LICENSE')
            Add-PackText 'README.txt' ("Larp portable launcher v$version" + "`nSelect an existing game directory before launching Series S or Series X.`n")
            Add-PackText 'BUILD.txt' ((@(
                "Larp portable launcher v$version (Windows x64)"
                "Official Windows NVIDIA base $baseVersion $baseCommit"
                "Official FULL ZIP SHA-256 $archiveHash"
                "bin/larp.exe SHA-256 $nativeHash"
                "Replacement shaders and metadata: $($shaders.Count) files"
            ) -join "`n") + "`n")
        } finally { $bundle.Dispose() }
    } finally { $official.Dispose() }

    $bundleHash = (Get-FileHash -LiteralPath $bundlePath -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($hashPath, $bundleHash, [Text.Encoding]::ASCII)
    $compilerArgs = @(
        '/nologo', '/langversion:5', '/codepage:65001', '/target:winexe', '/platform:x64', '/optimize+', '/utf8output',
        '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', '/reference:System.IO.Compression.dll',
        '/reference:System.IO.Compression.FileSystem.dll', "/resource:$bundlePath,LarpRuntime.zip",
        "/resource:$hashPath,LarpRuntime.sha256", "/out:$stagedExe"
    )
    if ($launcherIco) { $compilerArgs += "/win32icon:$launcherIco" }
    if ($LauncherTitle) {
        $escapedTitle = -join ($LauncherTitle.ToCharArray() | ForEach-Object { '\u{0:x4}' -f [int]$_ })
        [IO.File]::WriteAllText($titleSource, @"
internal static partial class LauncherBranding
{
    internal const string Title = "$escapedTitle";
}
"@, [Text.Encoding]::ASCII)
        $compilerArgs += '/define:PORTABLE_LAUNCHER_TITLE'
        $sources += $titleSource
    }
    & $csc @compilerArgs @sources
    if ($LASTEXITCODE -ne 0) { throw "Launcher compiler exited $LASTEXITCODE." }
    $file = Get-Item -LiteralPath $stagedExe
    if ($file.VersionInfo.FileVersion -cne "$version.0") { throw 'Unexpected launcher version metadata.' }
    if ($LauncherTitle -and ($file.VersionInfo.ProductName -cne $LauncherTitle -or
        $file.VersionInfo.FileDescription -cne $LauncherTitle)) {
        throw 'Unexpected launcher title metadata.'
    }
    [IO.File]::Move($stagedExe, $output)

    [pscustomobject]@{
        Artifact = $output
        Bytes = (Get-Item -LiteralPath $output).Length
        SHA256 = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
        NativeSHA256 = $nativeHash
        BundleSHA256 = $bundleHash
        ShaderAndMetadataFiles = $shaders.Count
        RuntimeDlls = $dlls.Count
    } | ConvertTo-Json -Compress
} finally {
    if ([IO.File]::Exists($bundlePath)) { [IO.File]::Delete($bundlePath) }
    if ([IO.File]::Exists($hashPath)) { [IO.File]::Delete($hashPath) }
    if ([IO.File]::Exists($stagedExe)) { [IO.File]::Delete($stagedExe) }
    if ([IO.File]::Exists($titleSource)) { [IO.File]::Delete($titleSource) }
    [IO.Directory]::Delete($staging)
}
