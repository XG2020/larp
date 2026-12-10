using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

internal enum CloseAction
{
    Ask,
    Hide,
    Exit
}

internal sealed class LauncherPreferences
{
    private readonly string path;

    internal string DataDirectory = "";
    internal string GameDirectory = "";
    internal bool PlayIntro;
    internal CloseAction CloseWindow;
    internal int ShaderHeapMiB;

    internal LauncherPreferences(string home)
    {
        path = Path.Combine(home, "launcher-prefs.ini");
        try
        {
            if (!File.Exists(path)) return;
            foreach (string line in File.ReadLines(path, Encoding.UTF8))
            {
                int separator = line.IndexOf('=');
                if (separator < 0) continue;
                string key = line.Substring(0, separator);
                string value = line.Substring(separator + 1);
                switch (key)
                {
                    case "data": DataDirectory = value; break;
                    case "game": GameDirectory = value; break;
                    case "intro": PlayIntro = value == "1"; break;
                    case "shader_heap_mib":
                        if (!Int32.TryParse(value, out ShaderHeapMiB) || (ShaderHeapMiB != 1024 && ShaderHeapMiB != 2048))
                            ShaderHeapMiB = 0;
                        break;
                    case "close":
                        if (value == "hide") CloseWindow = CloseAction.Hide;
                        if (value == "exit") CloseWindow = CloseAction.Exit;
                        break;
                }
            }
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    internal void Save()
    {
        string close = CloseWindow == CloseAction.Hide ? "hide"
            : CloseWindow == CloseAction.Exit ? "exit" : "ask";
        LauncherFiles.WriteText(path, String.Join("\n", new[] {
            "data=" + DataDirectory, "game=" + GameDirectory,
            "intro=" + (PlayIntro ? "1" : "0"), "close=" + close,
            "shader_heap_mib=" + ShaderHeapMiB.ToString(System.Globalization.CultureInfo.InvariantCulture), ""
        }));
    }
}

internal static class LauncherFiles
{
    private static readonly Encoding Utf8 = new UTF8Encoding(false);

    internal static string AbsoluteDirectory(string value)
    {
        string path = value.Trim();
        string root = Path.GetPathRoot(path);
        if (String.IsNullOrEmpty(root) || root.Length < 3)
            throw new IOException("请使用完整的目录路径。");
        string absolute = Path.GetFullPath(path);
        if (File.Exists(absolute))
            throw new IOException("选择的是文件，请选择目录。");
        return absolute;
    }

    internal static string ReadGameDirectory(string state)
    {
        try
        {
            string path = Path.Combine(state, "game-dir.txt");
            if (!File.Exists(path)) return "";
            using (var stream = new StreamReader(path, Encoding.UTF8, true))
                return (stream.ReadLine() ?? "").Trim();
        }
        catch (IOException) { return ""; }
        catch (UnauthorizedAccessException) { return ""; }
    }

    internal static void InitializeProfile(string state, string runtime, string game)
    {
        Directory.CreateDirectory(state);
        Seed(runtime, state, "options.ini", "options.ini");
        Seed(runtime, state, "controls.example.ini", "controls.ini");
        if (!String.Equals(ReadGameDirectory(state), game, StringComparison.OrdinalIgnoreCase))
            WriteText(Path.Combine(state, "game-dir.txt"), game + "\n");
    }

    private static void Seed(string origin, string state, string source, string filename)
    {
        string from = Path.Combine(origin, source);
        string to = Path.Combine(state, filename);
        if (!File.Exists(from) || File.Exists(to)) return;
        string temp = Path.Combine(state, ".launcher-" + Guid.NewGuid().ToString("N") + ".tmp");
        try
        {
            File.Copy(from, temp);
            try { File.Move(temp, to); }
            catch (IOException) { if (!File.Exists(to)) throw; }
        }
        finally { if (File.Exists(temp)) File.Delete(temp); }
    }

    internal static void WriteText(string path, string text)
    {
        WriteBytes(path, Utf8.GetBytes(text));
    }

    internal static void WriteBytes(string path, byte[] bytes)
    {
        string directory = Path.GetDirectoryName(path);
        Directory.CreateDirectory(directory);
        string temp = Path.Combine(directory, ".launcher-" + Guid.NewGuid().ToString("N") + ".tmp");
        try
        {
            File.WriteAllBytes(temp, bytes);
            if (!File.Exists(path))
            {
                try { File.Move(temp, path); return; }
                catch (IOException) { if (!File.Exists(path)) throw; }
            }
            File.Replace(temp, path, null);
        }
        finally { if (File.Exists(temp)) File.Delete(temp); }
    }

    // ProcessStartInfo.Arguments uses Windows argv escaping. Double trailing
    // backslashes so a root directory such as D:\ does not escape the quote.
    internal static string QuoteArgument(string value)
    {
        var result = new StringBuilder("\"");
        int backslashes = 0;
        foreach (char character in value)
        {
            if (character == '\\')
            {
                backslashes++;
                continue;
            }
            result.Append('\\', character == '"' ? 2 * backslashes + 1 : backslashes);
            result.Append(character);
            backslashes = 0;
        }
        return result.Append('\\', 2 * backslashes).Append('"').ToString();
    }
}

internal static class StandaloneRuntime
{
    private const string ResourceName = "LarpRuntime.zip";
    private const string HashResourceName = "LarpRuntime.sha256";
    private const string Marker = ".ready";
    private static readonly string[] RequiredFiles = { "bin/launch.ps1", "bin/larp.exe", "options.ini" };

    internal static string Prepare(string root)
    {
        root = Path.GetFullPath(root);
        Directory.CreateDirectory(root);
        RejectReparsePoint(root);
        Assembly assembly = Assembly.GetExecutingAssembly();
        string packagedHash = ReadPackagedHash(assembly);
        using (Stream bundle = assembly.GetManifestResourceStream(ResourceName))
        {
            if (bundle == null)
                throw new InvalidDataException("启动器缺少内置运行文件。");
            // Older packages have only the ZIP resource and still use its digest as their cache key.
            string hash = packagedHash ?? HashBundle(bundle);
            string installed = Under(root, hash);
            using (var gate = new Mutex(false, @"Local\LarpLauncher.Runtime." + hash))
            {
                try { gate.WaitOne(); }
                catch (AbandonedMutexException) { /* The previous extractor stopped. */ }
                try
                {
                    if (Ready(installed, hash)) return installed;
                    if (packagedHash != null && !String.Equals(HashBundle(bundle), hash, StringComparison.Ordinal))
                        throw new InvalidDataException("内置运行包的 SHA-256 校验失败。");
                    return Install(root, installed, hash, bundle);
                }
                finally { gate.ReleaseMutex(); }
            }
        }
    }

    private static string ReadPackagedHash(Assembly assembly)
    {
        Stream resource = assembly.GetManifestResourceStream(HashResourceName);
        if (resource == null) return null;
        using (var reader = new StreamReader(resource, Encoding.ASCII, false))
        {
            if (resource.Length != 64)
                throw new InvalidDataException("内置运行包的 SHA-256 格式无效。");
            string hash = reader.ReadToEnd();
            if (!Regex.IsMatch(hash, @"\A[0-9a-f]{64}\z", RegexOptions.CultureInvariant))
                throw new InvalidDataException("内置运行包的 SHA-256 格式无效。");
            return hash;
        }
    }

    private static string HashBundle(Stream bundle)
    {
        using (SHA256 sha = SHA256.Create())
        {
            string hash = BitConverter.ToString(sha.ComputeHash(bundle)).Replace("-", "").ToLowerInvariant();
            bundle.Position = 0;
            return hash;
        }
    }

    private static string Install(string root, string installed, string hash, Stream bundle)
    {
        string temp = Under(root, ".extract-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            Extract(temp, bundle);
            CheckRequiredFiles(temp);
            File.WriteAllText(Under(temp, Marker), hash, Encoding.ASCII);
            if (Directory.Exists(installed))
            {
                RejectReparsePoint(installed);
                Directory.Move(installed, Under(root, ".previous-" + Guid.NewGuid().ToString("N")));
            }
            Directory.Move(temp, installed);
            return installed;
        }
        finally
        {
            // Only remove the staging folder created for this extraction.
            if (Directory.Exists(temp))
            {
                RejectReparsePoint(root);
                RejectReparsePoint(temp);
                Directory.Delete(temp, true);
            }
        }
    }

    private static bool Ready(string folder, string hash)
    {
        if (!Directory.Exists(folder)) return false;
        RejectReparsePoint(folder);
        string marker = Under(folder, Marker);
        if (!File.Exists(marker)) return false;
        RejectReparsePoint(marker);
        if (!String.Equals(File.ReadAllText(marker, Encoding.ASCII), hash, StringComparison.Ordinal))
            return false;
        string bin = Under(folder, "bin");
        if (!Directory.Exists(bin)) return false;
        RejectReparsePoint(bin);
        foreach (string relative in RequiredFiles)
        {
            string path = Under(folder, relative);
            if (!File.Exists(path)) return false;
            RejectReparsePoint(path);
        }
        return true;
    }

    private static void CheckRequiredFiles(string folder)
    {
        foreach (string relative in RequiredFiles)
            if (!File.Exists(Under(folder, relative)))
                throw new InvalidDataException("启动器运行包缺少文件：" + relative);
    }

    private static void Extract(string folder, Stream bundle)
    {
        var entries = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        using (var zip = new ZipArchive(bundle, ZipArchiveMode.Read, true))
        {
            foreach (ZipArchiveEntry entry in zip.Entries)
            {
                string normalized = entry.FullName.Replace('\\', '/');
                bool directory = normalized.EndsWith("/", StringComparison.Ordinal);
                string relative = directory ? normalized.Substring(0, normalized.Length - 1) : normalized;
                if (relative.Equals(Marker, StringComparison.OrdinalIgnoreCase) || !entries.Add(relative))
                    throw new InvalidDataException("运行包包含重复或保留的路径。");
                foreach (string part in relative.Split('/'))
                    ValidateSegment(part);
                string target = Under(folder, relative);
                if (directory)
                {
                    Directory.CreateDirectory(target);
                    continue;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(target));
                using (Stream from = entry.Open())
                using (Stream to = new FileStream(target, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                    from.CopyTo(to);
            }
        }
    }

    private static void ValidateSegment(string part)
    {
        if (part.Length == 0 || part == "." || part == ".."
            || part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0
            || part.EndsWith(".", StringComparison.Ordinal) || part.EndsWith(" ", StringComparison.Ordinal))
            throw new InvalidDataException("运行包包含无效路径。");
        string name = part.Split('.')[0].ToUpperInvariant();
        if (name == "CON" || name == "PRN" || name == "AUX" || name == "NUL"
            || (name.Length == 4 && (name.StartsWith("COM", StringComparison.Ordinal)
                || name.StartsWith("LPT", StringComparison.Ordinal)) && "123456789¹²³".Contains(name.Substring(3))))
            throw new InvalidDataException("运行包包含保留的文件名。");
    }

    private static string Under(string parent, string relative)
    {
        string path = Path.GetFullPath(Path.Combine(parent, relative));
        string prefix = parent.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar)
            + Path.DirectorySeparatorChar;
        if (!path.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("运行包路径超出运行目录。");
        return path;
    }

    private static void RejectReparsePoint(string path)
    {
        if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
            throw new IOException("运行目录或文件指向其他位置：" + path);
    }
}

internal sealed class LauncherLaunchOptions
{
    internal const string DefaultFrameRate = "60";
    internal const string DefaultStreamBudget = "2500";
    private static readonly Regex FrameRateLine = OptionLine("frame_rate");
    private static readonly Regex StreamBudgetLine = OptionLine("stream_budget");
    private static readonly Regex ValidBudget = new Regex(@"^[1-9][0-9]{0,6}$", RegexOptions.CultureInvariant);
    private static readonly Encoding Utf8 = new UTF8Encoding(false, true);

    internal readonly string FrameRate;
    internal readonly string StreamBudget;

    internal LauncherLaunchOptions(string frameRate, string streamBudget)
    {
        FrameRate = frameRate;
        StreamBudget = streamBudget.Trim().ToLowerInvariant();
    }

    internal static LauncherLaunchOptions Read(string directory)
    {
        string file = Path.Combine(directory, "options.ini");
        Encoding encoding;
        string text = ReadOptionsText(file, out encoding);
        return new LauncherLaunchOptions(
            ValueOf(text, FrameRateLine, DefaultFrameRate),
            ValueOf(text, StreamBudgetLine, DefaultStreamBudget));
    }

    internal void Validate()
    {
        if (FrameRate != "30" && FrameRate != "40" && FrameRate != "60")
            throw new IOException("帧率上限可选 30、40 或 60。");
        if (StreamBudget != "default" && !ValidBudget.IsMatch(StreamBudget))
            throw new IOException("纹理流送预算请输入 default，或 1 至 9999999 之间的整数（MB）。");
    }

    internal void Save(string directory)
    {
        Validate();
        string file = Path.Combine(directory, "options.ini");
        Encoding encoding;
        string original = ReadOptionsText(file, out encoding);
        string revised = SetValue(original, FrameRateLine, "frame_rate", FrameRate);
        revised = SetValue(revised, StreamBudgetLine, "stream_budget", StreamBudget);
        if (revised == original) return;
        byte[] content = encoding.GetBytes(revised);
        byte[] preamble = encoding.GetPreamble();
        if (preamble.Length == 0)
        {
            LauncherFiles.WriteBytes(file, content);
            return;
        }
        byte[] bytes = new byte[preamble.Length + content.Length];
        Buffer.BlockCopy(preamble, 0, bytes, 0, preamble.Length);
        Buffer.BlockCopy(content, 0, bytes, preamble.Length, content.Length);
        LauncherFiles.WriteBytes(file, bytes);
    }

    private static Regex OptionLine(string key)
    {
        return new Regex(@"^[ \t]*" + key + @"[ \t]*=[ \t]*(?<value>[^;#\r\n]*?)[ \t]*(?:[;#][^\r\n]*)?(?=\r?$)",
            RegexOptions.IgnoreCase | RegexOptions.Multiline | RegexOptions.CultureInvariant);
    }

    private static Group LastValue(string text, Regex pattern)
    {
        MatchCollection found = pattern.Matches(text);
        return found.Count == 0 ? null : found[found.Count - 1].Groups["value"];
    }

    private static string ValueOf(string text, Regex pattern, string fallback)
    {
        Group value = LastValue(text, pattern);
        return value == null ? fallback : value.Value.Trim();
    }

    private static string SetValue(string text, Regex pattern, string key, string value)
    {
        Group old = LastValue(text, pattern);
        if (old != null)
            return text.Substring(0, old.Index) + value + text.Substring(old.Index + old.Length);
        string newline = text.IndexOf("\r\n", StringComparison.Ordinal) >= 0 ? "\r\n" : "\n";
        if (text.Length > 0 && !text.EndsWith("\n", StringComparison.Ordinal)) text += newline;
        return text + key + " = " + value + newline;
    }

    private static string ReadOptionsText(string file, out Encoding encoding)
    {
        encoding = Utf8;
        if (!File.Exists(file)) return "";
        byte[] bytes = File.ReadAllBytes(file);
        foreach (Encoding candidate in new[] { Encoding.UTF8, Encoding.Unicode, Encoding.BigEndianUnicode })
        {
            byte[] preamble = candidate.GetPreamble();
            int offset = 0;
            while (offset < preamble.Length && offset < bytes.Length && bytes[offset] == preamble[offset])
                offset++;
            if (offset != preamble.Length) continue;
            encoding = candidate;
            return candidate.GetString(bytes, offset, bytes.Length - offset);
        }
        try { return Utf8.GetString(bytes); }
        catch (DecoderFallbackException)
        {
            encoding = Encoding.Default;
            return encoding.GetString(bytes);
        }
    }
}
