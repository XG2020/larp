using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Xml;

internal sealed class StartupOptionValues
{
    private readonly Dictionary<string, string> menu;
    private string resolution;
    private string cvv = "0";
    internal readonly string SavedKeyboardDriving;

    internal StartupOptionValues(string stateDirectory, string gameDirectory)
    {
        string controlsPath = Path.Combine(stateDirectory, "controls.ini");
        var controls = ReadValues(ReadText(controlsPath), true, StringComparer.OrdinalIgnoreCase);
        string driving;
        if (controls.TryGetValue("keyboard_driving", out driving))
            SavedKeyboardDriving = Enabled(driving) ? "1" : "0";
        // The first launcher run seeds controls.ini, and the bundled template enables driving.
        else if (!File.Exists(controlsPath))
            SavedKeyboardDriving = "1";

        string title = Path.Combine(stateDirectory, "data", ReadTitleId(gameDirectory).ToString("X8", CultureInfo.InvariantCulture));
        menu = ReadValues(ReadText(Path.Combine(title, "menu_style.ini")), false, StringComparer.Ordinal);
        foreach (var entry in Entries(ReadText(Path.Combine(title, "settings.ini")), true))
        {
            string text = entry.Value.ToLowerInvariant();
            if (entry.Key == "resolution")
            {
                if (text == "default") resolution = null;
                else
                {
                    var size = Resolution(text);
                    if (size != null) resolution = size;
                }
            }
            if (entry.Key == "nvapi_cvv")
            {
                if (text == "default" || text == "off" || text == "0") cvv = "0";
                else if (text == "on" || text == "1") cvv = "1";
                else
                {
                    double number;
                    if (Double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out number))
                    {
                        if (Math.Abs(number) < 0.0001) cvv = "0";
                        else if (Math.Abs(number - 1) < 0.0001) cvv = "1";
                    }
                }
            }
        }
    }

    internal string Inherited(string key)
    {
        // Mirror Launch.ps1 and menu_choices in apps/larp/src/run.rs. The
        // launcher clears ambient LARP_* variables but leaves older aliases.
        switch (key)
        {
            case "LARP_DISPLAY_MODE":
                string display = (Environment.GetEnvironmentVariable("DARNER_DISPLAY_MODE") ?? "").Trim().ToLowerInvariant();
                if (display == "windowed") return "windowed";
                if (display == "borderless" || display == "borderless-fullscreen" || display == "borderless_fullscreen"
                    || display == "fullscreen" || display == "exclusive") return "borderless";
                return Menu("display_mode") == "borderless" ? "borderless" : "windowed";
            case "LARP_RESOLUTION": return resolution;
            case "LARP_HDR": return "0";
            case "LARP_STRETCH": return Menu("stretch") == "1" ? "1" : "0";
            case "LARP_DARK_TITLE":
                string theme = (Environment.GetEnvironmentVariable("DARNER_DARK_TITLE") ?? "").Trim();
                return theme == "1" || theme == "0" ? theme : "auto";
            case "LARP_CONTROLS":
                string controls = Menu("controls");
                if (controls == "mnk" || controls == "pad") return controls;
                switch ((Environment.GetEnvironmentVariable("DARNER_CONTROLS") ?? "").Trim().ToLowerInvariant())
                {
                    case "mnk": case "kbm": case "kb": case "mouse": case "keyboard": return "mnk";
                    case "pad": case "controller": case "gamepad": return "pad";
                    default: return "auto";
                }
            case "LARP_PROMPTS":
                string prompts = Menu("prompts");
                return prompts == "xbox" || prompts == "playstation" || prompts == "keys" ? prompts : "auto";
            case "LARP_DS_TRIGGERS": return "1";
            case "LARP_KEYBOARD_DRIVING": return SavedKeyboardDriving ?? "1";
            case "LARP_PERF_OVERLAY": return Menu("perf_overlay") == "1" ? "1" : "0";
            case "LARP_NO_ADVISOR": return Menu("advisor") == "0" ? "1" : "0";
            case "LARP_PRELOAD_THREADS": return "";
            case "LARP_DSTORAGE_WORKERS": return DirectStorageWorkers();
            case "LARP_PIPELINE_WAIT_MS": return "0";
            case "LARP_RESIDENCY_ALIAS_POOL": return "0";
            case "LARP_ALIAS_SHARE": return "";
            case "LARP_FG_BACKEND": return "";
            case "LARP_MFG_UNLOCKER": return Menu("mfg_unlocker") == "1" ? "1" : "0";
            case "LARP_CVV": return cvv;
            default: throw new ArgumentException("Unknown startup option.", "key");
        }
    }

    private string Menu(string key)
    {
        string value;
        return menu.TryGetValue(key, out value) ? value : "";
    }

    private static bool Enabled(string value)
    {
        return value == "1" || value.Equals("true", StringComparison.OrdinalIgnoreCase)
            || value.Equals("on", StringComparison.OrdinalIgnoreCase);
    }

    private static string DirectStorageWorkers()
    {
        string legacy = (Environment.GetEnvironmentVariable("DARNER_DSTORAGE_WORKERS") ?? "").Trim();
        ulong count;
        if (legacy.StartsWith("-", StringComparison.Ordinal)
            || !UInt64.TryParse(legacy, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out count))
            return "auto";
        return Math.Min(64UL, Math.Max(1UL, count)).ToString(CultureInfo.InvariantCulture);
    }

    private static string Resolution(string value)
    {
        // settings.rs accepts the title's packed numeric resolution as well
        // as the usual names and dimensions written by the F10 menu.
        double number;
        if (Double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out number)
            && number >= 0 && number <= UInt32.MaxValue && Math.Abs(number - Math.Round(number)) < 0.0001)
        {
            uint packed = (uint)Math.Round(number);
            value = (packed >> 16).ToString(CultureInfo.InvariantCulture) + "x" + (packed & 0xFFFF).ToString(CultureInfo.InvariantCulture);
        }
        switch (value)
        {
            case "4k": case "2160p": case "3840x2160": return "3840x2160";
            case "1440p": case "2560x1440": return "2560x1440";
            case "1080p": case "1920x1080": return "1920x1080";
            case "936p": case "1664x936": return "1664x936";
            case "720p": case "1280x720": return "1280x720";
            default: return IsNativeUltrawide(value) ? value : null;
        }
    }

    internal static bool IsNativeUltrawide(string value)
    {
        return value == "3440x1440" || value == "3840x1200" || value == "5120x1440";
    }

    private static uint ReadTitleId(string gameDirectory)
    {
        if (String.IsNullOrWhiteSpace(gameDirectory)) return 0;
        try
        {
            string path = Path.Combine(gameDirectory.Trim(), "MicrosoftGame.config");
            if (!File.Exists(path)) return 0;
            var doc = new XmlDocument { XmlResolver = null };
            using (var reader = XmlReader.Create(path, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null }))
                doc.Load(reader);
            XmlNode title = doc.SelectSingleNode("/Game/TitleId");
            uint id;
            if (title != null && UInt32.TryParse(title.InnerText.Trim(), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out id))
                return id;
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
        catch (XmlException) { }
        catch (ArgumentException) { }
        catch (NotSupportedException) { }
        return 0;
    }

    internal static Dictionary<string, string> ReadOverrides(string path)
    {
        return ReadValues(ReadText(path), true, StringComparer.OrdinalIgnoreCase, true);
    }

    private static string ReadText(string path)
    {
        return File.Exists(path) ? File.ReadAllText(path, Encoding.UTF8) : "";
    }

    private static Dictionary<string, string> ReadValues(string text, bool comments, StringComparer comparer, bool keepEmpty = false)
    {
        var values = new Dictionary<string, string>(comparer);
        foreach (var entry in Entries(text, comments))
            if (keepEmpty || entry.Value.Length != 0)
                values[entry.Key] = entry.Value;
        return values;
    }

    private static IEnumerable<KeyValuePair<string, string>> Entries(string text, bool comments)
    {
        using (var reader = new StringReader(text))
        {
            for (string line = reader.ReadLine(); line != null; line = reader.ReadLine())
            {
                string key, value;
                if (ReadEntry(line, comments, out key, out value))
                    yield return new KeyValuePair<string, string>(key, value);
            }
        }
    }

    private static readonly char[] CommentChars = { ';', '#' };

    private static bool ReadEntry(string line, bool comments, out string key, out string value)
    {
        int comment = comments ? line.IndexOfAny(CommentChars) : -1;
        if (comment >= 0) line = line.Substring(0, comment);
        int separator = line.IndexOf('=');
        key = separator > 0 ? line.Substring(0, separator).Trim() : "";
        value = separator > 0 ? line.Substring(separator + 1).Trim() : "";
        return key.Length != 0 && (!comments || key[0] != '[');
    }

    internal static void SaveOverrides(string path, Dictionary<string, string> edits, Func<string, string, bool> remove = null)
    {
        if (edits.Count == 0 && remove == null) return;
        string original = ReadText(path);
        var current = ReadValues(original, true, StringComparer.OrdinalIgnoreCase, true);
        var changed = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var edit in edits)
        {
            string previous;
            bool present = current.TryGetValue(edit.Key, out previous);
            if (edit.Value.Length == 0 ? present : !String.Equals(previous, edit.Value, StringComparison.OrdinalIgnoreCase))
                changed.Add(edit.Key, edit.Value);
        }
        if (changed.Count == 0 && remove == null) return;

        // Keep unrelated entries and comments, and clear even duplicated
        // assignments of the keys the user explicitly reset.
        string newline = original.Contains("\r\n") ? "\r\n" : "\n";
        var output = new StringBuilder();
        bool removed = false;
        using (var reader = new StringReader(original))
        {
            for (string line = reader.ReadLine(); line != null; line = reader.ReadLine())
            {
                string key, value;
                if (ReadEntry(line, true, out key, out value) &&
                    (changed.ContainsKey(key) || (remove != null && remove(key, value))))
                {
                    removed = true;
                    int comment = line.IndexOfAny(CommentChars);
                    if (comment >= 0) output.Append(line.Substring(comment)).Append(newline);
                }
                else output.Append(line).Append(newline);
            }
        }
        foreach (var edit in changed)
            if (edit.Value.Length != 0) output.Append(edit.Key).Append('=').Append(edit.Value).Append(newline);
        if (removed || changed.Count != 0)
            LauncherFiles.WriteText(path, output.ToString());
    }
}
