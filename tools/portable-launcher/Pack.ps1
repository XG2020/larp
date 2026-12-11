[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$OfficialArchive,
    [string]$NativePath,
    [string]$CompiledShaderDir,
    [string]$OutputPath,
    [string]$LauncherIcon,
    [string]$GameWindowIcon,
    [ValidateLength(1, 63)][ValidatePattern('\A(?=.*\S)[^\p{Cc}]+\z')][string]$LauncherTitle,
    [string]$TrainerArchive,
    [string]$TrainerSourceDirectory,
    [string]$RadioPlugin,
    [string]$StreamlineSdkArchive,
    [string]$XeSSRuntimeDirectory
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).ProviderPath
$baseVersion = 'v1.1.12'
$baseCommit = '0890fd3009923a129944a3ae8eff21adc47c72c7'
$officialHash = '26EAB6AF6213767B671CA43051541E0BAD38EE9A826B1352A8AA4A9D1E2B02BD'
$version = '1.1.19'
$trainerVersion = 'v0.10.1-alpha'
$trainerHash = 'EAE4D5C6810EFA65087279B0241FBA6A45CDFAA9B43CEE0549D60D37D0FEF537'
$trainerRelease = "https://github.com/ACDevkit/Kerosene/releases/tag/$trainerVersion"
$radioHash = 'AEE32DE6D9623A5D93B7508A1EEF138C4CAEF1E3273005374A17F9173CC356E7'
$radioRelease = 'https://github.com/Salutatorian/our-radio/releases/tag/v0.2.0'
$xessRelease = 'https://github.com/intel/xess/releases/tag/v3.0.2'
$xessMembers = [ordered]@{
    'libxess.dll' = '251659DD84A3E84DE67C886A4186E01F3ECA49B00641906FE38BB6B807E5D5B7'
    'LICENSE.txt' = '784BE42C39A4A4D03CF85D88E15E59D75828FCA773CE45B8DBFFFBD7EAF208DF'
    'third-party-programs.txt' = 'E8D8899DBFC4DE0E8CA25560BE9358E03C1405D7C956D20A1838C3C709B9B51C'
}
$xefgMembers = [ordered]@{
    'libxess_fg.dll' = 'EC5E0C65E075570C6EDE72618BB666D0BE0C2E10B2EA9762C0FE8CB8E375AB27'
    'libxell.dll' = 'D2030DCD694FDA8F2EC7E044B13E6DB8F0B56D4BA9113A5EFAD334E3F3DED8C7'
}
$streamlineVersion = 'v2.14.16'
$streamlineRelease = "https://github.com/NVIDIA-RTX/Streamline/releases/tag/$streamlineVersion"
# Byte-for-byte x64 production members from the official release, excluding the development SDK.
$streamlineMembers = [ordered]@{
    'bin/x64/sl.interposer.dll'     = 'B1D7395AEBD7B9722841D64DCF7433680020B6A8E421F851C16D5BA0C2182EDF'
    'bin/x64/sl.common.dll'         = '38EEA3B4209AFC455636EA372B5933D65FCC13BECEC6C84D101DCFC4D8648F75'
    'bin/x64/sl.dlss_g.dll'         = '3ED9538DF724993BEA8A050195A6A78B9C8C8A566D5B05ADE477AAB3C390E90F'
    'bin/x64/sl.reflex.dll'         = '443577E869352436FF7EC8F4D9C90418D3E95368436CE219261E0F4F07A38122'
    'bin/x64/sl.pcl.dll'            = '5698C38E722318681F215C9FE68E45B9BEDD51378ACC699D8EEE26E961E57770'
    'bin/x64/nvngx_dlssg.dll'       = '8D59D49B36410DD6B62FEF2503A5871D347415BD85D943FA0848563A95DD50C7'
    'bin/x64/nvngx_dlss.license.txt' = '3027F23CA5A46DD9CB8183FBD522983A86F64D7DAAC5982912BF9F214671F294'
    'bin/x64/reflex.license.txt'    = 'EBF83C07FB3B2939908C3795D887AFDE3161C89A28BA391724EFC784CE1BDABE'
    'license.txt'                 = '7B6F23E7D6F3AD6292F9308D2B42CDC3D82AE4E9B2ABB55F230279D83BEDD43D'
    '3rd-party-licenses.md'         = 'CB251639994465F31D2178C16ACEDF1FF4F9CEF1C370A09782ED36D4C86C1DCA'
}
if (!$NativePath) { $NativePath = Join-Path $repo 'target/release/larp.exe' }
if (!$CompiledShaderDir) { $CompiledShaderDir = Join-Path $repo 'target/shader-replace' }
if (!$OutputPath) {
    $suffix = if ($TrainerArchive) { '-F4' } else { '' }
    if ($RadioPlugin) { $suffix += '-Radio' }
    $OutputPath = Join-Path $repo "target/dist/LarpLauncher-v$version$suffix.exe"
}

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
if ($TrainerSourceDirectory -and !$TrainerArchive) { throw '-TrainerSourceDirectory requires -TrainerArchive.' }
$trainerFile = if ($TrainerArchive) { Resolve-InputFile $TrainerArchive }
if ($RadioPlugin -and !$trainerFile) { throw 'Our Radio requires the ViceHook bridge from -TrainerArchive.' }
$radioFile = if ($RadioPlugin) { Resolve-InputFile $RadioPlugin }
$streamlineFile = if ($StreamlineSdkArchive) { Resolve-InputFile $StreamlineSdkArchive }
$xessDir = if ($XeSSRuntimeDirectory) { (Resolve-Path -LiteralPath $XeSSRuntimeDirectory).ProviderPath }
$xessBin = $xessDir
$bundleXeFG = $false
if ($xessDir) {
    $sdkBin = Join-Path $xessDir 'bin'
    if (!(Test-Path -LiteralPath (Join-Path $xessDir 'libxess.dll') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $sdkBin 'libxess.dll') -PathType Leaf)) {
        $xessBin = $sdkBin
    }
    $xefgPresent = @($xefgMembers.Keys | Where-Object { Test-Path -LiteralPath (Join-Path $xessBin $_) })
    if ($xefgPresent.Count -gt 0 -and $xefgPresent.Count -ne $xefgMembers.Count) {
        throw 'Intel XeFG requires both libxess_fg.dll and libxell.dll.'
    }
    $bundleXeFG = $xefgPresent.Count -eq $xefgMembers.Count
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

