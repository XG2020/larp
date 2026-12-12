$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$launcher = Split-Path -Parent $PSScriptRoot
$storage = Join-Path $launcher 'LauncherStorage.cs'
$csc = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = [IO.Directory]::CreateDirectory((Join-Path $tempRoot ('LarpRuntimeTest-' + [Guid]::NewGuid().ToString('N')))).FullName

function Assert-Equal($Expected, $Actual, [string]$Check) {
    if ($Expected -cne $Actual) { throw "$Check (expected '$Expected', received '$Actual')" }
}

function New-Fixture([string]$Name, [string]$Bundle, [string]$Hash,
                     [switch]$BundledTrainer, [switch]$BundledStreamline, [switch]$BundledXeSS, [switch]$BundledXeFG,
                     [string[]]$PackedFiles) {
    $assemblyPath = Join-Path $work "$Name.dll"
    $compilerArgs = @(
        '/nologo', '/langversion:5', '/codepage:65001', '/target:library', '/platform:x64',
        '/reference:System.IO.Compression.dll', "/resource:$Bundle,LarpRuntime.zip", "/out:$assemblyPath"
    )
    if ($Hash) {
        $hashPath = Join-Path $work "$Name.sha256"
        [IO.File]::WriteAllText($hashPath, $Hash, [Text.Encoding]::ASCII)
        $compilerArgs += "/resource:$hashPath,LarpRuntime.sha256"
    }
    if ($BundledStreamline) { $compilerArgs += '/define:BUNDLED_STREAMLINE' }
    if ($BundledXeSS) { $compilerArgs += '/define:BUNDLED_XESS' }
    if ($BundledXeFG) { $compilerArgs += '/define:BUNDLED_XEFG' }
    if ($PackedFiles) {
        $requirements = Join-Path $work "$Name-requirements.cs"
        $literals = @($PackedFiles | ForEach-Object { '@"' + $_.Replace('"', '""') + '"' })
        [IO.File]::WriteAllText($requirements, ('internal static partial class StandaloneRuntime { private static readonly string[] PackRequiredFiles = { ' +
            ($literals -join ', ') + ' }; }'))
        $compilerArgs += '/define:PACKED_RUNTIME_REQUIREMENTS', $requirements
    }
    if ($BundledTrainer) {
        $runner = Join-Path $work 'TrainerFixture.cs'
        [IO.File]::WriteAllText($runner, @'
using System.Threading;
using System.Threading.Tasks;

internal static class TrainerFixture
{
    internal static string[] PrepareConcurrently(string root)
    {
        using (var start = new ManualResetEvent(false))
        {
            var work = new Task<string>[4];
            for (int n = 0; n < work.Length; n++)
            {
                bool enabled = n % 2 != 0;
                work[n] = Task.Factory.StartNew(delegate {
                    start.WaitOne();
                    return StandaloneRuntime.PrepareForLaunch(root, enabled);
                });
            }
            start.Set();
            Task.WaitAll(work);
            var result = new string[work.Length];
            for (int n = 0; n < work.Length; n++) result[n] = work[n].Result;
            return result;
        }
    }
}
'@)
        $compilerArgs += '/define:BUNDLED_KEROSENE', $runner
    }
    & $csc @compilerArgs $storage (Join-Path $launcher 'OurRadioSettings.cs')
    if ($LASTEXITCODE -ne 0) { throw "Fixture compilation failed ($Name)" }
    $assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($assemblyPath))
    $assembly.GetType('StandaloneRuntime', $true)
}

function Invoke-Prepare([type]$Runtime, [string]$Root) {
    $Runtime.GetMethod('Prepare', [Reflection.BindingFlags]'Static,NonPublic').Invoke($null, [object[]]@($Root))
}

function Invoke-PrepareForLaunch([type]$Runtime, [string]$Root, [bool]$Trainer) {
    $Runtime.GetMethod('PrepareForLaunch', [Reflection.BindingFlags]'Static,NonPublic').Invoke($null, [object[]]@($Root, $Trainer))
}

