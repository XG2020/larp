[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$LauncherIcon,
    [Parameter(Mandatory = $true)][string]$GameWindowIcon
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath
$launcher = (Resolve-Path -LiteralPath $LauncherIcon).ProviderPath
$game = (Resolve-Path -LiteralPath $GameWindowIcon).ProviderPath

if (!('LarpLauncherIconFixture' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

public static class LarpLauncherIconFixture {
    private static readonly IntPtr Icon = new IntPtr(3);
    private static readonly IntPtr GroupIcon = new IntPtr(14);

    private delegate bool VisitName(IntPtr module, IntPtr type, IntPtr name, IntPtr data);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr LoadLibraryEx(string path, IntPtr file, uint flags);
    [DllImport("kernel32.dll")]
    private static extern bool FreeLibrary(IntPtr module);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool EnumResourceNames(IntPtr module, IntPtr type, VisitName visit, IntPtr data);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr FindResource(IntPtr module, IntPtr name, IntPtr type);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint SizeofResource(IntPtr module, IntPtr info);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr LoadResource(IntPtr module, IntPtr info);
    [DllImport("kernel32.dll")]
    private static extern IntPtr LockResource(IntPtr resource);

    private static byte[] Resource(IntPtr module, IntPtr type, IntPtr name) {
        IntPtr info = FindResource(module, name, type);
        if (info == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "Missing Win32 icon resource.");
        int size = checked((int)SizeofResource(module, info));
        IntPtr memory = LockResource(LoadResource(module, info));
        if (size <= 0 || memory == IntPtr.Zero) throw new InvalidDataException("Cannot read Win32 icon resource.");
        byte[] bytes = new byte[size];
        Marshal.Copy(memory, bytes, 0, size);
        return bytes;
    }

    private static string[] Frames(byte[] directory, IntPtr module) {
        using (var reader = new BinaryReader(new MemoryStream(directory, false)))
        using (var hash = SHA256.Create()) {
            if (reader.ReadUInt16() != 0 || reader.ReadUInt16() != 1)
                throw new InvalidDataException("Expected an icon directory.");
            int count = reader.ReadUInt16();
            if (count == 0) throw new InvalidDataException("An icon has no frames.");
            bool fromExe = module != IntPtr.Zero;
            var result = new List<string>(count);
            for (int i = 0; i < count; i++) {
                int width = reader.ReadByte();
                int height = reader.ReadByte();
                reader.ReadUInt16(); // palette count and reserved byte
                reader.ReadUInt16(); // color planes
                reader.ReadUInt16(); // bit depth
                int size = checked((int)reader.ReadUInt32());
                byte[] bytes;
                if (fromExe) {
                    bytes = Resource(module, Icon, new IntPtr(reader.ReadUInt16()));
                } else {
                    int start = checked((int)reader.ReadUInt32());
                    long next = reader.BaseStream.Position;
                    if (start < 6 + 16 * count || start > directory.Length - size)
                        throw new InvalidDataException("Invalid source ICO frame range.");
                    reader.BaseStream.Position = start;
                    bytes = reader.ReadBytes(size);
                    reader.BaseStream.Position = next;
                }
                if (size <= 0 || bytes.Length != size) throw new InvalidDataException("Incorrect icon frame size.");
                result.Add(String.Format("{0}x{1} [{2} bytes] {3}", width == 0 ? 256 : width,
                    height == 0 ? 256 : height, size, BitConverter.ToString(hash.ComputeHash(bytes))));
            }
            result.Sort(StringComparer.Ordinal);
            return result.ToArray();
        }
    }

    public static string Verify(string exe, string ico) {
        // Read the PE resources as data. The executable is never started.
        IntPtr module = LoadLibraryEx(exe, IntPtr.Zero, 0x22);
        if (module == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot open launcher icon resources.");
        try {
            string[] expected = Frames(File.ReadAllBytes(ico), IntPtr.Zero);
            Exception failed = null;
            int groups = 0;
            VisitName verify = delegate(IntPtr image, IntPtr type, IntPtr name, IntPtr data) {
                try {
                    string[] actual = Frames(Resource(image, type, name), image);
                    if (!expected.SequenceEqual(actual, StringComparer.Ordinal)) {
                        string difference = expected.Except(actual, StringComparer.Ordinal).FirstOrDefault()
                            ?? actual.Except(expected, StringComparer.Ordinal).FirstOrDefault()
                            ?? "frame multiplicities differ";
                        throw new InvalidDataException("Launcher EXE icon differs from LauncherIcon: " + difference);
                    }
                    groups++;
                    return true;
                } catch (Exception error) {
                    failed = error;
                    return false;
                }
            };
            bool visited = EnumResourceNames(module, GroupIcon, verify, IntPtr.Zero);
            if (failed != null) throw failed;
            if (!visited || groups == 0) throw new InvalidDataException("Launcher EXE has no readable Win32 icon group.");
            return String.Format("{0} Win32 icon group(s), {1} source frame(s) per group matched", groups, expected.Length);
        } finally { FreeLibrary(module); }
    }
}
'@
}

$verification = [LarpLauncherIconFixture]::Verify($exe, $launcher)
Add-Type -AssemblyName System.IO.Compression
$assembly = [Reflection.Assembly]::ReflectionOnlyLoadFrom($exe)
$resource = $assembly.GetManifestResourceStream('LarpRuntime.zip')
if (!$resource) { throw 'Launcher has no embedded runtime ZIP.' }
try {
    $runtime = [IO.Compression.ZipArchive]::new($resource, [IO.Compression.ZipArchiveMode]::Read, $true)
    try {
        $icons = @($runtime.Entries | Where-Object { $_.FullName -ceq 'bin/window.ico' })
        if ($icons.Count -ne 1) { throw 'Expected exactly one bin/window.ico in the runtime ZIP.' }
        $icon = $icons[0].Open()
        try { $actual = (Get-FileHash -InputStream $icon -Algorithm SHA256).Hash }
        finally { $icon.Dispose() }
        $wanted = Get-FileHash -LiteralPath $game -Algorithm SHA256
        if ($actual -cne $wanted.Hash -or $icons[0].Length -ne (Get-Item -LiteralPath $game).Length) {
            throw "Embedded game window icon differs from GameWindowIcon. Expected $($wanted.Hash), received $actual."
        }
    } finally { $runtime.Dispose() }
} finally { $resource.Dispose() }
Write-Output "$verification. Embedded bin/window.ico matched GameWindowIcon ($actual)."
