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

function New-Fixture([string]$Name, [string]$Bundle, [string]$Hash) {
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
    & $csc @compilerArgs $storage
    if ($LASTEXITCODE -ne 0) { throw "Fixture compilation failed ($Name)" }
    $assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($assemblyPath))
    $type = $assembly.GetType('StandaloneRuntime', $true)
    $type.GetMethod('Prepare', [Reflection.BindingFlags]'Static,NonPublic')
}

function Invoke-Prepare([Reflection.MethodInfo]$Prepare, [string]$Root) {
    $Prepare.Invoke($null, [object[]]@($Root))
}

function Assert-Rejected([Reflection.MethodInfo]$Prepare, [string]$Root) {
    $rejected = $false
    try { $null = Invoke-Prepare $Prepare $Root }
    catch {
        $failure = $_.Exception.GetBaseException()
        if ($failure -isnot [IO.InvalidDataException] -or $failure.Message -notlike '*SHA-256*') { throw }
        $rejected = $true
    }
    if (!$rejected) { throw "Expected invalid SHA-256 to refuse installation ($Root)" }
}

try {
    $source = Join-Path $work 'source'
    $null = [IO.Directory]::CreateDirectory((Join-Path $source 'bin'))
    [IO.File]::WriteAllText((Join-Path $source 'bin/launch.ps1'), '# launcher fixture')
    [IO.File]::WriteAllText((Join-Path $source 'bin/larp.exe'), 'runtime fixture')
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

    $binary = Join-Path $installed 'bin/larp.exe'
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
    Write-Output 'Standalone runtime cold, warm, mismatch, recovery, and legacy tests passed.'
} finally {
    $absolute = (Resolve-Path -LiteralPath $work).ProviderPath
    $prefix = Join-Path $tempRoot 'LarpRuntimeTest-'
    if ($absolute -ine $work -or !$absolute.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $absolute).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe fixture cleanup path $absolute"
    }
    Remove-Item -LiteralPath $absolute -Recurse -Force
}