function Assert-Rejected([type]$Runtime, [string]$Root, [string]$Reason = '*SHA-256*',
                         [type]$ErrorType = [IO.InvalidDataException], [switch]$Trainer) {
    $rejected = $false
    try { $null = Invoke-PrepareForLaunch $Runtime $Root ([bool]$Trainer) }
    catch {
        $failure = $_.Exception.GetBaseException()
        if ($failure.GetType() -ne $ErrorType -or $failure.Message -notlike $Reason) { throw }
        $rejected = $true
    }
    if (!$rejected) { throw "Expected installation to be refused ($Root)" }
}

try {
    $source = Join-Path $work 'source'
    $null = [IO.Directory]::CreateDirectory((Join-Path $source 'bin'))
    [IO.File]::WriteAllText((Join-Path $source 'bin/launch.ps1'), '# launcher fixture')
    [IO.File]::WriteAllText((Join-Path $source 'bin/vodka.exe'), 'runtime fixture')
    [IO.File]::WriteAllText((Join-Path $source 'options.ini'), 'frame_rate=60')
    $validZip = Join-Path $work 'valid.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $validZip)
    $hash = (Get-FileHash -LiteralPath $validZip -Algorithm SHA256).Hash.ToLowerInvariant()

    [IO.File]::WriteAllText((Join-Path $source 'options.ini'), 'frame_rate=30')
    $wrongZip = Join-Path $work 'changed.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $wrongZip)
    $valid = New-Fixture 'Valid' $validZip $hash
    $wrong = New-Fixture 'Wrong' $wrongZip $hash
    $legacy = New-Fixture 'Legacy' $validZip
    $malformed = New-Fixture 'Malformed' $validZip ('x' * 64)

    $fresh = Join-Path $work 'fresh'
    Assert-Rejected $wrong $fresh
    Assert-Rejected $malformed $fresh
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $fresh -Force).Count 'Mismatch must leave no staging or runtime directory'

    $root = Join-Path $work 'runtime'
    $installed = Join-Path $root $hash
    $marker = Join-Path $installed '.ready'
    Assert-Equal $installed (Invoke-Prepare $valid $root) 'Cold install path'
    Assert-Equal $hash ([IO.File]::ReadAllText($marker)) 'Cold install marker'
    $sentinel = Join-Path $installed 'local-note.txt'
    [IO.File]::WriteAllText($sentinel, 'cached')
    Assert-Equal $installed (Invoke-Prepare $wrong $root) 'Warm reuse must not read the ZIP contents'
    Assert-Equal 'cached' ([IO.File]::ReadAllText($sentinel)) 'Warm reuse retained the ready installation'

    $binary = Join-Path $installed 'bin/vodka.exe'
    [IO.File]::Delete($binary)
    Assert-Rejected $wrong $root
    Assert-Equal 'cached' ([IO.File]::ReadAllText($sentinel)) 'Failed repair must not move installed folder'
    Assert-Equal 1 @(Get-ChildItem -LiteralPath $root -Force).Count 'Failed repair left no extracted files'
    Assert-Equal $installed (Invoke-Prepare $valid $root) 'Recovery path'
    Assert-Equal 'runtime fixture' ([IO.File]::ReadAllText($binary)) 'Recovery restored required binary'
    Assert-Equal $hash ([IO.File]::ReadAllText($marker)) 'Recovery marker'
    $previous = @(Get-ChildItem -LiteralPath $root -Directory -Force -Filter '.previous-*')
    Assert-Equal 1 $previous.Count 'Recovery moved the incomplete installation aside'
    Assert-Equal 'cached' ([IO.File]::ReadAllText((Join-Path $previous[0].FullName 'local-note.txt'))) 'Recovery kept old data'
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $root -Force -Filter '.extract-*').Count 'Recovery left no staging directory'

    $legacyRoot = Join-Path $work 'legacy'
    $legacyInstall = Join-Path $legacyRoot $hash
    Assert-Equal $legacyInstall (Invoke-Prepare $legacy $legacyRoot) 'Legacy fallback calculated the ZIP hash'
    Assert-Equal $legacyInstall (Invoke-Prepare $legacy $legacyRoot) 'Legacy fallback reused the installation'
    Assert-Equal $legacyInstall (Invoke-PrepareForLaunch $legacy $legacyRoot $false) 'Ordinary launch uses the legacy installation'
    $flags = [Reflection.BindingFlags]'Static,NonPublic'
    Assert-Equal $false ($legacy.GetField('HasBundledTrainer', $flags).GetValue($null)) 'Legacy edition exposes no bundled trainer'
    Assert-Rejected $legacy $legacyRoot -Reason '*Kerosene*' -ErrorType ([InvalidOperationException]) -Trainer

    $packedFiles = @('bin/SDL3.dll', 'bin/shader-replace/0123456789abcdef.mesh.dxil', 'licenses/sdl3/LICENSE.txt')
    foreach ($relative in $packedFiles) {
        $file = Join-Path $source $relative
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file))
        [IO.File]::WriteAllText($file, "packed fixture: $relative")
    }
    $packedZip = Join-Path $work 'packed.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $packedZip)
    $packedHash = (Get-FileHash -LiteralPath $packedZip).Hash.ToLowerInvariant()
    $packed = New-Fixture 'Packed' $packedZip $packedHash -PackedFiles $packedFiles
    $packedRoot = Join-Path $work 'packed-runtime'
    $packedInstall = Invoke-Prepare $packed $packedRoot
    foreach ($relative in $packedFiles) {
        $file = Join-Path $packedInstall $relative
        foreach ($empty in $false, $true) {
            if ($empty) { [IO.File]::WriteAllBytes($file, [byte[]]@()) } else { [IO.File]::Delete($file) }
            Assert-Equal $packedInstall (Invoke-Prepare $packed $packedRoot) 'Packed dependency repair path'
            Assert-Equal "packed fixture: $relative" ([IO.File]::ReadAllText($file)) 'Packed DLL/shader/license repair content'
        }
    }

    $files = @(
        'mods/ViceHook.dll', 'bin/mods/Kerosene.asi', 'bin/mods/Kerosene/settings.ini',
        'bin/mods/Kerosene/locales/zh-CN.ini', 'bin/mods/Kerosene/themes/compact.ini'
    )
    $optional = Join-Path $source 'optional/kerosene'
    foreach ($file in $files) {
        $path = Join-Path $optional $file
        $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
        [IO.File]::WriteAllText($path, $file)
    }
    $trainerZip = Join-Path $work 'trainer.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $trainerZip)
    $trainerHash = (Get-FileHash -LiteralPath $trainerZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $trainerEdition = New-Fixture 'Trainer' $trainerZip $trainerHash -BundledTrainer
    Assert-Equal $true ($trainerEdition.GetField('HasBundledTrainer', $flags).GetValue($null)) 'Trainer edition advertises its bundled trainer'
    $trainerRoot = Join-Path $work 'trainer-runtime'
    $off = Join-Path $trainerRoot $trainerHash
    $on = Join-Path $trainerRoot "$trainerHash-kerosene"
    $runnerType = $trainerEdition.Assembly.GetType('TrainerFixture', $true)
    $paths = $runnerType.GetMethod('PrepareConcurrently', $flags).Invoke($null, [object[]]@([string]$trainerRoot))
    Assert-Equal 4 $paths.Length 'Concurrent launch count'
    for ($n = 0; $n -lt $paths.Length; $n++) {
        $expectedPath = if ($n % 2 -eq 0) { $off } else { $on }
        Assert-Equal $expectedPath $paths[$n] 'Concurrent launches use the selected variant'
    }
    Assert-Equal 2 @(Get-ChildItem -LiteralPath $trainerRoot -Directory -Force).Count 'Concurrent launches install each variant just once'
    foreach ($file in $files) {
        Assert-Equal $file ([IO.File]::ReadAllText((Join-Path $on $file))) 'Trainer payload installed at its exact mod path'
        Assert-Equal $false (Test-Path -LiteralPath (Join-Path $off $file)) 'Default variant keeps the trainer out of mod paths'
    }
    Assert-Equal $false (Test-Path -LiteralPath (Join-Path $off 'optional')) 'Default variant omits optional entries'
    Assert-Equal $false (Test-Path -LiteralPath (Join-Path $on 'optional')) 'Enabled variant contains no staging namespace'
    foreach ($enabled in $false, $true, $false, $true) {
        $expectedPath = if ($enabled) { $on } else { $off }
        Assert-Equal $expectedPath (Invoke-PrepareForLaunch $trainerEdition $trainerRoot $enabled) 'Alternating launches keep both ready installations'
    }
    Assert-Equal $off (Invoke-Prepare $trainerEdition $trainerRoot) 'Original Prepare remains off in a trainer edition'

    $locale = 'bin/mods/Kerosene/locales/zh-CN.ini'
    [IO.File]::Delete((Join-Path $on $locale))
    Assert-Equal $off (Invoke-PrepareForLaunch $trainerEdition $trainerRoot $false) 'Incomplete trainer installation leaves off variant ready'
    Assert-Equal $on (Invoke-PrepareForLaunch $trainerEdition $trainerRoot $true) 'Trainer variant repairs a missing locale'
    Assert-Equal $locale ([IO.File]::ReadAllText((Join-Path $on $locale))) 'Repair restored omitted locale'
    foreach ($module in 'mods/ViceHook.dll', 'bin/mods/Kerosene.asi') {
        $path = Join-Path $on $module
        [IO.File]::WriteAllBytes($path, [byte[]]@())
        Assert-Equal $on (Invoke-PrepareForLaunch $trainerEdition $trainerRoot $true) 'Trainer variant repairs an empty module'
        Assert-Equal $module ([IO.File]::ReadAllText($path)) 'Repair restored module payload'
    }

    $plugin = 'bin/mods/Kerosene.asi'
    $pluginPath = Join-Path $optional $plugin
    [IO.File]::WriteAllBytes($pluginPath, [byte[]]@())
    $emptyModuleZip = Join-Path $work 'empty-module.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $emptyModuleZip)
    $emptyModuleHash = (Get-FileHash -LiteralPath $emptyModuleZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $emptyModuleTrainer = New-Fixture 'EmptyModuleTrainer' $emptyModuleZip $emptyModuleHash -BundledTrainer
    $emptyModuleRoot = Join-Path $work 'empty-module'
    Assert-Rejected $emptyModuleTrainer $emptyModuleRoot -Reason '*Kerosene.asi*' -Trainer
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $emptyModuleRoot -Force).Count 'Empty optional module leaves no installation'
    [IO.File]::WriteAllText($pluginPath, $plugin)

    [IO.File]::Delete((Join-Path $optional $locale))
    $partialZip = Join-Path $work 'partial-trainer.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $partialZip)
    $partialHash = (Get-FileHash -LiteralPath $partialZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $partialTrainer = New-Fixture 'PartialTrainer' $partialZip $partialHash -BundledTrainer
    $partialRoot = Join-Path $work 'partial'
    Assert-Rejected $partialTrainer $partialRoot -Reason '*zh-CN.ini*' -Trainer
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $partialRoot -Force).Count 'Failed optional extraction leaves no runtime marker or files'
    Assert-Equal (Join-Path $partialRoot $partialHash) (Invoke-PrepareForLaunch $partialTrainer $partialRoot $false) 'Incomplete optional payload remains unused on ordinary launch'

    [IO.File]::WriteAllText((Join-Path $optional 'bin/vodka.exe'), 'not a trainer entry')
    $invalidZip = Join-Path $work 'invalid-trainer.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $invalidZip)
    $invalidHash = (Get-FileHash -LiteralPath $invalidZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $invalidTrainer = New-Fixture 'InvalidTrainer' $invalidZip $invalidHash -BundledTrainer
    $invalidRoot = Join-Path $work 'invalid'
    Assert-Rejected $invalidTrainer $invalidRoot -Reason '*Kerosene*' -Trainer
    Assert-Equal 0 @(Get-ChildItem -LiteralPath $invalidRoot -Force).Count 'Optional entries cannot overwrite runtime files'

    $streamlineSource = Join-Path $work 'streamline-source'
    [IO.Compression.ZipFile]::ExtractToDirectory($validZip, $streamlineSource)
    $streamlineFiles = @(
        'bin/streamline/sl.interposer.dll', 'bin/streamline/sl.common.dll',
        'bin/streamline/sl.dlss_g.dll', 'bin/streamline/sl.reflex.dll',
        'bin/streamline/sl.pcl.dll', 'bin/streamline/nvngx_dlssg.dll', 'bin/streamline/nvngx_dlss.dll',
        'licenses/streamline/license.txt', 'licenses/streamline/3rd-party-licenses.md',
        'licenses/streamline/nvngx_dlss.license.txt', 'licenses/streamline/reflex.license.txt'
    )
    foreach ($path in $streamlineFiles) {
        $target = Join-Path $streamlineSource $path
        $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $target))
        [IO.File]::WriteAllText($target, $path)
    }
    $streamlineZip = Join-Path $work 'streamline.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($streamlineSource, $streamlineZip)
    $streamlineHash = (Get-FileHash -LiteralPath $streamlineZip).Hash.ToLowerInvariant()
    $streamlineEdition = New-Fixture 'Streamline' $streamlineZip $streamlineHash -BundledStreamline
    Assert-Equal $true ($streamlineEdition.GetField('HasBundledStreamline', $flags).GetValue($null)) 'Streamline edition advertises its payload'
    Assert-Equal $false ($valid.GetField('HasBundledStreamline', $flags).GetValue($null)) 'Ordinary edition has no Streamline payload'
    $streamlineRoot = Join-Path $work 'streamline-runtime'
    $streamlineInstalled = Join-Path $streamlineRoot $streamlineHash
    Assert-Equal $streamlineInstalled (Invoke-Prepare $streamlineEdition $streamlineRoot) 'Streamline cold installation'
    foreach ($path in $streamlineFiles) {
        Assert-Equal $path ([IO.File]::ReadAllText((Join-Path $streamlineInstalled $path))) 'Streamline members install at their exact paths'
    }
    $interposer = $streamlineFiles[0]
    $interposerTarget = Join-Path $streamlineInstalled $interposer
    [IO.File]::WriteAllBytes($interposerTarget, [byte[]]@())
    Assert-Equal $streamlineInstalled (Invoke-Prepare $streamlineEdition $streamlineRoot) 'Streamline repairs an empty DLL'
    Assert-Equal $interposer ([IO.File]::ReadAllText($interposerTarget)) 'Repair restored the runtime DLL'
    $notice = $streamlineFiles[-1]
    $noticeTarget = Join-Path $streamlineInstalled $notice
    [IO.File]::Delete($noticeTarget)
    Assert-Equal $streamlineInstalled (Invoke-Prepare $streamlineEdition $streamlineRoot) 'Streamline repairs a missing license'
    Assert-Equal $notice ([IO.File]::ReadAllText($noticeTarget)) 'Repair restored the license text'
    Assert-Rejected (New-Fixture 'StreamlineMissing' $validZip $hash -BundledStreamline) (Join-Path $work 'streamline-missing') -Reason '*sl.interposer.dll*'

    $xessSource = Join-Path $work 'xess-source'
    [IO.Compression.ZipFile]::ExtractToDirectory($validZip, $xessSource)
    $xessFiles = @('bin/xess/libxess.dll', 'licenses/xess/LICENSE.txt')
    foreach ($relative in $xessFiles) {
        $filePath = Join-Path $xessSource $relative
        $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($filePath))
        [IO.File]::WriteAllText($filePath, $relative)
    }
    $xessZip = Join-Path $work 'xess.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($xessSource, $xessZip)
    $xessHash = (Get-FileHash -LiteralPath $xessZip).Hash.ToLowerInvariant()
    $xessEdition = New-Fixture 'XeSS' $xessZip $xessHash -BundledXeSS
    $xessRoot = Join-Path $work 'xess-runtime'
    $installed = Invoke-Prepare $xessEdition $xessRoot
    $library = Join-Path $installed $xessFiles[0]
    [IO.File]::WriteAllBytes($library, [byte[]]@())
    Assert-Equal $installed (Invoke-Prepare $xessEdition $xessRoot) 'XeSS repairs an empty runtime'
    Assert-Equal $xessFiles[0] ([IO.File]::ReadAllText($library)) 'XeSS restored the library'
    [IO.File]::Delete((Join-Path $installed $xessFiles[1]))
    Assert-Equal $installed (Invoke-Prepare $xessEdition $xessRoot) 'XeSS restores its notices'
    Assert-Equal $true ([IO.File]::Exists((Join-Path $installed $xessFiles[1]))) 'XeSS notice is present after repair'
    Assert-Rejected (New-Fixture 'XeSSMissing' $validZip $hash -BundledXeSS) (Join-Path $work 'xess-missing') -Reason '*libxess.dll*'

    Assert-Equal $false ($xessEdition.GetField('HasBundledXeFG', $flags).GetValue($null)) 'XeSS-SR edition leaves XeFG unavailable'
    $xefgFiles = @('bin/xess/libxess_fg.dll', 'bin/xess/libxell.dll')
    foreach ($relative in $xefgFiles) {
        [IO.File]::WriteAllText((Join-Path $xessSource $relative), $relative)
    }
    $xefgZip = Join-Path $work 'xefg.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($xessSource, $xefgZip)
    $xefgHash = (Get-FileHash -LiteralPath $xefgZip).Hash.ToLowerInvariant()
    $xefg = New-Fixture 'XeFG' $xefgZip $xefgHash -BundledXeSS -BundledXeFG
    Assert-Equal $true ($xefg.GetField('HasBundledXeFG', $flags).GetValue($null)) 'XeFG edition advertises its payload'
    $xefgRoot = Join-Path $work 'xefg-runtime'
    $xefgInstalled = Join-Path $xefgRoot $xefgHash
    Assert-Equal $xefgInstalled (Invoke-Prepare $xefg $xefgRoot) 'XeFG cold installation'
    foreach ($relative in $xefgFiles) {
        $filePath = Join-Path $xefgInstalled $relative
        Assert-Equal $relative ([IO.File]::ReadAllText($filePath)) 'XeFG DLL installed at its exact path'
        [IO.File]::WriteAllBytes($filePath, [byte[]]@())
        Assert-Equal $xefgInstalled (Invoke-Prepare $xefg $xefgRoot) 'XeFG repairs an empty DLL'
        Assert-Equal $relative ([IO.File]::ReadAllText($filePath)) 'Repair restored the DLL'
    }
    [IO.File]::Delete((Join-Path $xessSource $xefgFiles[1]))
    $incompleteXeFG = Join-Path $work 'xefg-incomplete.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($xessSource, $incompleteXeFG)
    $incompleteHash = (Get-FileHash -LiteralPath $incompleteXeFG).Hash.ToLowerInvariant()
    $incomplete = New-Fixture 'XeFGIncomplete' $incompleteXeFG $incompleteHash -BundledXeSS -BundledXeFG
    Assert-Rejected $incomplete (Join-Path $work 'xefg-incomplete') -Reason '*libxell.dll*'

    Write-Output 'Standalone runtime, legacy repair, trainer, Streamline, XeSS and XeFG checks passed.'
} finally {
    $absolute = (Resolve-Path -LiteralPath $work).ProviderPath
    $prefix = Join-Path $tempRoot 'LarpRuntimeTest-'
    if ($absolute -ine $work -or !$absolute.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $absolute).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe fixture cleanup path $absolute"
    }
    Remove-Item -LiteralPath $absolute -Recurse -Force
}
