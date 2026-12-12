using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Xml;

internal sealed class StartupOptionValues
{
    private readonly Dictionary<string, string> menu;
    private readonly Dictionary<string, string> settings;
    private readonly string bindingPrompts;
    private readonly string savedStreamBudget;
    private string resolution;
    private string cvv = "0";
    internal readonly string SavedKeyboardDriving;

    internal StartupOptionValues(string stateDirectory, string gameDirectory)
    {
        string controlsPath = Path.Combine(stateDirectory, "controls.ini");
        var controls = ReadValues(ReadText(controlsPath), true, StringComparer.OrdinalIgnoreCase);
        string bindingsPath = Path.Combine(stateDirectory, "bindings.ini");
        bool nativeBindings = File.Exists(bindingsPath);
        var bindings = ReadValues(ReadText(bindingsPath), true, StringComparer.OrdinalIgnoreCase);
        string prompts;
        bindingPrompts = bindings.TryGetValue("Prompts", out prompts) ? PromptChoice(prompts) : nativeBindings ? "auto" : null;
        // Original controls.ini stores input bindings, while the imported native
        // bindings.ini owns prompt style. With neither value, Vodka uses auto.
        if (bindingPrompts == null && controls.TryGetValue("prompts", out prompts))
            bindingPrompts = PromptChoice(prompts);
        var options = ReadValues(ReadText(Path.Combine(stateDirectory, "options.ini")), true, StringComparer.OrdinalIgnoreCase);
        string stream;
        savedStreamBudget = options.TryGetValue("stream_budget", out stream) ? Budget(stream) : null;
        string driving;
        if (nativeBindings)
            SavedKeyboardDriving = bindings.TryGetValue("KeyboardDriving", out driving) ? Enabled(driving) ? "1" : "0" : "1";
        else if (controls.TryGetValue("keyboard_driving", out driving))
            SavedKeyboardDriving = Enabled(driving) ? "1" : "0";
        // The first launcher run seeds controls.ini, and the bundled template enables driving.
        else if (!File.Exists(controlsPath))
            SavedKeyboardDriving = "1";

        string title = Path.Combine(stateDirectory, "data", ReadTitleId(gameDirectory).ToString("X8", CultureInfo.InvariantCulture));
        menu = ReadValues(ReadText(Path.Combine(title, "menu_style.ini")), true, StringComparer.Ordinal);
        string titleSettings = ReadText(Path.Combine(title, "settings.ini"));
        settings = ReadValues(titleSettings, true, StringComparer.Ordinal);
        foreach (var entry in Entries(titleSettings, true))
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
                string savedDisplay;
                return DisplayMode(Environment.GetEnvironmentVariable("DARNER_DISPLAY_MODE"))
                    ?? (settings.TryGetValue("display_mode", out savedDisplay) ? SavedDisplayMode(savedDisplay) : null)
                    ?? DisplayMode(Menu("display_mode")) ?? "borderless";
            case "LARP_RESOLUTION": return resolution;
            case "LARP_HDR": return SettingSwitch("hdr", "0");
            case "LARP_DEPTH_OF_FIELD": return SettingSwitch("depth_of_field", "1");
            case "LARP_VIGNETTE": return SettingSwitch("vignette", "1");
            case "LARP_AIM_VIGNETTE": return SettingSwitch("aim_vignette", "1");
            case "LARP_DARK_EDGES": return SettingSwitch("dark_edges", "1");
            case "LARP_HEAT_HAZE": return SettingSwitch("heat_haze", "1");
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
                string menuPrompts = PromptChoice(Menu("prompts"));
                return menuPrompts != null && menuPrompts != "auto" ? menuPrompts : bindingPrompts ?? "auto";
            case "LARP_DS_TRIGGERS":
                string triggers = Menu("ds_triggers").Trim();
                return triggers == "0" || triggers == "1" ? triggers : "1";
            case "LARP_KEYBOARD_DRIVING": return SavedKeyboardDriving ?? "1";
            case "LARP_PERF_OVERLAY":
                return Menu("perf_overlay") == "mini" ? "mini" : Menu("perf_overlay") == "1" ? "1" : "0";
            case "LARP_STREAM_BUDGET": return savedStreamBudget ?? Budget(Menu("stream_budget"));
            case "LARP_CARD_BUDGET": return Budget(Menu("card_budget"));
            case "LARP_NO_ADVISOR": return Menu("advisor") == "0" ? "1" : "0";
            case "LARP_PRELOAD_THREADS": return "";
            case "LARP_DSTORAGE_WORKERS": return DirectStorageWorkers();
            case "LARP_PIPELINE_WAIT_MS": return "0";
            case "LARP_RESIDENCY_ALIAS_POOL": return "0";
            case "LARP_ALIAS_SHARE": return "";
            case "LARP_FG_BACKEND":
                string backend = Menu("fg_backend").Trim().ToLowerInvariant();
                return backend == "ngx" ? "streamline" : backend == "fsr" || backend == "streamline" || backend == "xefg" ? backend : "";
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

    private string SettingSwitch(string key, string fallback)
    {
        string value;
        if (!settings.TryGetValue(key, out value)) return fallback;
        switch (value.Trim().ToLowerInvariant())
        {
            case "off": case "0": return "0";
            case "on": case "1": return "1";
            case "default": return fallback;
        }
        double number;
        if (Double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out number))
        {
            if (Math.Abs(number) < 0.0001) return "0";
            if (Math.Abs(number - 1) < 0.0001) return "1";
        }
        return fallback;
    }

