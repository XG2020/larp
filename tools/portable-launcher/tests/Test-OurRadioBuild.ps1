[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$RadioBuildManifest,
    [Parameter(Mandatory = $true)][string]$RadioPlugin
)
$ErrorActionPreference = 'Stop'
. (Join-Path (Split-Path -Parent $PSScriptRoot) 'OurRadioBuild.ps1')
$verified = Assert-OurRadioBuild $RadioBuildManifest $RadioPlugin
$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = [IO.Directory]::CreateDirectory((Join-Path $root ('OurRadioBuildTest-' + [Guid]::NewGuid().ToString('N')))).FullName
try {
    Copy-Item -LiteralPath $verified.SourceDirectory -Destination (Join-Path $work 'source') -Recurse
    foreach ($name in 'build-manifest.json','test.log','build.log','our-radio.asi') {
        Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $verified.ManifestPath) $name) -Destination (Join-Path $work $name)
    }
    $manifestPath = Join-Path $work 'build-manifest.json'
    $plugin = Join-Path $work 'our-radio.asi'
    $manifestBytes = [IO.File]::ReadAllBytes($manifestPath)
    [void](Assert-OurRadioBuild $manifestPath $plugin)
    function Assert-Rejected([scriptblock]$Change, [string]$Reason) {
        & $Change
        $rejected = $false
        try { [void](Assert-OurRadioBuild $manifestPath $plugin) }
        catch { $rejected = $true }
        if (!$rejected) { throw "Accepted changed Our Radio build: $Reason" }
        [IO.File]::WriteAllBytes($manifestPath, $manifestBytes)
        Write-Output "PASS rejected $Reason"
    }
    function Change-Manifest([scriptblock]$Change) {
        $manifest = [Text.Encoding]::UTF8.GetString($manifestBytes) | ConvertFrom-Json
        & $Change $manifest
        [IO.File]::WriteAllText($manifestPath, ($manifest | ConvertTo-Json -Depth 5), [Text.UTF8Encoding]::new($false))
    }
    Assert-Rejected { Change-Manifest { param($m) $m.UpstreamCommit = '0000000000000000000000000000000000000000' } } 'unrecognized upstream revision'
    Assert-Rejected { Change-Manifest { param($m) $m.SourceDirectory = '../source' } } 'source path traversal'
    Assert-Rejected { Change-Manifest { param($m) $m.SourceSha256.'src/lib.rs' = ('0' * 64) } } 'modified source digest'
    Assert-Rejected { Change-Manifest { param($m) $m.TestsPassed = 0 } } 'missing successful tests'
    $unexpected = Join-Path $work 'source/build.rs'
    Assert-Rejected { [IO.File]::WriteAllText($unexpected, 'fn main() {}') } 'unexpected executable build source'
    [IO.File]::Delete($unexpected)
    $module = Join-Path $work 'source/src/volume.rs'
    $moduleBytes = [IO.File]::ReadAllBytes($module)
    Assert-Rejected { [IO.File]::AppendAllText($module, '// changed') } 'modified volume source bytes'
    [IO.File]::WriteAllBytes($module, $moduleBytes)
    $testLog = Join-Path $work 'test.log'
    $testBytes = [IO.File]::ReadAllBytes($testLog)
    Assert-Rejected { [IO.File]::WriteAllText($testLog, 'tests were not run') } 'modified test evidence'
    [IO.File]::WriteAllBytes($testLog, $testBytes)
    Assert-Rejected { [IO.File]::AppendAllText($plugin, 'changed') } 'modified plugin bytes'
    Write-Output 'PASS verified real Our Radio build and all provenance rejection cases'
} finally {
    $actual = (Resolve-Path -LiteralPath $work).ProviderPath
    if ($actual -ine $work -or !$actual.StartsWith((Join-Path $root 'OurRadioBuildTest-'), [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $actual -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected private Our Radio test directory.'
    }
    [IO.Directory]::Delete($actual, $true)
}
