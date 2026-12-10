[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$OutputPath,
    [string]$SourceDirectory
)

$ErrorActionPreference = 'Stop'
$revision = 'cfaa42191c9370c42a05fe49a65b30aed38ccb33'
$git = (Get-Command git.exe -ErrorAction Stop).Source
$patch = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'menu-options.patch')).ProviderPath
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if (Test-Path -LiteralPath $output) { throw "Output already exists: $output" }

$vcvars = $null
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
    $installation = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($installation) {
        $candidate = Join-Path $installation 'VC/Auxiliary/Build/vcvars64.bat'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $vcvars = $candidate }
    }
}
if (!$vcvars -and (!(Get-Command cl.exe -ErrorAction SilentlyContinue) -or !(Get-Command lib.exe -ErrorAction SilentlyContinue))) {
    throw 'Install the Visual Studio x64 C++ build tools or run from an x64 developer prompt.'
}

$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$scratch = [IO.Directory]::CreateDirectory((Join-Path $tempRoot ('Larp-KeroseneBuild-' + [guid]::NewGuid().ToString('N')))).FullName
try {
    $repo = if ($SourceDirectory) { (Resolve-Path -LiteralPath $SourceDirectory).ProviderPath }
        else { Join-Path $scratch 'upstream' }
    if (!$SourceDirectory) {
        & $git clone --single-branch --depth=1 --branch v0.10.1-alpha --no-checkout -- https://github.com/ACDevkit/Kerosene.git $repo
        if ($LASTEXITCODE) { throw 'Could not acquire the official Kerosene source.' }
        $tagCommit = & $git --no-replace-objects -C $repo rev-parse --verify 'refs/tags/v0.10.1-alpha^{commit}'
        if ($LASTEXITCODE -or $tagCommit -cne $revision) {
            throw "The official Kerosene tag does not match the pinned revision $revision."
        }
    }

    # Archive the pinned commit itself so staged, modified and untracked files in a local checkout are excluded.
    $archive = Join-Path $scratch 'source.zip'
    & $git --no-replace-objects -C $repo archive --format=zip "--output=$archive" $revision -- src include sdk/vicehook
    if ($LASTEXITCODE) { throw "Could not read the pinned Kerosene revision $revision from $repo." }
    $source = Join-Path $scratch 'source'
    Expand-Archive -LiteralPath $archive -DestinationPath $source
    # Upstream archives use CRLF for C++ files, while this patch can be checked out with LF.
    & $git -C $source apply --ignore-space-change -- $patch
    if ($LASTEXITCODE) { throw 'Could not apply the Kerosene menu patch.' }

    $null = [IO.Directory]::CreateDirectory((Join-Path $source 'build'))
    $batch = @'
@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0source" || exit /b 1
if defined LARP_KEROSENE_VCVARS64 (
    call "%LARP_KEROSENE_VCVARS64%" >nul
    if errorlevel 1 exit /b 1
)
set "CL="
set "_CL_="
set "LINK="
set "_LINK_="
lib /nologo /machine:x64 /def:sdk\vicehook\ViceHook.def /out:build\ViceHook.lib
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /W3 /MP8 /D_CRT_SECURE_NO_WARNINGS /Isdk\vicehook\inc /Isrc /Fobuild\ src\*.cpp /link /MACHINE:X64 /INCREMENTAL:NO /Brepro /LIBPATH:build ViceHook.lib user32.lib gdi32.lib /OUT:build\Kerosene.asi
exit /b %errorlevel%
'@
    [IO.File]::WriteAllText((Join-Path $scratch 'compile.cmd'), ($batch -replace '\r?\n', "`r`n"), [Text.Encoding]::ASCII)
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $env:ComSpec
    $info.Arguments = '/d /c compile.cmd'
    $info.WorkingDirectory = $scratch
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.EnvironmentVariables.Remove('LARP_KEROSENE_VCVARS64')
    if ($vcvars) { $info.EnvironmentVariables['LARP_KEROSENE_VCVARS64'] = $vcvars }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        if ($process.ExitCode) {
            Write-Host $stdout.GetAwaiter().GetResult()
            Write-Host $stderr.GetAwaiter().GetResult()
            throw "Kerosene compilation failed (exit $($process.ExitCode))."
        }
        Write-Verbose $stdout.GetAwaiter().GetResult()
        Write-Verbose $stderr.GetAwaiter().GetResult()
    } finally { $process.Dispose() }

    [IO.File]::Copy((Join-Path $source 'build/Kerosene.asi'), $output, $false)
} finally {
    $resolved = (Resolve-Path -LiteralPath $scratch).ProviderPath
    $prefix = Join-Path $tempRoot 'Larp-KeroseneBuild-'
    if ($resolved -ine $scratch -or !$resolved.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unsafe Kerosene build cleanup path: $resolved"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
