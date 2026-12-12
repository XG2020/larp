[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$RuntimeDirectory,
    [string]$NativePath,
    [string]$CompiledShaderDir,
    [string]$OutputPath,
    [string]$LauncherIcon,
    [string]$GameWindowIcon,
    [ValidateLength(1, 63)][ValidatePattern('\A(?=.*\S)[^\p{Cc}]+\z')][string]$LauncherTitle,
    [string]$TrainerArchive,
    [string]$TrainerSourceDirectory,
    [string]$RadioPlugin,
    [string]$RadioBuildManifest
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).ProviderPath
$version = '1.1.21'
$trainerVersion = 'v0.10.1-alpha'
$trainerHash = 'EAE4D5C6810EFA65087279B0241FBA6A45CDFAA9B43CEE0549D60D37D0FEF537'
$trainerRelease = "https://github.com/ACDevkit/Kerosene/releases/tag/$trainerVersion"
$radioHash = 'AEE32DE6D9623A5D93B7508A1EEF138C4CAEF1E3273005374A17F9173CC356E7'
$radioRelease = 'https://github.com/Salutatorian/our-radio/releases/tag/v0.2.0'
. (Join-Path $PSScriptRoot 'OurRadioBuild.ps1')
$runtimeDir = (Resolve-Path -LiteralPath $RuntimeDirectory).ProviderPath
if (!(Test-Path -LiteralPath $runtimeDir -PathType Container)) { throw 'RuntimeDirectory must be a directory.' }
if (!$NativePath) { $NativePath = Join-Path $runtimeDir 'vodka.exe' }
if (!$CompiledShaderDir) { $CompiledShaderDir = Join-Path $repo 'target/shader-replace' }
if (!$OutputPath) { $OutputPath = Join-Path $repo "target/dist/GTA6启动器-v$version.exe" }

function Resolve-InputFile([string]$Path) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Missing input file: $Path" }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Input must be a regular file: $Path" }
    $item.FullName
}

function Resolve-Icon([string]$Path) {
    $icon = Resolve-InputFile $Path
    if ([IO.Path]::GetExtension($icon) -ine '.ico') { throw "Expected an .ico file: $Path" }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($icon))
    try {
        if ($reader.BaseStream.Length -lt 6 -or $reader.ReadUInt16() -ne 0 -or
            $reader.ReadUInt16() -ne 1 -or $reader.ReadUInt16() -eq 0) { throw "Invalid ICO header: $Path" }
    } finally { $reader.Dispose() }
    $icon
}

function Assert-Dxil([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead((Resolve-InputFile $Path)))
    try {
        if ($reader.BaseStream.Length -lt 32 -or $reader.ReadUInt32() -ne 0x43425844) { throw "Invalid DXIL container: $Path" }
        $reader.BaseStream.Position = 24
        if ($reader.ReadUInt32() -ne $reader.BaseStream.Length) { throw "Truncated DXIL container: $Path" }
    } finally { $reader.Dispose() }
}

function Assert-NativeX64([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead((Resolve-InputFile $Path)))
    try {
        if ($reader.BaseStream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5a4d) { throw "Expected a Windows x64 executable: $Path" }
        $reader.BaseStream.Position = 60
        $offset = $reader.ReadUInt32()
        if ($offset -gt $reader.BaseStream.Length - 6) { throw "Invalid PE header: $Path" }
        $reader.BaseStream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) { throw "Expected a Windows x64 executable: $Path" }
    } finally { $reader.Dispose() }
}

function Get-PackShaders {
    $entries = [ordered]@{}
    $expected = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($source in Get-ChildItem -LiteralPath (Join-Path $repo 'shaders/replace') -File) {
        $name = if ($source.Extension -eq '.hlsl') { $source.BaseName + '.dxil' }
            elseif ($source.Extension -in '.views', '.interface') { $source.Name } else { $null }
        if ($name) { [void]$expected.Add($name) }
    }
    # VODKA ships a single flat shader set. Do not mix shaders or heap variants from other forks.
    foreach ($file in Get-ChildItem -LiteralPath $CompiledShaderDir -Force | Sort-Object Name) {
        if ($file.PSIsContainer -or $file.Name -cnotmatch '^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface)$' -or !$expected.Contains($file.Name)) {
            throw "Foreign file in VODKA shader output: $($file.Name)"
        }
        $path = Resolve-InputFile $file.FullName
        if ($file.Extension -eq '.dxil') { Assert-Dxil $path }
        $entries[$file.Name] = $path
    }
    foreach ($name in $expected) {
        if (!$entries.Contains($name)) { throw "Missing VODKA shader output: $name" }
    }
    if ($entries.Count -eq 0) { throw 'No VODKA shader replacements found.' }
    return ,$entries
}

