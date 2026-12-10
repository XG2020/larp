using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

internal sealed class LauncherModEntry
{
    internal string Name { get; private set; }
    internal bool Enabled { get; private set; }

    internal LauncherModEntry(string name, bool enabled)
    {
        Name = name;
        Enabled = enabled;
    }
}

// LARP discovers modules directly inside its user mods directory. Dormant
// modules live one level below it, outside the loader's non-recursive scan.
internal sealed class LauncherModLibrary
{
    private const string RadioDigest = "088096680184BA30158E38C41E9E1106E2E90702F60A68DA6A07E8FCCF576D51";
    private readonly string disabledDirectory;
    private readonly string mutexName;
    internal string DirectoryPath { get; private set; }

    internal LauncherModLibrary(string directory)
    {
        DirectoryPath = Path.GetFullPath(directory).TrimEnd(Path.DirectorySeparatorChar);
        disabledDirectory = Path.Combine(DirectoryPath, "disabled");
        using (var sha = SHA256.Create())
            mutexName = @"Local\LarpLauncher.Mods." + BitConverter.ToString(
                sha.ComputeHash(Encoding.UTF8.GetBytes(DirectoryPath.ToUpperInvariant()))).Replace("-", "");
    }

    internal List<LauncherModEntry> List()
    {
        var list = new List<LauncherModEntry>();
        WithLock(delegate {
            ReadFolder(DirectoryPath, true, list);
            ReadFolder(disabledDirectory, false, list);
        });
        list.Sort(delegate(LauncherModEntry left, LauncherModEntry right) {
            int byName = StringComparer.OrdinalIgnoreCase.Compare(left.Name, right.Name);
            return byName != 0 ? byName : right.Enabled.CompareTo(left.Enabled);
        });
        return list;
    }

    internal void Import(string source)
    {
        string path = Path.GetFullPath(source);
        string name = Path.GetFileName(path);
        CheckName(name);
        WithLock(delegate {
            EnsureFolder(disabledDirectory);
            string active = Path.Combine(DirectoryPath, name);
            string dormant = Path.Combine(disabledDirectory, name);
            RequireFree(active);
            RequireFree(dormant);
            string temp = Path.Combine(disabledDirectory, "." + Guid.NewGuid().ToString("N") + ".tmp");
            try {
                File.Copy(path, temp, false);
                CheckNativeModule(temp);
                File.Move(temp, dormant);
            }
            finally { if (File.Exists(temp)) File.Delete(temp); }
        });
    }

    internal void SetEnabled(string name, bool enabled)
    {
        CheckName(name);
        WithLock(delegate {
            string source = Path.Combine(enabled ? disabledDirectory : DirectoryPath, name);
            string destination = Path.Combine(enabled ? DirectoryPath : disabledDirectory, name);
            CheckFile(source);
            EnsureFolder(Path.GetDirectoryName(destination));
            RequireFree(destination);
            if (enabled) CheckNativeModule(source);
            File.Move(source, destination);
        });
    }

    internal void Remove(string name, bool enabled)
    {
        CheckName(name);
        WithLock(delegate {
            string file = Path.Combine(enabled ? DirectoryPath : disabledDirectory, name);
            CheckFile(file);
            File.Delete(file);
        });
    }

    private void WithLock(Action action)
    {
        using (var gate = new Mutex(false, mutexName))
        {
            try { gate.WaitOne(); }
            catch (AbandonedMutexException) { }
            try {
                RefuseLink(DirectoryPath);
                RefuseLink(disabledDirectory);
                action();
            }
            finally { gate.ReleaseMutex(); }
        }
    }

    private static void ReadFolder(string path, bool enabled, List<LauncherModEntry> result)
    {
        if (!Directory.Exists(path)) return;
        foreach (string file in Directory.EnumerateFiles(path))
        {
            string name = Path.GetFileName(file);
            if (!IsPluginName(name)) continue;
            if ((File.GetAttributes(file) & FileAttributes.ReparsePoint) == 0)
                result.Add(new LauncherModEntry(name, enabled));
        }
    }

    private static bool IsPluginName(string name)
    {
        string ext = Path.GetExtension(name);
        return (String.Equals(ext, ".asi", StringComparison.OrdinalIgnoreCase)
             || String.Equals(ext, ".dll", StringComparison.OrdinalIgnoreCase))
            && !String.Equals(name, "libHttpClient.GDK.dll", StringComparison.OrdinalIgnoreCase)
            && !String.Equals(name, "libHttpClient.GDK.orig.dll", StringComparison.OrdinalIgnoreCase);
    }

    private static void CheckName(string name)
    {
        if (String.IsNullOrWhiteSpace(name) || name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0
            || !String.Equals(name, Path.GetFileName(name), StringComparison.Ordinal) || !IsPluginName(name))
            throw new IOException("请选择供 LARP 的 mods 目录使用的 .asi 或 .dll 插件。");
    }

    private static void CheckNativeModule(string path)
    {
        using (var stream = File.OpenRead(path))
        using (var reader = new BinaryReader(stream))
        {
            const string error = "此文件不是 Windows x64 原生插件。";
            if (stream.Length < 64 || reader.ReadUInt16() != 0x5A4D) throw new InvalidDataException(error);
            stream.Position = 0x3c;
            int header = reader.ReadInt32();
            if (header < 64 || header > stream.Length - 26) throw new InvalidDataException(error);
            stream.Position = header;
            if (reader.ReadUInt32() != 0x00004550 || reader.ReadUInt16() != 0x8664)
                throw new InvalidDataException(error);
            stream.Position = header + 20L;
            if (reader.ReadUInt16() < 2 || (reader.ReadUInt16() & 0x2000) == 0 || reader.ReadUInt16() != 0x20b)
                throw new InvalidDataException(error);
            if (stream.Length == 788992)
            {
                stream.Position = 0;
                using (var sha = SHA256.Create())
                    if (String.Equals(BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", ""), RadioDigest,
                        StringComparison.Ordinal))
                        throw new InvalidDataException("此文件是游戏依赖组件，请选择适用于 LARP 模组目录的插件。");
            }
        }
    }

    private static void EnsureFolder(string path)
    {
        RefuseLink(path);
        Directory.CreateDirectory(path);
        RefuseLink(path);
    }

    private static void CheckFile(string path)
    {
        var attrs = File.GetAttributes(path);
        if ((attrs & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != 0)
            throw new IOException("插件路径不是普通文件。");
    }

    private static void RequireFree(string path)
    {
        try { File.GetAttributes(path); }
        catch (FileNotFoundException) { return; }
        catch (DirectoryNotFoundException) { return; }
        throw new IOException("已有同名插件或目录：" + Path.GetFileName(path));
    }

    private static void RefuseLink(string path)
    {
        try {
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                throw new IOException("插件目录包含重解析点：" + path);
        }
        catch (FileNotFoundException) { }
        catch (DirectoryNotFoundException) { }
    }
}