function Add-PackXeSS([Collections.IDictionary]$Members) {
    foreach ($name in $Members.Keys) {
        $library = [IO.Path]::GetExtension($name) -ieq '.dll'
        $directory = if ($library) { $xessBin } else { $xessDir }
        $path = Resolve-InputFile (Join-Path $directory $name)
        $stream = [IO.File]::OpenRead($path)
        try {
            if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -cne $Members[$name]) {
                throw "Intel XeSS SDK v3.0.2 component digest differs: $name"
            }
            $stream.Position = 0
            if ($library) {
                $signature = Get-AuthenticodeSignature -LiteralPath $path
                if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)O=Intel Corporation(?:,|$)') {
                    throw "Intel XeSS runtime $name must have a valid Intel Corporation signature ($($signature.Status))."
                }
                Add-PackStream "bin/xess/$name" $stream
            } else {
                Add-PackStream "licenses/xess/$name" $stream
            }
        } finally { $stream.Dispose() }
    }
}

function Add-PackStreamline([string]$Path) {
    $archiveSource = [IO.File]::OpenRead($Path)
    try {
        $digest = (Get-FileHash -InputStream $archiveSource -Algorithm SHA256).Hash
        $archiveSource.Position = 0
        $sdk = [IO.Compression.ZipArchive]::new($archiveSource, [IO.Compression.ZipArchiveMode]::Read, $true)
        try {
            foreach ($name in $streamlineMembers.Keys) {
                $matches = @($sdk.Entries | Where-Object { $_.FullName -ceq $name })
                if ($matches.Count -ne 1) { throw "Streamline $streamlineVersion needs exactly one $name." }
                $entry = $matches[0]
                $source = $entry.Open()
                try { $memberHash = (Get-FileHash -InputStream $source -Algorithm SHA256).Hash }
                finally { $source.Dispose() }
                if ($memberHash -cne $streamlineMembers[$name]) {
                    throw "Streamline $streamlineVersion production SHA-256 mismatch for $name."
                }
                $leaf = [IO.Path]::GetFileName($name)
                $source = $entry.Open()
                try {
                    if ($leaf.EndsWith('.dll', [StringComparison]::OrdinalIgnoreCase)) {
                        $verifyFile = Join-Path $staging 'streamline-signature.dll'
                        try {
                            $verify = [IO.File]::Open($verifyFile, 'CreateNew', 'Write', 'None')
                            try { $source.CopyTo($verify) } finally { $verify.Dispose() }
                            $signature = Get-AuthenticodeSignature -LiteralPath $verifyFile
                            if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)O=NVIDIA Corporation(?:,|$)') {
                                throw "Streamline signature of $leaf is not valid NVIDIA Authenticode ($($signature.Status))."
                            }
                            Add-PackFile "bin/streamline/$leaf" $verifyFile
                        } finally {
                            if ([IO.File]::Exists($verifyFile)) { [IO.File]::Delete($verifyFile) }
                        }
                    } else {
                        Add-PackStream "licenses/streamline/$leaf" $source
                    }
                } finally { $source.Dispose() }
            }
        } finally { $sdk.Dispose() }
        return $digest
    } finally { $archiveSource.Dispose() }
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
$staging = Join-Path $outputDir ('.larp-pack-' + [Guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($staging)
$bundlePath = Join-Path $staging 'LarpRuntime.zip'
$hashPath = Join-Path $staging 'LarpRuntime.sha256'
$stagedExe = Join-Path $staging ([IO.Path]::GetFileName($output))
$titleSource = Join-Path $staging 'LauncherTitle.cs'
$trainerMenuPath = Join-Path $staging 'Kerosene.asi'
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
            $readme = @(
                "Larp portable launcher v$version"
                'Select an existing game directory before launching Series S or Series X.'
                'On retail build 1.0.2.1, select 3440x1440, 3840x1200 or 5120x1440 for native SDR ultrawide output under Advanced Startup Settings > Display. Restart the game to use the new resolution.'
                'Set Display Mode to follow the game to remember Alt+Enter switches between windowed and borderless. An explicit startup override takes priority.'
            )
            if ($bundleXeFG) {
                $readme += '', 'Choose Intel XeFG (2x) under Advanced Startup Settings > NVIDIA Compatibility > Frame Generation Backend.'
                $readme += 'In the F10 menu, choose DLSS, FSR, DittoSR, or XeSS-SR and set Frame Generation to 2x.'
                $readme += 'Press F9 for base FPS, XeFG output FPS and the last Intel SDK present count (2 includes one generated frame, 1 is a base frame, a dash means no SDK report).'
                $readme += 'XeFG uses Intel XeLL for latency reduction.'
            }
            if ($streamlineFile) {
                $readme += '', 'Choose NVIDIA Streamline under Advanced Startup Settings > NVIDIA Compatibility > Frame Generation Backend.'
            }
            if ($trainerFile) {
                $readme += '', 'Enable the bundled Kerosene trainer in Mod Management. Press F4 in story mode to open the Chinese menu.'
            }
            if ($radioFile) {
                $readme += 'Enable Our Radio in Mod Management. Select a local music folder and save the station name in Radio Settings before starting the game.'
                $readme += 'The trainer and personal radio can be enabled independently or together.'
            }
            Add-PackText 'README.txt' (($readme -join "`n") + "`n")
            $build = @(
                "Larp portable launcher v$version (Windows x64)"
                "Official Windows NVIDIA base $baseVersion $baseCommit"
                "Official FULL ZIP SHA-256 $archiveHash"
                "bin/larp.exe SHA-256 $nativeHash"
                "Replacement shaders and metadata: $($shaders.Count) files"
            )
            if ($trainerFile) {
                $trainerMenuHash = Add-PackTrainer $trainerFile $trainerMenuPath
                $build += "Optional Kerosene $trainerVersion (Larp), $trainerRelease"
                $build += "Kerosene Larp ZIP SHA-256 $trainerHash"
                $build += "Custom Kerosene.asi SHA-256 $trainerMenuHash (compact settings menu)"
                $build += "Kerosene menu patch SHA-256 $((Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'kerosene/menu-options.patch')).Hash)"
            }
            if ($radioFile) {
                $radioStream = [IO.File]::OpenRead($radioFile)
                try {
                    if ((Get-FileHash -InputStream $radioStream -Algorithm SHA256).Hash -cne $radioHash) {
                        throw "Our Radio v0.2.0 SHA-256 mismatch. Expected $radioHash."
                    }
                    $radioStream.Position = 0
                    Add-PackStream 'optional/our-radio/bin/mods/our-radio.asi' $radioStream
                } finally { $radioStream.Dispose() }
                Add-PackFile 'optional/our-radio/bin/RadioLibrary.ps1' (Join-Path $PSScriptRoot 'RadioLibrary.ps1')
                $build += "Optional Our Radio v0.2.0 by Salutatorian, $radioRelease"
                $build += "our-radio.asi SHA-256 $radioHash"
            }
            if ($streamlineFile) {
                $streamlineArchiveHash = Add-PackStreamline $streamlineFile
                # The shared NGX context starts in Streamline's plug-in folder.
                # Keep the exact super-resolution model from the pinned FULL archive there too.
                $sharedSrModel = $official.GetEntry('Larp/bin/dlss/nvngx_dlss.dll')
                $source = $sharedSrModel.Open()
                try { Add-PackStream 'bin/streamline/nvngx_dlss.dll' $source } finally { $source.Dispose() }
                $build += "Optional NVIDIA Streamline $streamlineVersion production x64, $streamlineRelease"
                $build += "Streamline input ZIP SHA-256 $streamlineArchiveHash (production members pinned individually)"
                $build += 'Streamline uses the same pinned DLSS-SR model as bin/dlss'
            }
            if ($xessDir) {
                Add-PackXeSS $xessMembers
                $build += "Intel XeSS-SR 2.0.2.68 from SDK v3.0.2, $xessRelease"
                $build += "libxess.dll SHA-256 $($xessMembers['libxess.dll'])"
                if ($bundleXeFG) {
                    Add-PackXeSS $xefgMembers
                    $build += "Intel XeSS-FG 1.3.1.78 and XeLL 1.3.2.10 from SDK v3.0.2, $xessRelease"
                    foreach ($name in $xefgMembers.Keys) {
                        $build += "$name SHA-256 $($xefgMembers[$name])"
                    }
                }
            }
            if ($launcherIco) { $build += "Launcher EXE icon SHA-256 $((Get-FileHash -LiteralPath $launcherIco).Hash)" }
            if ($gameIco) { $build += "Game window icon SHA-256 $((Get-FileHash -LiteralPath $gameIco).Hash)" }
            Add-PackText 'BUILD.txt' (($build -join "`n") + "`n")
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
    if ($trainerFile) { $compilerArgs += '/define:BUNDLED_KEROSENE' }
    if ($radioFile) { $compilerArgs += '/define:BUNDLED_OUR_RADIO' }
    if ($streamlineFile) { $compilerArgs += '/define:BUNDLED_STREAMLINE' }
    if ($xessDir) { $compilerArgs += '/define:BUNDLED_XESS' }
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
    if ($file.VersionInfo.FileVersion -cne "$version.0") { throw 'Unexpected launcher version metadata.' }
    if ($LauncherTitle -and ($file.VersionInfo.ProductName -cne $LauncherTitle -or
        $file.VersionInfo.FileDescription -cne $LauncherTitle)) {
        throw 'Unexpected launcher title metadata.'
    }
    [IO.File]::Move($stagedExe, $output)

    $result = [ordered]@{
        Artifact = $output
        Bytes = (Get-Item -LiteralPath $output).Length
        SHA256 = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
        NativeSHA256 = $nativeHash
        BundleSHA256 = $bundleHash
        ShaderAndMetadataFiles = $shaders.Count
        RuntimeDlls = $dlls.Count
    }
    if ($trainerFile) {
        $result['TrainerVersion'] = $trainerVersion
        $result['TrainerArchiveSHA256'] = $trainerHash
        $result['TrainerMenuSHA256'] = $trainerMenuHash
    }
    if ($radioFile) { $result['RadioPluginSHA256'] = $radioHash }
    if ($streamlineFile) {
        $result['StreamlineVersion'] = $streamlineVersion
        $result['StreamlineArchiveSHA256'] = $streamlineArchiveHash
    }
    if ($xessDir) { $result['XeSSRuntimeSHA256'] = $xessMembers['libxess.dll'] }
    if ($bundleXeFG) {
        $result['XeFGRuntimeSHA256'] = $xefgMembers['libxess_fg.dll']
        $result['XeLLRuntimeSHA256'] = $xefgMembers['libxell.dll']
    }
    if ($launcherIco) { $result['LauncherIconSHA256'] = (Get-FileHash -LiteralPath $launcherIco).Hash }
    if ($gameIco) { $result['GameWindowIconSHA256'] = (Get-FileHash -LiteralPath $gameIco).Hash }
    [pscustomobject]$result | ConvertTo-Json -Compress
} finally {
    if ([IO.File]::Exists($bundlePath)) { [IO.File]::Delete($bundlePath) }
    if ([IO.File]::Exists($hashPath)) { [IO.File]::Delete($hashPath) }
    if ([IO.File]::Exists($stagedExe)) { [IO.File]::Delete($stagedExe) }
    if ([IO.File]::Exists($titleSource)) { [IO.File]::Delete($titleSource) }
    if ([IO.File]::Exists($trainerMenuPath)) { [IO.File]::Delete($trainerMenuPath) }
    [IO.Directory]::Delete($staging)
}