function Get-RuntimeDefinitions {
    # Read only the publisher manifest from VODKA's downloader, without executing its download section.
    $script = [IO.File]::ReadAllText((Join-Path $repo 'scripts/get-runtimes.ps1'))
    $begin = $script.IndexOf('function New-RuntimeFile')
    $end = $script.IndexOf('function Get-VerificationError', $begin)
    if ($begin -lt 0 -or $end -le $begin) { throw 'Cannot read VODKA runtime publisher manifest.' }
    & ([scriptblock]::Create($script.Substring($begin, $end - $begin) + '; return $runtimes'))
}

function Get-PackRuntimes {
    $definitions = Get-RuntimeDefinitions
    $files = [ordered]@{}
    $components = [Collections.Generic.List[string]]::new()
    foreach ($name in 'D3D12', 'DLSS', 'DLSSRR', 'DLSSINT8', 'Streamline', 'MFG', 'FSR', 'XeSS', 'SDL3') {
        $definition = $definitions[$name]
        $folder = if ($definition.Folder) { Join-Path $runtimeDir $definition.Folder } else { $runtimeDir }
        $present = @($definition.Files | Where-Object { Test-Path -LiteralPath (Join-Path $folder $_.Name) -PathType Leaf })
        if (!$present.Count) {
            if ($name -in 'D3D12', 'DLSS', 'FSR', 'SDL3') { throw "RuntimeDirectory is missing required $name runtime. Run scripts/get-runtimes.ps1 first." }
            continue
        }
        foreach ($member in $definition.Files) {
            $file = Resolve-InputFile (Join-Path $folder $member.Name)
            $digest = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            if ($digest -ine $member.Sha256) { throw "VODKA $name publisher SHA-256 mismatch: $($member.Name)" }
            $dll = [IO.Path]::GetExtension($file) -ieq '.dll'
            if ($dll -and $definition.Signer) {
                $signature = Get-AuthenticodeSignature -LiteralPath $file
                if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch ('^CN=' + [regex]::Escape($definition.Signer) + '(,|$)')) {
                    throw "VODKA $name requires a valid $($definition.Signer) signature: $($member.Name)"
                }
            }
            $relative = $member.Name.Replace('\', '/')
            $target = if ($dll -or [IO.Path]::GetExtension($file) -ieq '.ini') {
                if ($definition.Folder) { "bin/$($definition.Folder)/$relative" } else { "bin/$relative" }
            } else { "licenses/$($name.ToLowerInvariant())/$relative" }
            $files[$target] = $file
        }
        $components.Add($name)
    }
    if ($components.Contains('Streamline')) { $files['bin/streamline/nvngx_dlss.dll'] = $files['bin/dlss/nvngx_dlss.dll'] }
    return @{ Files = $files; Components = $components }
}

