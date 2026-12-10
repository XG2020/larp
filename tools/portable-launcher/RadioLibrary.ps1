# The stock Our Radio plugin reads an adjacent music directory and station.txt.
# All mutable links and metadata are owned by the launcher's private runtime.
function Open-OurRadioLibrary {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ModuleDirectory,
        [Parameter(Mandatory = $true)][string]$MusicDirectory,
        [AllowEmptyString()][string]$StationName = ''
    )

    if (!('LarpLauncher.OurRadioJunction' -as [type])) {
        # Windows PowerShell 5.1 interprets square brackets in New-Item's junction target.
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace LarpLauncher {
    public static class OurRadioJunction {
        private const uint MountPoint = 0xA0000003;
        private const uint ReadReparsePoint = 0x000900A8;
        private const uint WriteReparsePoint = 0x000900A4;

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool CreateDirectory(string path, IntPtr attributes);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern SafeFileHandle CreateFile(string path, uint access, uint share,
            IntPtr security, uint disposition, uint flags, IntPtr template);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool DeviceIoControl(SafeFileHandle file, uint code,
            byte[] input, int inputSize, byte[] output, int outputSize,
            out int transferred, IntPtr overlapped);

        private static SafeFileHandle OpenLink(string path, uint access) {
            // Open the reparse point itself rather than the directory it refers to.
            var file = CreateFile(path, access, 7, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero);
            if (file.IsInvalid) {
                var error = new Win32Exception();
                file.Dispose();
                throw error;
            }
            return file;
        }

        public static string ReadTarget(string path) {
            var buffer = new byte[16384];
            int length;
            using (var file = OpenLink(path, 0)) {
                if (!DeviceIoControl(file, ReadReparsePoint, null, 0, buffer, buffer.Length,
                                     out length, IntPtr.Zero))
                    throw new Win32Exception();
            }
            if (length < 16 || BitConverter.ToUInt32(buffer, 0) != MountPoint)
                throw new IOException("The radio music path is not a directory junction.");
            int offset = 16 + BitConverter.ToUInt16(buffer, 8);
            int count = BitConverter.ToUInt16(buffer, 10);
            if (offset + count > length || (count & 1) != 0)
                throw new IOException("The radio junction has an invalid target.");
            string target = Encoding.Unicode.GetString(buffer, offset, count);
            if (!target.StartsWith(@"\??\", StringComparison.Ordinal))
                throw new IOException("The radio junction has an unsupported target.");
            return target.Substring(4);
        }

        public static void Create(string path, string target) {
            byte[] substituteName = Encoding.Unicode.GetBytes(@"\??\" + target);
            byte[] printName = Encoding.Unicode.GetBytes(target);
            byte[] buffer;
            using (var data = new MemoryStream())
            using (var writer = new BinaryWriter(data)) {
                writer.Write(MountPoint);
                writer.Write(checked((ushort)(12 + substituteName.Length + printName.Length)));
                writer.Write((ushort)0);
                writer.Write((ushort)0);
                writer.Write(checked((ushort)substituteName.Length));
                writer.Write(checked((ushort)(substituteName.Length + 2)));
                writer.Write(checked((ushort)printName.Length));
                writer.Write(substituteName);
                writer.Write((ushort)0);
                writer.Write(printName);
                writer.Write((ushort)0);
                buffer = data.ToArray();
            }
            string staging = Path.Combine(Path.GetDirectoryName(path), ".larp-radio-link-" + Guid.NewGuid().ToString("N"));
            if (!CreateDirectory(staging, IntPtr.Zero)) throw new Win32Exception();
            try {
                using (var file = OpenLink(staging, 0x40000000)) {
                    int transferred;
                    if (!DeviceIoControl(file, WriteReparsePoint, buffer, buffer.Length, null, 0,
                                         out transferred, IntPtr.Zero))
                        throw new Win32Exception();
                }
                Directory.Move(staging, path);
            } catch {
                // Only remove the temporary directory entry created by this operation.
                Directory.Delete(staging, false);
                throw;
            }
        }
    }
}
'@ -ErrorAction Stop
    }

    $utf8 = [Text.UTF8Encoding]::new($false, $true)

    function Get-LibraryAttributes([string]$Path) {
        try { [IO.File]::GetAttributes($Path) }
        catch [IO.FileNotFoundException] { }
        catch [IO.DirectoryNotFoundException] { }
    }

    function Get-LocalLibraryPath([string]$Value) {
        if ($Value -notmatch '^[A-Za-z]:[\\/]') {
            throw 'Choose an absolute local Windows directory for Our Radio.'
        }
        $full = [IO.Path]::GetFullPath($Value)
        $root = [IO.Path]::GetPathRoot($full)
        if ([IO.DriveInfo]::new($root).DriveType -eq [IO.DriveType]::Network) {
            throw 'Our Radio directory junctions do not support network drives.'
        }
        if ($full.Length -gt $root.Length) { return $full.TrimEnd('\', '/') }
        return $full
    }

    function Assert-PlainLibraryDirectory([string]$Path) {
        for ($directory = $Path; $directory; $directory = [IO.Path]::GetDirectoryName($directory)) {
            $item = Get-LibraryAttributes $directory
            if ($null -eq $item -or !($item -band [IO.FileAttributes]::Directory)) {
                throw "Our Radio directory does not exist: $directory"
            }
            if ($item -band [IO.FileAttributes]::ReparsePoint) {
                throw "Choose a directory without redirects in its path: $directory"
            }
        }
    }

    function Assert-PlainLibraryFile([string]$Path) {
        $item = Get-LibraryAttributes $Path
        if ($null -eq $item) { return $false }
        if ($item -band ([IO.FileAttributes]::Directory -bor [IO.FileAttributes]::ReparsePoint)) {
            throw "Unexpected Our Radio file: $Path"
        }
        return $true
    }

    function Write-LibraryText([string]$Path, [string]$Text) {
        $temp = Join-Path ([IO.Path]::GetDirectoryName($Path)) ('.larp-radio-' + [guid]::NewGuid().ToString('N') + '.tmp')
        try {
            [IO.File]::WriteAllText($temp, $Text, $utf8)
            if (Assert-PlainLibraryFile $Path) { [IO.File]::Replace($temp, $Path, [NullString]::Value) }
            else { [IO.File]::Move($temp, $Path) }
        } finally {
            if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
        }
    }

    function Save-LibraryOwnership([string[]]$Targets, [string[]]$Stations) {
        $json = [ordered]@{ schema = 1; targets = $Targets; stations = $Stations } | ConvertTo-Json -Compress
        Write-LibraryText $ownerPath $json
    }

    function Test-LibraryWithin([string]$Path, [string]$Root) {
        $prefix = $Root.TrimEnd('\') + '\'
        return $Path.Equals($Root, [StringComparison]::OrdinalIgnoreCase) -or
            $Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
    }

    $module = Get-LocalLibraryPath $ModuleDirectory
    $music = Get-LocalLibraryPath $MusicDirectory
    $name = $StationName.Trim()
    if ($name -match '\p{Cc}' -or $utf8.GetByteCount($name) -gt 1008) {
        throw 'Our Radio station names must be one line and at most 1008 UTF-8 bytes.'
    }
    Assert-PlainLibraryDirectory $module
    Assert-PlainLibraryDirectory $music
    if ((Test-LibraryWithin $module $music) -or (Test-LibraryWithin $music $module)) {
        throw 'Choose a music directory outside the launcher runtime to avoid a directory loop.'
    }
    # The stock scanner follows nested directories and has no cycle detection.
    # Check directory metadata without following or modifying any user links.
    $remaining = [Collections.Generic.Stack[string]]::new()
    $remaining.Push($music)
    while ($remaining.Count -gt 0) {
        $directory = $remaining.Pop()
        foreach ($child in [IO.Directory]::EnumerateDirectories($directory)) {
            $item = Get-LibraryAttributes $child
            if ($item -band [IO.FileAttributes]::ReparsePoint) {
                throw "Our Radio music cannot contain redirected subdirectories: $child"
            }
            if ($item -band [IO.FileAttributes]::Directory) { $remaining.Push($child) }
        }
    }

    $base = Join-Path $module 'our-radio'
    $linkPath = Join-Path $base 'music'
    $stationPath = Join-Path $base 'station.txt'
    $ownerPath = Join-Path $base '.larp-library.json'
    $leasePath = Join-Path $base '.larp-library.lease'
    $hasher = [Security.Cryptography.SHA256]::Create()
    try { $identity = [BitConverter]::ToString($hasher.ComputeHash($utf8.GetBytes($module.ToUpperInvariant()))).Replace('-', '') }
    finally { $hasher.Dispose() }
    $mutex = [Threading.Mutex]::new($false, ('Local\LarpOurRadioLibrary-' + $identity))
    $locked = $false
    try {
        try { $locked = $mutex.WaitOne(15000) }
        catch [Threading.AbandonedMutexException] { $locked = $true }
        if (!$locked) { throw 'Timed out while preparing the Our Radio library.' }

        if ($null -eq (Get-LibraryAttributes $base)) { $null = [IO.Directory]::CreateDirectory($base) }
        Assert-PlainLibraryDirectory $base
        $owner = $null
        if (Assert-PlainLibraryFile $ownerPath) {
            $owner = ConvertFrom-Json -InputObject ($utf8.GetString([IO.File]::ReadAllBytes($ownerPath))) -ErrorAction Stop
            if ($null -eq $owner -or $owner.schema -ne 1 -or $owner.targets -isnot [array] -or
                $owner.stations -isnot [array] -or $owner.targets.Count -notin 1, 2 -or $owner.stations.Count -notin 1, 2) {
                throw "Invalid Our Radio ownership record: $ownerPath"
            }
            foreach ($value in @($owner.targets) + @($owner.stations)) {
                if ($value -isnot [string]) { throw "Invalid Our Radio ownership record: $ownerPath" }
            }
        }

        $installedMusic = $null
        $linkAttributes = Get-LibraryAttributes $linkPath
        if ($null -ne $linkAttributes) {
            if (!$owner -or !($linkAttributes -band [IO.FileAttributes]::Directory) -or
                !($linkAttributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "The Our Radio music directory is unmanaged and has been kept: $linkPath"
            }
            $installedMusic = [LarpLauncher.OurRadioJunction]::ReadTarget($linkPath)
            if ($owner.targets -notcontains $installedMusic) {
                throw "The Our Radio junction target has changed outside the launcher: $linkPath"
            }
        }

        $installedStation = $null
        $stationText = $name + [char]10
        if (Assert-PlainLibraryFile $stationPath) {
            $installedStation = $utf8.GetString([IO.File]::ReadAllBytes($stationPath))
            if (!$owner -or $owner.stations -cnotcontains $installedStation) {
                throw "The Our Radio station file is unmanaged and has been kept: $stationPath"
            }
        }

        if (!(Assert-PlainLibraryFile $leasePath)) {
            [IO.File]::Open($leasePath, 'CreateNew', 'Write', 'None').Dispose()
        }
        if ($installedMusic -ine $music -or $installedStation -cne $stationText) {
            try { $exclusive = [IO.File]::Open($leasePath, 'Open', 'ReadWrite', 'None') }
            catch [IO.IOException] {
                throw "Close the game using Our Radio before changing its library or station name. $($_.Exception.Message)"
            }
            try {
                # Record both the existing and desired bindings before making changes.
                # After interruptions the next launch can recognize either partial state.
                $targets = @($music)
                $stations = @($stationText)
                if ($null -ne $installedMusic -and $installedMusic -ine $music) { $targets += $installedMusic }
                if ($null -ne $installedStation -and $installedStation -cne $stationText) { $stations += $installedStation }
                Save-LibraryOwnership $targets $stations
                if ($installedMusic -ine $music) {
                    if ($null -ne $installedMusic) { [IO.Directory]::Delete($linkPath, $false) }
                    [LarpLauncher.OurRadioJunction]::Create($linkPath, $music)
                }
                if ($installedStation -cne $stationText) { Write-LibraryText $stationPath $stationText }
                Save-LibraryOwnership @($music) @($stationText)
            } finally { $exclusive.Dispose() }
        }
        return [IO.File]::Open($leasePath, 'Open', 'Read', 'Read')
    } finally {
        if ($locked) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
}