    private static string PromptChoice(string value)
    {
        switch ((value ?? "").Trim().ToLowerInvariant())
        {
            case "auto": return "auto";
            case "xbox": return "xbox";
            case "playstation": case "ps": case "dualsense": return "playstation";
            case "keys": case "keycaps": case "keyboard": case "kb": return "keys";
            default: return null;
        }
    }

    private static string DisplayMode(string value)
    {
        switch ((value ?? "").Trim().ToLowerInvariant())
        {
            case "windowed": case "window": case "0": return "windowed";
            case "borderless": case "borderless-fullscreen": case "borderless_fullscreen":
            case "fullscreen": case "exclusive": case "1": return "borderless";
            default: return null;
        }
    }

    private static string SavedDisplayMode(string value)
    {
        string named = DisplayMode(value);
        if (named != null) return named;
        double number;
        if (Double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out number))
        {
            if (Math.Abs(number) < 0.0001) return "windowed";
            if (Math.Abs(number - 1) < 0.0001) return "borderless";
        }
        return null;
    }

    internal static void SaveKeyboardDriving(string stateDirectory, string value)
    {
        if (value != "0" && value != "1") throw new ArgumentException("Use a keyboard-driving switch.", "value");
        string bindings = Path.Combine(stateDirectory, "bindings.ini");
        if (File.Exists(bindings))
            SaveOverrides(bindings, new Dictionary<string, string> { { "KeyboardDriving", value } });
        SaveOverrides(Path.Combine(stateDirectory, "controls.ini"), new Dictionary<string, string> { { "keyboard_driving", value } });
    }

    internal static string Budget(string value)
    {
        ulong number;
        return UInt64.TryParse((value ?? "").Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out number)
            && number >= 1 && number <= 1048576 ? number.ToString(CultureInfo.InvariantCulture) : null;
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
            case "3840x2400": case "2560x1600": case "1920x1200": case "1680x1050": case "1280x800": return value;
            default: return IsNativeUltrawide(value) ? value : null;
        }
    }

    internal static bool IsNativeUltrawide(string value)
    {
        return value == "3440x1440" || value == "3840x1200" || value == "5120x1440";
    }

    // Keep values unknown to 1.1.19 out of its strictly validated startup file.
    internal static bool IsExtendedValue(string key, string value)
    {
        value = (value ?? "").ToLowerInvariant();
        switch (key.ToUpperInvariant())
        {
            case "LARP_DEPTH_OF_FIELD": case "LARP_VIGNETTE": case "LARP_AIM_VIGNETTE":
            case "LARP_DARK_EDGES": case "LARP_HEAT_HAZE":
            case "LARP_STREAM_BUDGET": case "LARP_CARD_BUDGET": return true;
            case "LARP_PERF_OVERLAY": return value == "mini";
            case "LARP_RESOLUTION":
                return value == "1280x800" || value == "1680x1050" || value == "1920x1200"
                    || value == "2560x1600" || value == "3840x2400";
            default: return false;
        }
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
