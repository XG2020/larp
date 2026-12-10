using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

internal sealed class LauncherProfileData
{
    private const string ManifestFile = "backup.txt";
    private const string BackupFormat = "LARP XGameSave backup 1";
    private const string LeaseFile = ".larp-profile.lock";
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);
    private static readonly Regex TitleId = new Regex(@"\A[0-9A-Fa-f]{8}\z", RegexOptions.CultureInvariant);
    private static readonly Regex UserId = new Regex(@"\A[0-9A-Fa-f]{16}\z", RegexOptions.CultureInvariant);

    internal sealed class SaveSlot
    {
        internal string Name, Display, Version, User, Provider;
    }

    internal readonly string Root;

    internal LauncherProfileData(string root)
    {
        Root = LauncherFiles.AbsoluteDirectory(root);
    }

    internal FileStream LockForLaunch()
    {
        Directory.CreateDirectory(Root);
        string path = Path.Combine(Root, LeaseFile);
        PlainPath(path, false);
        try { return new FileStream(path, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None); }
        catch (IOException error) { throw new IOException("此数据目录正在使用，或无法锁定。请关闭其他启动窗口后重试。\n" + path, error); }
    }

    private IDisposable LockForMaintenance()
    {
        PlainDirectory(Root);
        var lease = new MaintenanceLease(LockForLaunch());
        try
        {
            string logs = Path.Combine(Root, "logs");
            if (PlainDirectory(logs))
            {
                foreach (string name in new[] { "play.log", "play.log.err" })
                {
                    string file = Path.Combine(logs, name);
                    if (PlainPath(file, false)) lease.ReserveLog(file);
                }
            }
            return lease;
        }
        catch { lease.Dispose(); throw; }
    }

    private sealed class MaintenanceLease : IDisposable
    {
        private readonly List<FileStream> handles;

        internal MaintenanceLease(FileStream profile)
        {
            handles = new List<FileStream> { profile };
        }

        internal void ReserveLog(string path)
        {
            // Older launchers hold these exact logs open for writing until
            // the game exits. Allow viewers, but exclude writers for the
            // lifetime of this particular profile's maintenance operation.
            try { handles.Add(new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read)); }
            catch (FileNotFoundException) { }
            catch (DirectoryNotFoundException) { }
            catch (IOException error) { throw new IOException("此数据目录的游戏日志正在写入，或无法锁定。请关闭游戏后重试。\n" + path, error); }
        }

        public void Dispose()
        {
            for (int index = handles.Count - 1; index >= 0; index--) handles[index].Dispose();
        }
    }

    internal string SavesPath(string title)
    {
        if (title == null || !TitleId.IsMatch(title)) throw new InvalidDataException("无效的游戏标识。");
        return Path.Combine(Root, "data", title.ToUpperInvariant(), "saves");
    }

    internal string[] SaveTitles()
    {
        string data = Path.Combine(Root, "data");
        return Directories(data).Select(d => Path.GetFileName(d)).Where(id => TitleId.IsMatch(id) && PlainDirectory(SavesPath(id)))
            .OrderBy(id => id, StringComparer.OrdinalIgnoreCase).ToArray();
    }

    internal List<SaveSlot> Slots(string title)
    {
        var slots = new List<SaveSlot>();
        foreach (string user in Directories(SavesPath(title)).Where(d => UserId.IsMatch(Path.GetFileName(d))))
        foreach (string provider in Directories(user))
        foreach (string container in Directories(provider))
        {
            string key = Path.GetFileName(container);
            if (key.EndsWith(".gone", StringComparison.Ordinal)) continue;
            SaveSlot slot = key.Contains("~") ? ReadVersion(container, key) : ReadLegacy(container, key);
            if (slot == null) continue;
            slot.User = Path.GetFileName(user);
            slot.Provider = DecodeName(Path.GetFileName(provider)) ?? Path.GetFileName(provider);
            slots.Add(slot);
        }
        return slots.OrderBy(s => s.Name, StringComparer.OrdinalIgnoreCase)
            .ThenBy(s => s.Provider, StringComparer.Ordinal).ToList();
    }

    private static SaveSlot ReadVersion(string root, string key)
    {
        var versions = new SortedDictionary<ulong, string>(Comparer<ulong>.Create((a, b) => b.CompareTo(a)));
        foreach (string version in Directories(root))
        {
            string name = Path.GetFileName(version);
            ulong number;
            if (name.Length > 1 && name[0] == 'v' && name[1] != '0' &&
                UInt64.TryParse(name.Substring(1), NumberStyles.None, CultureInfo.InvariantCulture, out number))
                versions[number] = version;
        }
        foreach (string version in versions.Values)
        {
            string manifest = Path.Combine(version, "manifest");
            if (!PlainPath(manifest, false)) continue;
            try
            {
                using (var input = new BinaryReader(File.OpenRead(manifest), Utf8))
                {
                    string name = ReadName(input);
                    string display = ReadName(input);
                    if (!String.Equals(ContainerKey(name), key, StringComparison.OrdinalIgnoreCase)) continue;
                    int count = 0;
                    bool complete = true;
                    while (input.BaseStream.Position != input.BaseStream.Length)
                    {
                        ReadName(input);
                        if (!PlainPath(Path.Combine(version, count.ToString(CultureInfo.InvariantCulture)), false))
                        {
                            complete = false;
                            break;
                        }
                        count++;
                    }
                    if (!complete) continue;
                    string countFile = Path.Combine(version, "blobs");
                    if (PlainPath(countFile, false))
                    {
                        using (var blobCount = new BinaryReader(File.OpenRead(countFile)))
                            if (blobCount.BaseStream.Length != 4 || blobCount.ReadUInt32() != (uint)count) continue;
                    }
                    return new SaveSlot { Name = name, Display = display, Version = Path.GetFileName(version) };
                }
            }
            catch (EndOfStreamException) { }
            catch (DecoderFallbackException) { }
        }
        return null;
    }

    private static string ReadName(BinaryReader input)
    {
        uint length = input.ReadUInt32();
        if (length > Int32.MaxValue || length > input.BaseStream.Length - input.BaseStream.Position)
            throw new EndOfStreamException();
        return Utf8.GetString(input.ReadBytes((int)length));
    }

    private static string ContainerKey(string name)
    {
        ulong hash = 0xcbf29ce484222325UL;
        var readable = new StringBuilder();
        foreach (byte value in Utf8.GetBytes(name))
        {
            hash = unchecked((hash ^ value) * 0x100000001b3UL);
            if (readable.Length >= 100) continue;
            char c = (char)value;
            if (c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z' || c >= '0' && c <= '9' || c == '-' || c == '_')
                readable.Append(c);
            else
                readable.Append('%').Append(value.ToString("X2", CultureInfo.InvariantCulture));
        }
        if (readable.Length > 100) readable.Length = 100;
        return readable.ToString() + "~" + hash.ToString("x16", CultureInfo.InvariantCulture);
    }

    private static SaveSlot ReadLegacy(string root, string key)
    {
        string name = DecodeName(key);
        if (String.IsNullOrEmpty(name)) return null;
        string display = Path.Combine(root, ".display");
        return new SaveSlot { Name = name, Display = PlainPath(display, false) ? File.ReadAllText(display, Utf8) : "", Version = "旧格式" };
    }

    private static string DecodeName(string encoded)
    {
        if (encoded.Contains(".")) return null;
        var bytes = new List<byte>();
        for (int i = 0; i < encoded.Length; i++)
        {
            if (encoded[i] > 127) return null;
            if (encoded[i] != '%') { bytes.Add((byte)encoded[i]); continue; }
            byte part;
            if (i + 2 >= encoded.Length || !Byte.TryParse(encoded.Substring(i + 1, 2), NumberStyles.HexNumber,
                CultureInfo.InvariantCulture, out part)) return null;
            bytes.Add(part);
            i += 2;
        }
        try { return Utf8.GetString(bytes.ToArray()); }
        catch (DecoderFallbackException) { return null; }
    }

    internal string Export(string title, string folder)
    {
        string source = SavesPath(title);
        folder = LauncherFiles.AbsoluteDirectory(folder);
        KeepBackupsOutsideData(folder);
        if (!PlainDirectory(folder)) throw new DirectoryNotFoundException(folder);
        using (LockForMaintenance())
        {
            if (!PlainDirectory(source)) throw new DirectoryNotFoundException(source);
            string destination = Path.Combine(folder, "LarpSave-" + title + "-" + Stamp());
            string staging = destination + ".staging";
            Directory.CreateDirectory(staging);
            try
            {
                string saves = Path.Combine(staging, "saves");
                CopyTree(source, saves);
                File.WriteAllLines(Path.Combine(staging, ManifestFile), BackupLines(title.ToUpperInvariant(), saves), Utf8);
                Directory.Move(staging, destination);
                return destination;
            }
            finally { DeleteTree(staging); }
        }
    }

    internal string InspectBackup(string folder)
    {
        folder = LauncherFiles.AbsoluteDirectory(folder);
        KeepBackupsOutsideData(folder);
        if (!PlainDirectory(folder) || !PlainPath(Path.Combine(folder, ManifestFile), false) ||
            !PlainDirectory(Path.Combine(folder, "saves")))
            throw new InvalidDataException("请选择启动器生成的完整存档备份目录。");
        using (var manifest = new StreamReader(Path.Combine(folder, ManifestFile), Utf8))
        {
            if (manifest.ReadLine() != BackupFormat) throw new InvalidDataException("无法识别此存档备份格式。");
            string title = manifest.ReadLine();
            if (title == null || !TitleId.IsMatch(title)) throw new InvalidDataException("备份缺少有效的游戏标识。");
            return title.ToUpperInvariant();
        }
    }

    internal string Restore(string folder, string expectedTitle)
    {
        folder = LauncherFiles.AbsoluteDirectory(folder);
        using (LockForMaintenance())
        {
            string title = InspectBackup(folder);
            if (!String.Equals(title, expectedTitle, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("备份中的游戏标识已改变，请重新选择。");
            string live = SavesPath(title);
            if (PlainDirectory(live)) foreach (string entry in Tree(live)) { }
            string parent = Path.GetDirectoryName(live);
            Directory.CreateDirectory(parent);
            string staging = Path.Combine(parent, ".saves-restore-" + Stamp());
            string previous = Path.Combine(parent, "saves.before-restore-" + Stamp());
            bool moved = false;
            try
            {
                CopyTree(Path.Combine(folder, "saves"), staging);
                if (!BackupLines(title, staging).SequenceEqual(File.ReadLines(Path.Combine(folder, ManifestFile), Utf8)))
                    throw new InvalidDataException("备份校验失败，文件缺失、已更改或多出内容。");
                if (PlainDirectory(live))
                {
                    Directory.Move(live, previous);
                    moved = true;
                }
                try { Directory.Move(staging, live); }
                catch (Exception error)
                {
                    if (moved)
                    {
                        try { Directory.Move(previous, live); }
                        catch (Exception)
                        {
                            throw new IOException("恢复中断，原存档保留在以下目录，请手动移回 saves。\n" + previous, error);
                        }
                    }
                    throw;
                }
                return moved ? previous : null;
            }
            finally { DeleteTree(staging); }
        }
    }

    private void KeepBackupsOutsideData(string folder)
    {
        if (Within(folder, Path.Combine(Root, "data")) || Within(folder, Path.Combine(Root, "cache")))
            throw new IOException("请选择游戏数据和缓存之外的存档备份目录。");
    }

    internal string CachePath(bool pipelines)
    {
        return Path.Combine(Root, "cache", pipelines ? "pipelines" : "shaders");
    }

    internal long? CacheSize(bool pipelines)
    {
        string root = CachePath(pipelines);
        if (!PlainDirectory(root)) return null;
        return Tree(root).Where(p => PlainPath(p, false, true)).Sum(p => new FileInfo(p).Length);
    }

    internal bool ClearCache(bool pipelines)
    {
        using (LockForMaintenance())
        {
            string root = CachePath(pipelines);
            if (!PlainDirectory(root)) return false;
            DeleteTree(root);
            return true;
        }
    }

    private static string Stamp()
    {
        return DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N").Substring(0, 8);
    }

    private static IEnumerable<string> BackupLines(string title, string root)
    {
        yield return BackupFormat;
        yield return title;
        using (var sha = SHA256.Create())
        {
            foreach (string path in Tree(root).OrderBy(p => p, StringComparer.Ordinal))
            {
                string relative = Relative(root, path);
                if (PlainPath(path, true, true)) { yield return "D\t" + relative; continue; }
                using (FileStream input = File.OpenRead(path))
                    yield return "F\t" + relative + "\t" + input.Length.ToString(CultureInfo.InvariantCulture) +
                        "\t" + BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "");
            }
        }
    }

    private static void CopyTree(string source, string destination)
    {
        if (!PlainDirectory(source)) throw new DirectoryNotFoundException(source);
        Directory.CreateDirectory(destination);
        foreach (string path in Tree(source))
        {
            string target = Path.Combine(destination, Relative(source, path));
            if (PlainPath(path, true, true)) Directory.CreateDirectory(target);
            else File.Copy(path, target, false);
        }
    }

    private static void DeleteTree(string root)
    {
        if (!PlainDirectory(root)) return;
        string[] children = Tree(root).ToArray();
        for (int i = children.Length - 1; i >= 0; i--)
        {
            string path = children[i];
            if (PlainPath(path, true, true)) Directory.Delete(path);
            else if (PlainPath(path, false, true)) File.Delete(path);
        }
        Directory.Delete(root);
    }

    private static IEnumerable<string> Tree(string root)
    {
        var directories = new Stack<string>();
        directories.Push(root);
        while (directories.Count != 0)
        {
            string directory = directories.Pop();
            if (!PlainPath(directory, true)) throw new DirectoryNotFoundException(directory);
            foreach (string child in Directory.EnumerateFileSystemEntries(directory))
            {
                Relative(root, child);
                bool isDirectory = PlainPath(child, true, true);
                yield return child;
                if (isDirectory) directories.Push(child);
            }
        }
    }

    private static IEnumerable<string> Directories(string directory)
    {
        if (!PlainDirectory(directory)) return Enumerable.Empty<string>();
        return Directory.EnumerateDirectories(directory).Where(p => PlainPath(p, true));
    }

    private static bool PlainDirectory(string path)
    {
        // Check every ancestor before accessing either a backup or a live tree.
        var directories = new Stack<string>();
        for (DirectoryInfo d = new DirectoryInfo(path); d != null; d = d.Parent)
            directories.Push(d.FullName);
        while (directories.Count != 0)
            if (!PlainPath(directories.Pop(), true)) return false;
        return true;
    }

    private static bool PlainPath(string path, bool directory, bool allowOtherKind = false)
    {
        FileAttributes attributes;
        try { attributes = File.GetAttributes(path); }
        catch (FileNotFoundException) { return false; }
        catch (DirectoryNotFoundException) { return false; }
        if ((attributes & FileAttributes.ReparsePoint) != 0)
            throw new IOException("目录或文件是重解析点，已停止操作。\n" + path);
        if (((attributes & FileAttributes.Directory) != 0) == directory) return true;
        if (allowOtherKind) return false;
        throw new IOException("目录与文件类型不符。\n" + path);
    }

    private static bool Within(string child, string parent)
    {
        string root = Path.GetFullPath(parent).TrimEnd('\\', '/');
        string path = Path.GetFullPath(child).TrimEnd('\\', '/');
        return String.Equals(path, root, StringComparison.OrdinalIgnoreCase) ||
            path.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
    }

    private static string Relative(string root, string child)
    {
        string prefix = Path.GetFullPath(root).TrimEnd('\\', '/') + Path.DirectorySeparatorChar;
        string full = Path.GetFullPath(child);
        if (!full.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) || full.Length == prefix.Length)
            throw new IOException("路径超出当前目录。\n" + child);
        return full.Substring(prefix.Length);
    }
}