$native = Resolve-InputFile $NativePath
Assert-NativeX64 $native
$nativeHash = (Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash
$CompiledShaderDir = (Resolve-Path -LiteralPath $CompiledShaderDir).ProviderPath
$shaders = Get-PackShaders
$runtime = Get-PackRuntimes
$bundleXeSS = $runtime.Components.Contains('XeSS')
$bundleXeFG = $bundleXeSS
$bundleStreamline = $runtime.Components.Contains('Streamline')
if ($TrainerSourceDirectory -and !$TrainerArchive) { throw '-TrainerSourceDirectory requires -TrainerArchive.' }
$trainerFile = if ($TrainerArchive) { Resolve-InputFile $TrainerArchive }
if ($RadioPlugin -and !$trainerFile) { throw 'Our Radio requires the ViceHook bridge from -TrainerArchive.' }
if ($RadioBuildManifest -and !$RadioPlugin) { throw '-RadioBuildManifest requires -RadioPlugin.' }
$radioFile = if ($RadioPlugin) { Resolve-InputFile $RadioPlugin }
$radioBuild = if ($RadioBuildManifest) { Assert-OurRadioBuild $RadioBuildManifest $radioFile }
if ($radioFile) {
    Assert-NativeX64 $radioFile
    $radioDigest = (Get-FileHash -LiteralPath $radioFile -Algorithm SHA256).Hash
    if (!$radioBuild -and $radioDigest -cne $radioHash) { throw "Our Radio v0.2.0 SHA-256 mismatch. Expected $radioHash, or a verified -RadioBuildManifest." }
}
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

function Add-PackTrainer([string]$Path, [string]$MenuPath) {
    $prefix = 'optional/kerosene'
    # Larp visits the top-level mods folder first, so ViceHook provides the plugin imports
    # before Larp reaches Kerosene in the second mod root.
    $files = [ordered]@{ 'mods/ViceHook.dll' = "$prefix/mods/ViceHook.dll" }
    foreach ($name in 'Kerosene/locations.txt', 'Kerosene/peds.txt',
        'Kerosene/scenarios.txt', 'Kerosene/vehicles.txt', 'Kerosene/weapons.txt',
        'Kerosene/locales/en-US.ini', 'Kerosene/locales/zh-CN.ini') {
        $files["mods/$name"] = "$prefix/bin/mods/$name"
    }
    foreach ($name in 'Kerosene-LICENSE.txt', 'ViceHook-LICENSE.txt', 'ViceHook-NOTICE.md', 'THIRD-PARTY.txt') {
        $files["licenses/$name"] = "licenses/kerosene/$name"
    }

    $trainerStream = [IO.File]::OpenRead($Path)
    try {
        $digest = (Get-FileHash -InputStream $trainerStream -Algorithm SHA256).Hash
        if ($digest -cne $trainerHash) {
            throw "Kerosene $trainerVersion Larp ZIP SHA-256 mismatch. Expected $trainerHash, got $digest."
        }
        $trainerStream.Position = 0
        $trainer = [IO.Compression.ZipArchive]::new($trainerStream, [IO.Compression.ZipArchiveMode]::Read, $true)
        try {
            foreach ($name in $files.Keys) {
                $entry = $trainer.GetEntry($name)
                if (!$entry -or $entry.Length -eq 0) { throw "Kerosene archive is missing $name." }
                $source = $entry.Open()
                try { Add-PackStream $files[$name] $source } finally { $source.Dispose() }
            }
        } finally { $trainer.Dispose() }
    } finally { $trainerStream.Dispose() }

    $menuArgs = @{ OutputPath = $MenuPath }
    if ($TrainerSourceDirectory) { $menuArgs.SourceDirectory = $TrainerSourceDirectory }
    & (Join-Path $PSScriptRoot 'kerosene/Build-Menu.ps1') @menuArgs | Out-Host
    $menu = [IO.File]::OpenRead($MenuPath)
    try {
        $menuHash = (Get-FileHash -InputStream $menu -Algorithm SHA256).Hash
        $menu.Position = 0
        Add-PackStream "$prefix/bin/mods/Kerosene.asi" $menu
    } finally { $menu.Dispose() }

    $data = "$prefix/bin/mods/Kerosene"
    Add-PackText "$data/settings.ini" ((
        'language=zh-CN', 'menu_key=F4', 'ghost_key=End', 'pricedown_headings=0',
        'holiday_2026=1', 'theme_file=compact.ini'
    ) -join "`n")
    Add-PackText "$data/themes/compact.ini" ((
        'name=Compact Christmas', 'base=Christmas', 'candy_cane=1'
    ) -join "`n")
    Add-PackFile 'licenses/kerosene/MinHook-LICENSE.txt' (Join-Path $PSScriptRoot 'licenses/MinHook-LICENSE.txt')
    return $menuHash
}


$outputDir = Split-Path -Parent $output
$staging = Join-Path $outputDir ('.vodka-pack-' + [Guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($staging)
$bundlePath = Join-Path $staging 'LarpRuntime.zip'
$hashPath = Join-Path $staging 'LarpRuntime.sha256'
$stagedExe = Join-Path $staging ([IO.Path]::GetFileName($output))
$titleSource = Join-Path $staging 'LauncherTitle.cs'
$requirementsSource = Join-Path $staging 'BundleRequirements.cs'
$trainerMenuPath = Join-Path $staging 'Kerosene.asi'
$entryTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
try {
    $bundle = [IO.Compression.ZipFile]::Open($bundlePath, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in $runtime.Files.Keys) { Add-PackFile $name $runtime.Files[$name] }
        Add-PackFile 'bin/vodka.exe' $native
        if ($gameIco) { Add-PackFile 'bin/window.ico' $gameIco }
        foreach ($name in $shaders.Keys) { Add-PackFile "bin/shader-replace/$name" $shaders[$name] }
        Add-PackFile 'bin/launch.ps1' (Join-Path $PSScriptRoot 'Launch.ps1')
        Add-PackFile 'options.ini' (Join-Path $PSScriptRoot 'options.ini')
        Add-PackFile 'controls.example.ini' (Join-Path $PSScriptRoot 'controls.example.ini')
        Add-PackFile 'LICENSE' (Join-Path $repo 'LICENSE')
        foreach ($name in 'D3D12MA-LICENSE.txt', 'D3D12MA-NOTICES.txt') {
            $sourceName = if ($name -eq 'D3D12MA-LICENSE.txt') { 'LICENSE.txt' } else { 'NOTICES.txt' }
            Add-PackFile "licenses/$name" (Join-Path $repo "crates/larp-gpu/d3d12ma/$sourceName")
        }
        Add-PackFile 'licenses/VI-Ultrawide-CREDITS.txt' (Join-Path $repo 'crates/larp-ultrawide/CREDITS.txt')
        $readme = @(
            'GTA6启动器 1.1.21（Windows x64）'
            '选择现有游戏目录，使用 Series S 或 Series X 启动。个人设置、存档和缓存保存在所选数据目录。'
            '按 F10 打开游戏设置，F9 显示性能面板。设置页提供超分、帧生成、输入和显示选项。'
            '此版本内置完整运行文件，请保持整包完整。'
            '高级启动设置中可选择窗口、无边框和宽屏输出。更改输出分辨率后请重新启动游戏。'
        )
        if ($bundleXeFG) { $readme += '高级启动设置 → NVIDIA 兼容 → 帧生成后端选择 Intel XeFG 后，下次启动游戏启用固定 2×；更改后端或倍数需重启游戏。' }
        if ($bundleStreamline) { $readme += '高级启动设置 → NVIDIA 兼容 → 帧生成后端可选择 NVIDIA Streamline。' }
        if ($trainerFile) { $readme += '在模组管理中启用内置 Kerosene 修改器，进入剧情模式后按 F4 打开中文菜单。' }
        if ($radioFile) { $readme += '在模组管理中启用个人电台，在电台设置页选择音乐目录并保存电台名称。电台和修改器可以独立启用。' }
        Add-PackText 'README.txt' (($readme -join "`n") + "`n")
        $revision = & git -C $repo rev-parse HEAD
        if ($LASTEXITCODE) { throw 'Cannot determine VODKA source revision.' }
        $build = @(
            'GTA6 portable launcher v1.1.21 (Windows x64)'
            'Runtime baseline: selected Vodka 0.6.2 compatibility fixes and 0.6.3 startup/reflection hotfix (b41937665944205050d39aca516887a53b2796c9)'
            'Preserved tiled DLSS scaling and Series X-only Native eligibility; DLAA uses exact output; experimental Series S Native is excluded'
            "Vodka source revision $revision (custom changes in this checkout)"
            "bin/vodka.exe SHA-256 $nativeHash"
            "Replacement shaders and metadata: $($shaders.Count) files"
            "Publisher runtimes: $($runtime.Components -join ', ')"
        )
        foreach ($name in $runtime.Files.Keys) { $build += "$name SHA-256 $((Get-FileHash -LiteralPath $runtime.Files[$name] -Algorithm SHA256).Hash)" }
        if ($trainerFile) {
            $trainerMenuHash = Add-PackTrainer $trainerFile $trainerMenuPath
            $build += "Optional Kerosene $trainerVersion (Larp ABI), $trainerRelease"
            $build += "Kerosene input ZIP SHA-256 $trainerHash"
            $build += "Custom Kerosene.asi SHA-256 $trainerMenuHash"
        }
        if ($radioFile) {
            Add-PackFile 'optional/our-radio/bin/mods/our-radio.asi' $radioFile
            Add-PackFile 'optional/our-radio/bin/RadioLibrary.ps1' (Join-Path $PSScriptRoot 'RadioLibrary.ps1')
            $build += "Optional Our Radio v0.2.0, $radioRelease"
            $build += "our-radio.asi SHA-256 $radioDigest"
            if ($radioBuild) {
                Add-PackFile 'licenses/our-radio/build-manifest.json' $radioBuild.ManifestPath
                Add-PackFile 'licenses/our-radio/volume.rs' (Join-Path $radioBuild.SourceDirectory 'src/volume.rs')
                $build += "Custom Our Radio patch $($radioBuild.Manifest.Patch), upstream $($radioBuild.Manifest.UpstreamCommit)"
                $build += "Our Radio source archive SHA-256 $($radioBuild.Manifest.ArchiveSha256)"
                $build += "Our Radio volume module SHA-256 $($radioBuild.Manifest.ModuleSha256)"
                $build += "Our Radio build manifest SHA-256 $((Get-FileHash -LiteralPath $radioBuild.ManifestPath -Algorithm SHA256).Hash)"
                $build += 'Our Radio verification: 2 rodio idle-output regressions passed; gameplay audio not tested'
            }
        }
        if ($launcherIco) { $build += "Launcher EXE icon SHA-256 $((Get-FileHash -LiteralPath $launcherIco).Hash)" }
        if ($gameIco) { $build += "Game window icon SHA-256 $((Get-FileHash -LiteralPath $gameIco).Hash)" }
        Add-PackText 'BUILD.txt' (($build -join "`n") + "`n")
    } finally { $bundle.Dispose() }
    $bundleHash = (Get-FileHash -LiteralPath $bundlePath -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($hashPath, $bundleHash, [Text.Encoding]::ASCII)
    $requiredPaths = @($runtime.Files.Keys) + @($shaders.Keys | ForEach-Object { "bin/shader-replace/$_" })
    if ($gameIco) { $requiredPaths += 'bin/window.ico' }
    $requiredLiterals = @($requiredPaths | Sort-Object -Unique | ForEach-Object { '@"' + $_.Replace('"', '""') + '"' })
    [IO.File]::WriteAllText($requirementsSource, (
        'internal static partial class StandaloneRuntime { private static readonly string[] PackRequiredFiles = { ' +
        ($requiredLiterals -join ', ') + ' }; }'
    ), [Text.Encoding]::ASCII)
    $sources += $requirementsSource
    $compilerArgs = @(
        '/nologo', '/langversion:5', '/codepage:65001', '/target:winexe', '/platform:x64', '/optimize+', '/utf8output',
        '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', '/reference:System.IO.Compression.dll',
        '/reference:System.IO.Compression.FileSystem.dll', '/define:PACKED_RUNTIME_REQUIREMENTS', "/resource:$bundlePath,LarpRuntime.zip",
        "/resource:$hashPath,LarpRuntime.sha256", "/out:$stagedExe"
    )
    if ($trainerFile) { $compilerArgs += '/define:BUNDLED_KEROSENE' }
    if ($radioFile) { $compilerArgs += '/define:BUNDLED_OUR_RADIO' }
    if ($bundleStreamline) { $compilerArgs += '/define:BUNDLED_STREAMLINE' }
    if ($bundleXeSS) { $compilerArgs += '/define:BUNDLED_XESS' }
    if ($bundleXeFG) { $compilerArgs += '/define:BUNDLED_XEFG' }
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
    if ($file.VersionInfo.FileVersion -cne '1.1.21.0') { throw 'Unexpected launcher version metadata.' }
    if ($LauncherTitle -and ($file.VersionInfo.ProductName -cne $LauncherTitle -or $file.VersionInfo.FileDescription -cne $LauncherTitle)) {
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
        RuntimeFiles = $runtime.Files.Count
        RuntimeComponents = @($runtime.Components)
        TrainerMenuSHA256 = $trainerMenuHash
    } | ConvertTo-Json -Depth 3 -Compress
} finally {
    foreach ($file in $bundlePath, $hashPath, $stagedExe, $titleSource, $requirementsSource, $trainerMenuPath) {
        if ([IO.File]::Exists($file)) { [IO.File]::Delete($file) }
    }
    [IO.Directory]::Delete($staging)
}
