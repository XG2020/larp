[CmdletBinding()]
param([string]$LauncherExe, [string]$RadioComponentFixture, [string]$RadioPlugin, [string]$RadioBuildManifest)

$ErrorActionPreference = 'Stop'
$expectedRadioHash = 'AEE32DE6D9623A5D93B7508A1EEF138C4CAEF1E3273005374A17F9173CC356E7'
if ($RadioBuildManifest) {
    if (!$RadioPlugin) { throw '-RadioBuildManifest requires -RadioPlugin.' }
    . (Join-Path (Split-Path -Parent $PSScriptRoot) 'OurRadioBuild.ps1')
    $expectedRadioHash = (Assert-OurRadioBuild $RadioBuildManifest $RadioPlugin).PluginSha256
}
$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = [IO.Directory]::CreateDirectory((Join-Path $root ('LarpModsTest-' + [Guid]::NewGuid().ToString('N')))).FullName
try {
    $source = Join-Path (Split-Path -Parent $PSScriptRoot) 'LauncherModLibrary.cs'
    $fixture = Join-Path $work 'Fixture.cs'
    [IO.File]::WriteAllText($fixture, @'
using System;
using System.IO;
using System.Linq;

internal static class Fixture
{
    private static void Check(bool condition, string message)
    {
        if (!condition) throw new Exception(message);
    }

    private static void Reject(Action change)
    {
        try { change(); }
        catch (InvalidDataException) { return; }
        catch (IOException) { return; }
        throw new Exception("Operation should have been rejected.");
    }

    private static void WriteFixture(string file)
    {
        // Just header data for the import validator. This fixture is never loaded.
        var bytes = new byte[256];
        bytes[0] = (byte)'M'; bytes[1] = (byte)'Z'; bytes[60] = 128;
        bytes[128] = (byte)'P'; bytes[129] = (byte)'E';
        bytes[132] = 0x64; bytes[133] = 0x86;
        bytes[148] = 112; bytes[151] = 0x20; bytes[152] = 0x0b; bytes[153] = 0x02;
        File.WriteAllBytes(file, bytes);
    }

    public static void Main(string[] args)
    {
        string work = args[0];
        string source = Path.Combine(work, "input");
        string folder = Path.Combine(work, "mods");
        Directory.CreateDirectory(source);
        var mods = new LauncherModLibrary(folder);
        Check(mods.List().Count == 0 && !Directory.Exists(folder), "Listing unused mods changed the filesystem.");
        string plugin = Path.Combine(source, "station-test.asi");
        WriteFixture(plugin);
        mods.Import(plugin);
        var only = mods.List().Single();
        Check(only.Name == "station-test.asi" && !only.Enabled, "Imports must be dormant.");
        Check(File.Exists(plugin) && !File.Exists(Path.Combine(folder, only.Name)), "Source moved or module enabled on import.");
        Reject(delegate { mods.Import(plugin); });
        mods.SetEnabled(only.Name, true);
        Check(mods.List().Single().Enabled && File.Exists(Path.Combine(folder, only.Name)), "Enable failed.");
        mods.SetEnabled(only.Name, false);
        Check(!mods.List().Single().Enabled, "Disable failed.");
        File.WriteAllText(Path.Combine(folder,"notes.txt"), "unchanged");
        Reject(delegate { mods.Remove(@"..\notes.txt", true); });
        Reject(delegate { mods.SetEnabled(@"..\station-test.asi", true); });
        File.WriteAllText(Path.Combine(folder,only.Name), "conflicting user file");
        Reject(delegate { mods.SetEnabled(only.Name, true); });
        Check(File.ReadAllText(Path.Combine(folder,only.Name)) == "conflicting user file", "Clobbered active file.");
        mods.Remove(only.Name,false);
        mods.Remove(only.Name,true);
        Check(File.Exists(plugin) && File.Exists(Path.Combine(folder,"notes.txt")), "Removed unrelated file.");
        string invalid = Path.Combine(source, "invalid.dll");
        File.WriteAllText(invalid, "not a plugin");
        Reject(delegate { mods.Import(invalid); });
        string vendor = Path.Combine(source, "libHttpClient.GDK.dll");
        WriteFixture(vendor);
        Reject(delegate { mods.Import(vendor); });
        if (args.Length == 2)
        {
            string renamed = Path.Combine(source, "renamed-radio.asi");
            File.Copy(args[1], renamed);
            Reject(delegate { mods.Import(renamed); });
        }
        Check(mods.List().Count == 0, "Rejected imports left active or disabled entries.");
        Console.WriteLine("PASS native plugin import, enable/disable, collisions, traversal and removal");
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $exe = Join-Path $work 'fixture.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /langversion:5 /codepage:65001 /platform:x64 "/out:$exe" $source $fixture
    if ($LASTEXITCODE) { throw 'Fixture build failed.' }
    if ($RadioComponentFixture) { & $exe $work (Resolve-Path -LiteralPath $RadioComponentFixture).ProviderPath }
    else { & $exe $work }
    if ($LASTEXITCODE) { throw 'Mod library regression failed.' }

    if ($LauncherExe) {
        $assembly = [Reflection.Assembly]::LoadFile((Resolve-Path -LiteralPath $LauncherExe).ProviderPath)
        $static = [Reflection.BindingFlags]'Static,NonPublic'
        $instance = [Reflection.BindingFlags]'Instance,NonPublic'
        $runtime = $assembly.GetType('StandaloneRuntime', $true)
        $radio = $assembly.GetType('OurRadioSettings', $true)
        $files = $assembly.GetType('LauncherFiles', $true)
        if (!$runtime.GetField('HasBundledTrainer', $static).GetValue($null)) { throw 'Missing bundled F4 trainer.' }
        if (!$runtime.GetField('HasBundledRadio', $static).GetValue($null)) { throw 'Missing ViceHook radio support.' }
        if ($assembly.GetManifestResourceNames() -contains 'CustomRadio.zip') { throw 'Unexpected original proxy archive.' }
        $load = $radio.GetMethod('Load', $static)
        $enabled = $radio.GetProperty('Enabled', $instance)
        $name = $radio.GetProperty('StationName', $instance)
        $music = $radio.GetProperty('MusicDirectory', $instance)
        $save = $radio.GetMethod('Save', $instance)
        $profile = [IO.Directory]::CreateDirectory((Join-Path $work 'test-profile')).FullName
        $library = [IO.Directory]::CreateDirectory((Join-Path $work ('Music [' + [char]0x66F2 + ']'))).FullName
        [IO.File]::WriteAllText((Join-Path $library 'fixture.mp3'), 'test track')
        $station = 'Fixture ' + [char]0x7535 + [char]0x53F0
        $game = Join-Path $work 'unlaunched-game'
        $preserve = [ordered]@{ 'options.ini' = 'stream_budget = 1024'; 'controls.ini' = 'keyboard_driving = 0'; 'saves/fixture.dat' = 'test save' }
        $null = [IO.Directory]::CreateDirectory((Join-Path $profile 'saves'))
        foreach ($relative in $preserve.Keys) {
            [IO.File]::WriteAllText((Join-Path $profile $relative), $preserve[$relative])
        }
        $settings = $load.Invoke($null, [object[]]@("$profile"))
        if ($enabled.GetValue($settings, $null)) { throw 'Unexpected enabled default.' }
        $other = $load.Invoke($null, [object[]]@("$profile"))
        $name.SetValue($settings, $station, $null)
        $music.SetValue($settings, $library, $null)
        $save.Invoke($settings, $null)
        $enabled.SetValue($other, $true, $null)
        $save.Invoke($other, $null)
        $settings = $load.Invoke($null, [object[]]@("$profile"))
        if ($name.GetValue($settings, $null) -cne $station -or $music.GetValue($settings, $null) -cne $library -or
            !$enabled.GetValue($settings, $null)) { throw 'Lost independent radio settings.' }
        $prepare = $runtime.GetMethod('PrepareWithRadio', $static)
        $initProfile = $files.GetMethod('InitializeProfile', $static)
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        $componentHashes = @{}
        $dirs = @()
        foreach ($on in $false,$true) {
            $enabled.SetValue($settings, $on, $null)
            $launch = [Diagnostics.ProcessStartInfo]::new()
            $launch.UseShellExecute = $false
            $launch.EnvironmentVariables['OUR_RADIO_STATION_NAME'] = 'old ambient value'
            $launch.EnvironmentVariables['OUR_RADIO_MUSIC_DIR'] = 'old ambient location'
            $radio.GetMethod('ApplyTo', $instance).Invoke($settings, [object[]]@($launch.PSObject.BaseObject))
            if ($on) {
                if ($launch.EnvironmentVariables['OUR_RADIO_STATION_NAME'] -cne $station -or
                    $launch.EnvironmentVariables['OUR_RADIO_MUSIC_DIR'] -ine $library) { throw 'Incorrect child environment.' }
            } elseif ($launch.EnvironmentVariables.ContainsKey('OUR_RADIO_STATION_NAME') -or
                $launch.EnvironmentVariables.ContainsKey('OUR_RADIO_MUSIC_DIR')) { throw 'Disabled plugin received settings.' }
            foreach ($trainer in $false,$true) {
                $args2 = [object[]]@("$work\runtime", [bool]$trainer, $settings.PSObject.BaseObject)
                $folder = $prepare.Invoke($null, $args2)
                if ($dirs -contains $folder -or $prepare.Invoke($null, $args2) -cne $folder) { throw 'Wrong runtime variant on repeat.' }
                $dirs += $folder
                $plugin = Join-Path $folder 'bin/mods/our-radio.asi'
                $bridge = Join-Path $folder 'mods/ViceHook.dll'
                $menu = Join-Path $folder 'bin/mods/Kerosene.asi'
                $binder = Join-Path $folder 'bin/RadioLibrary.ps1'
                $trainerData = Join-Path $folder 'bin/mods/Kerosene'
                if ((Test-Path -LiteralPath $plugin) -ne $on -or (Test-Path -LiteralPath $binder) -ne $on -or
                    (Test-Path -LiteralPath $menu) -ne $trainer -or (Test-Path -LiteralPath $trainerData) -ne $trainer -or
                    (Test-Path -LiteralPath $bridge) -ne ($on -or $trainer)) {
                    throw 'Enabled modules or their shared bridge do not match the selection.'
                }
                if ($on -and (Get-FileHash -LiteralPath $plugin).Hash -cne $expectedRadioHash) { throw 'Wrong verified radio build.' }
                foreach ($component in $bridge, $menu, $binder) {
                    if (![IO.File]::Exists($component)) { continue }
                    $key = [IO.Path]::GetFileName($component)
                    $hash = (Get-FileHash -LiteralPath $component).Hash
                    if ($componentHashes.ContainsKey($key) -and $componentHashes[$key] -cne $hash) {
                        throw "$key differs across runtime variants."
                    }
                    $componentHashes[$key] = $hash
                }
                if ($trainer) {
                    $trainerSettings = [IO.File]::ReadAllText((Join-Path $trainerData 'settings.ini'))
                    $locale = $utf8.GetString([IO.File]::ReadAllBytes((Join-Path $trainerData 'locales/zh-CN.ini')))
                    if ($trainerSettings -notmatch '(?m)^language=zh-CN$' -or $trainerSettings -notmatch '(?m)^menu_key=F4$' -or
                        $locale -notmatch '[\u4E00-\u9FFF]' -or ![IO.File]::Exists((Join-Path $trainerData 'themes/compact.ini'))) {
                        throw 'Missing Chinese F4 trainer settings, locale or theme.'
                    }
                    $build = [IO.File]::ReadAllText((Join-Path $folder 'BUILD.txt'))
                    if ($build -notmatch ('(?m)^Custom Kerosene\.asi SHA-256 ' + $componentHashes['Kerosene.asi'] + '\r?$')) {
                        throw 'Trainer digest is missing or disagrees with BUILD.txt.'
                    }
                }
                if ($on) {
                    . $binder
                    $module = Join-Path $folder 'bin/mods'
                    $link = Join-Path $module 'our-radio/music'
                    $lease = $null
                    try {
                        $lease = Open-OurRadioLibrary -ModuleDirectory $module -MusicDirectory $launch.EnvironmentVariables['OUR_RADIO_MUSIC_DIR'] -StationName $launch.EnvironmentVariables['OUR_RADIO_STATION_NAME']
                        $stationFile = Join-Path $module 'our-radio/station.txt'
                        if ($utf8.GetString([IO.File]::ReadAllBytes($stationFile)) -cne ($station + [char]10) -or
                            [IO.File]::ReadAllText((Join-Path $link 'fixture.mp3')) -cne 'test track') {
                            throw 'Packaged radio binder failed to apply the station name or custom library.'
                        }
                    } finally {
                        if ($lease) { $lease.Dispose() }
                        if ((Get-Item -LiteralPath $link -Force -ErrorAction SilentlyContinue).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                            [IO.Directory]::Delete($link, $false)
                        }
                    }
                }
                $initProfile.Invoke($null, [string[]]@("$profile", "$folder", "$game"))
                foreach ($relative in $preserve.Keys) {
                    if ([IO.File]::ReadAllText((Join-Path $profile $relative)) -cne $preserve[$relative]) {
                        throw "Changing bundled components overwrote $relative."
                    }
                }
                if (Test-Path -LiteralPath (Join-Path $folder 'libHttpClient.GDK.dll')) { throw 'Unexpected game dependency.' }
                Write-Output "PASS F4=$trainer Our Radio=$on with shared profile intact"
            }
        }
        Write-Output 'PASS all four bundled variants, component digests, Chinese F4 resources, real radio binding and shared profile'
    }
}
finally {
    $actual = (Resolve-Path -LiteralPath $work).ProviderPath
    if ($actual -ine $work -or !$actual.StartsWith((Join-Path $root 'LarpModsTest-'), [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $actual -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected private test directory.'
    }
    [IO.Directory]::Delete($actual, $true)
}
