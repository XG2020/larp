[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$artifact = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath
$output = [IO.Directory]::CreateDirectory($OutputDirectory).FullName
$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$scratch = [IO.Directory]::CreateDirectory((Join-Path $root ('LarpLayoutTest-' + [guid]::NewGuid().ToString('N')))).FullName
try {
    $source = Join-Path $scratch 'Probe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows.Forms;

internal static class Probe
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic;
    private static readonly List<string> Failures = new List<string>();
    private static readonly string[] RadioButtons = { "ReloadRadio", "ChooseRadioMusic", "OpenRadioMusic", "SaveRadio" };
    private static readonly string[] ModButtons = { "ImportMod", "ToggleMod", "RemoveMod", "RefreshMods", "OpenModsFolder" };
    private static Type launcher;

    private static void Check(bool passed, string message)
    {
        if (!passed) Failures.Add(message);
    }

    private static T Field<T>(object form, string name)
    {
        return (T)launcher.GetField(name, Instance).GetValue(form);
    }

    private static Form MakeForm(string home)
    {
        return (Form)Activator.CreateInstance(launcher, Instance, null, new object[] { home }, null);
    }

    private static IEnumerable<Control> Descendants(Control root)
    {
        foreach (Control child in root.Controls)
        {
            yield return child;
            foreach (Control nested in Descendants(child)) yield return nested;
        }
    }

    private static void Select(Form form, int page)
    {
        launcher.GetMethod("SelectPage", Instance).Invoke(form, new object[] { page });
        typeof(Control).GetMethod("CreateControl", Instance, null, new[] { typeof(bool) }, null)
            .Invoke(form, new object[] { true });
        form.PerformLayout();
        foreach (Control control in Descendants(form)) control.PerformLayout();
    }

    private static Button ButtonOn(Control page, string name)
    {
        var button = Descendants(page).OfType<Button>().FirstOrDefault(item => item.Name == name);
        Check(button != null, "Missing button " + name);
        return button;
    }

    private static void Fits(Form form, Control control)
    {
        if (control == null) return;
        string label = form.ClientSize + " " + control.Name;
        var visible = new Rectangle(Point.Empty, control.Size);
        for (Control item = control; item.Parent != null; item = item.Parent)
        {
            visible.Offset(item.Left, item.Top);
            Check(item.Parent.ClientRectangle.Contains(visible), label + " clipped by " +
                item.Parent.GetType().Name + " at " + visible + " inside " + item.Parent.ClientRectangle);
        }

        var text = TextRenderer.MeasureText(control.Text, control.Font, Size.Empty,
            TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
        int sideSpace = control is CheckBox ? 24 : 4;
        var box = control.ClientRectangle;
        Check(text.Width + sideSpace + control.Padding.Horizontal <= box.Width &&
              text.Height + 2 + control.Padding.Vertical <= box.Height,
              label + " text " + text + " is clipped inside " + box);
        Console.WriteLine("{0}: {1} client {2}x{3}, text {4}x{5}, window position {6},{7}",
            form.ClientSize, control.Name, box.Width, box.Height, text.Width, text.Height, visible.X, visible.Y);
    }

    private static void Capture(Form form, string output, string page)
    {
        using (var pixels = new Bitmap(form.ClientSize.Width, form.ClientSize.Height, PixelFormat.Format24bppRgb))
        {
            form.DrawToBitmap(pixels, new Rectangle(Point.Empty, pixels.Size));
            pixels.Save(Path.Combine(output, String.Format("{0}-{1}x{2}.png", page, pixels.Width, pixels.Height)), ImageFormat.Png);
        }
    }

    private static void Click(Button button)
    {
        typeof(Button).GetMethod("OnClick", Instance).Invoke(button, new object[] { EventArgs.Empty });
    }

    private static void CheckMusicFolder(Form form, Label header, string path)
    {
        Check(header.Text == path, "Radio header does not identify the current song folder: " + header.Text);
        Check(Field<ToolTip>(form, "tips").GetToolTip(header) == path, "Radio header must offer the full path.");
        Check(!header.UseMnemonic, "Radio folder paths must display ampersands literally.");
        Check(header.AutoEllipsis, "Long radio folder paths must be shortened to fit.");
    }

    private static void CheckRadioSettings(Form form, Control page, bool bundled)
    {
        var choose = ButtonOn(page, "ChooseRadioMusic");
        var reload = ButtonOn(page, "ReloadRadio");
        var save = ButtonOn(page, "SaveRadio");
        var caption = Descendants(page).OfType<Label>().FirstOrDefault(item => item.Name == "RadioMusicFolderCaption");
        var header = Descendants(page).OfType<Label>().FirstOrDefault(item => item.Name == "RadioSelectedMusicFolder");
        Check(choose != null && choose.Text == "\u9009\u62e9\u6587\u4ef6\u5939", "Incorrect song folder button caption.");
        Check(caption != null && caption.Text == "\u5f53\u524d\u6b4c\u66f2\u6587\u4ef6\u5939", "Missing current song folder caption.");
        Check(header != null, "Missing current song folder in radio header.");
        Check(reload != null && reload.Enabled == bundled, "Radio reload should follow the bundled edition.");
        Check(Descendants(page).OfType<TextBox>().All(item => item.Name == "RadioStationName"),
            "The music path should appear only in the top card.");
        if (header == null || reload == null || !reload.Enabled) return;

        var station = Descendants(page).First(item => item.Name == "RadioStationName");
        var applySelection = launcher.GetMethod("ApplySelectedRadioMusicFolder", Instance);
        string profile = Field<string>(form, "stateDirectory");
        string settings = Path.Combine(profile, "our-radio.ini");
        string savedStation = station.Text;
        string savedFolder = Path.Combine(profile, "CustomRadio");
        string savedSettings = File.Exists(settings) ? File.ReadAllText(settings) : null;
        CheckMusicFolder(form, header, savedFolder);

        // Bypass the modal shell picker and exercise its success and cancel callbacks.
        string draftFolder = Path.Combine(profile, new string('m', 65) + " \u4e2d\u6587 & [draft]");
        station.Text = "Unsaved layout test station";
        applySelection.Invoke(form, new object[] { draftFolder });
        CheckMusicFolder(form, header, draftFolder);
        applySelection.Invoke(form, new object[] { null });
        CheckMusicFolder(form, header, draftFolder);
        Check((File.Exists(settings) ? File.ReadAllText(settings) : null) == savedSettings,
            "Selecting a radio path saved it before the user clicked Save.");
        Click(reload);
        Check(station.Text == savedStation, "Radio reload did not restore the saved station.");
        CheckMusicFolder(form, header, savedFolder);

        if (save != null && save.Enabled)
        {
            applySelection.Invoke(form, new object[] { draftFolder });
            Click(save);
            Check(File.ReadAllLines(settings).Contains("music_dir=" + draftFolder), "The chosen radio folder was not saved.");
            Click(reload);
            CheckMusicFolder(form, header, draftFolder);
            applySelection.Invoke(form, new object[] { savedFolder });
            Click(save);
        }

        string anotherProfile = Path.Combine(profile, "second-profile");
        Directory.CreateDirectory(anotherProfile);
        string anotherSettings = Path.Combine(anotherProfile, "our-radio.ini");
        string anotherFolder = Path.Combine(anotherProfile, "Songs");
        File.WriteAllText(anotherSettings, "music_dir=" + anotherFolder + Environment.NewLine);
        var stateField = launcher.GetField("stateDirectory", Instance);
        var refresh = launcher.GetMethod("RefreshRadioContext", Instance);
        stateField.SetValue(form, anotherProfile);
        refresh.Invoke(form, new object[] { false });
        CheckMusicFolder(form, header, anotherFolder);
        using (File.Open(anotherSettings, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            Click(reload);
            Check(!header.Text.Contains(anotherFolder) && String.IsNullOrEmpty(Field<ToolTip>(form, "tips").GetToolTip(header)),
                "An unreadable profile left a stale song folder in the header.");
        }
        stateField.SetValue(form, profile);
        refresh.Invoke(form, new object[] { false });
        CheckMusicFolder(form, header, savedFolder);
    }

    private static void CheckUsageHelp(Panel page, bool xefg, bool streamline)
    {
        var controls = Descendants(page).ToArray();
        Check(controls.All(control => control.Text.IndexOf("Vodka", StringComparison.OrdinalIgnoreCase) < 0),
            "Launcher usage text should describe the game and launcher without runtime branding.");
        var guide = controls.SingleOrDefault(control => control.Name == "XeFGGuide");
        Check((guide != null) == xefg, "The XeFG guide should follow the bundled SDK.");
        Check(controls.Any(control => control.Name == "StreamlineGuide") == streamline,
            "The Streamline guide should follow the bundled SDK.");
        Check(controls.Any(control => control.Name == "SaveGuide"), "Missing save-management help.");
        Check(controls.Any(control => control.Name == "ModsGuide"), "Missing mod-management help.");
        var displayHelp = controls.OfType<Label>().Where(label => label.Text.Contains("3840 \u00d7 1200")).ToArray();
        Check(displayHelp.Length == 1 && displayHelp[0].Text.Contains("3440 \u00d7 1440") &&
              displayHelp[0].Text.Contains("5120 \u00d7 1440") && displayHelp[0].Text.Contains("SDR") &&
              displayHelp[0].Text.Contains("F10"), "Missing native ultrawide settings in usage help.");
        Check(controls.OfType<Label>().Any(label => label.Text.Contains("Alt + Enter") &&
              label.Text.Contains("\u8bb0\u4f4f")), "Missing Alt+Enter persistence in usage help.");
        foreach (var label in displayHelp)
            Check(label.ClientSize.Height >= label.GetPreferredSize(new Size(label.ClientSize.Width, 0)).Height,
                  "The ultrawide settings are clipped at " + page.ClientSize + ".");
        if (guide != null)
        {
            var labels = Descendants(guide).OfType<Label>().ToArray();
            Check(labels.Any(label => label.Text.Contains("F9") && label.Text.Contains("Intel SDK")),
                "XeFG help must tell the player where to read the SDK count in F9.");
            Check(labels.Any(label => label.Text.Contains("F10") && label.Text.Contains("\u8d85\u5206\u8fa8\u7387")) &&
                  labels.Any(label => label.Text.Contains("\u4e0b\u6b21\u542f\u52a8") && label.Text.Contains("\u56fa\u5b9a 2\u00d7") &&
                                     label.Text.Contains("\u91cd\u542f")),
                "XeFG help must explain automatic 2x on startup, restarting, and the F10 upscaler.");
            Check(labels.Any(label => label.Text.Contains("2 \u5e27") && label.Text.Contains("1 \u5e27") &&
                  label.Text.Contains("-") && label.Text.Contains("SDK")),
                "XeFG help must explain the two SDK counts and the placeholder for a missing report.");
            foreach (var label in labels)
            {
                int width = label.ClientSize.Width;
                var preferred = label.GetPreferredSize(new Size(width, 0));
                Check(width > 0 && label.ClientSize.Height >= preferred.Height,
                    "XeFG guide text is clipped at " + page.ClientSize + " [" + label.Text + "].");
            }
        }

        var last = controls.OfType<LinkLabel>().Single(control => control.Name == "ProjectLink");
        Check(page.AutoScroll && page.DisplayRectangle.Height > page.ClientSize.Height,
            "The help page must offer vertical scrolling.");
        page.AutoScrollPosition = new Point(0, page.DisplayRectangle.Height);
        var linkBounds = page.RectangleToClient(last.RectangleToScreen(last.ClientRectangle));
        Check(page.AutoScrollPosition.Y < 0 && page.ClientRectangle.Contains(linkBounds),
            "The last row in the help page cannot be reached by scrolling to the bottom.");
        page.AutoScrollPosition = Point.Empty;
    }

    private static ComboBox Backend(Form dialog)
    {
        return Descendants(dialog).OfType<ComboBox>().SingleOrDefault(item => item.Name == "LARP_FG_BACKEND");
    }

    private static string OptionValue(object item)
    {
        return (string)item.GetType().GetField("Value", Instance).GetValue(item);
    }

    private static void CheckBackendOptions(Assembly exe, string profile, bool streamline, bool xefg)
    {
        var type = exe.GetType("StartupOptionsDialog+StartupOptionsForm", true);
        Func<Form> open = () => (Form)Activator.CreateInstance(type, Instance, null, new object[] { profile, "" }, null);
        Directory.CreateDirectory(profile);
        string legacyPath = Path.Combine(profile, "streamline-options.ini");
        string xefgPath = Path.Combine(profile, "xefg-options.ini");
        string legacyValue = "ngx";
        string legacyText = "# Existing profile\r\nLARP_FG_BACKEND=" + legacyValue + "\r\n";
        File.WriteAllText(legacyPath, legacyText);
        using (var dialog = open())
        {
            var backend = Backend(dialog);
            Check(backend != null, "The backend control must always offer FSR.");
            var choices = new List<string> { "", "fsr", "streamline" };
            if (xefg) choices.Add("xefg");
            Check(backend.Items.Cast<object>().Select(OptionValue).SequenceEqual(choices), "Incorrect backend choices.");
            Check(OptionValue(backend.SelectedItem) == "streamline", "Legacy NGX did not migrate to Streamline.");
            Check(File.ReadAllText(legacyPath) == legacyText, "Opening the dialog must defer migration until Save.");
            Check(Descendants(dialog).OfType<Label>().Any(item => item.Text.Contains("旧 NGX 选择已迁移")),
                "The migration must be explained in the dialog.");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllLines(legacyPath).Contains("LARP_FG_BACKEND=streamline"), "Saving did not persist the NGX migration.");
        using (var dialog = open())
        {
            var backend = Backend(dialog);
            Check(!backend.Items.Cast<object>().Any(item => OptionValue(item) == "ngx"), "Vodka must not offer an independent NGX backend.");
            if (!xefg)
            {
                backend.SelectedItem = backend.Items.Cast<object>().Single(item => OptionValue(item) == "fsr");
                Click(ButtonOn(dialog, "StartupOptionsSave"));
                Check(File.ReadAllLines(legacyPath).Contains("LARP_FG_BACKEND=fsr"), "FSR was not saved.");
                return;
            }
            backend.SelectedItem = backend.Items.Cast<object>().Single(item => OptionValue(item) == "xefg");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
            Check(dialog.DialogResult == DialogResult.OK, "Saving XeFG did not close the dialog.");
        }
        Check(File.ReadAllLines(legacyPath).Contains("LARP_FG_BACKEND=streamline"), "Choosing XeFG changed the migrated backend.");
        Check(File.ReadAllLines(xefgPath).Contains("LARP_FG_BACKEND=xefg"), "XeFG was not saved in its option file.");
        using (var dialog = open())
        {
            var backend = Backend(dialog);
            Check(OptionValue(backend.SelectedItem) == "xefg", "XeFG was not restored over a legacy backend.");
            backend.SelectedItem = backend.Items.Cast<object>().Single(item => OptionValue(item) == "fsr");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllLines(legacyPath).Contains("LARP_FG_BACKEND=fsr"), "Switching back to FSR was not saved.");
        Check(!File.ReadAllLines(xefgPath).Any(line => line.StartsWith("LARP_FG_BACKEND=", StringComparison.Ordinal)),
            "An obsolete XeFG override would shadow a new backend selection.");
        using (var dialog = open())
        {
            Check(OptionValue(Backend(dialog).SelectedItem) == "fsr", "FSR selection was not restored.");
            Click(ButtonOn(dialog, "StartupOptionsRestoreDefaults"));
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllText(legacyPath).Trim() == "# Existing profile", "Automatic backend should clear its override.");
    }

    private static void CheckResolutionOptions(Assembly exe, string profile)
    {
        var type = exe.GetType("StartupOptionsDialog+StartupOptionsForm", true);
        Func<Form> open = () => (Form)Activator.CreateInstance(type, Instance, null, new object[] { profile, "" }, null);
        Func<Form, ComboBox> output = dialog => Descendants(dialog).OfType<ComboBox>().Single(item => item.Name == "LARP_RESOLUTION");
        string title = Directory.CreateDirectory(Path.Combine(profile, "data", "00000000")).FullName;
        string settings = Path.Combine(title, "settings.ini");
        string legacy = Path.Combine(profile, "startup-options.ini");
        string ultrawide = Path.Combine(profile, "ultrawide-options.ini");
        const string legacyText = "# Existing profile\r\nLARP_DISPLAY_MODE=borderless\r\nLARP_RESOLUTION=1920x1080\r\n";
        string titleSettings = "[picture]\nresolution = " + ((3840 << 16) | 1200).ToString(System.Globalization.CultureInfo.InvariantCulture) + "\n";
        File.WriteAllText(legacy, legacyText);
        File.WriteAllText(settings, titleSettings);

        string[] modes = { "3440x1440", "3840x1200", "5120x1440" };
        string previous = "1920x1080";
        foreach (string mode in modes)
        {
            using (var dialog = open())
            {
                var size = output(dialog);
                Check(OptionValue(size.SelectedItem) == previous, previous + " was not restored.");
                size.SelectedItem = size.Items.Cast<object>().Single(item => OptionValue(item) == mode);
                Click(ButtonOn(dialog, "StartupOptionsSave"));
                Check(dialog.DialogResult == DialogResult.OK, mode + " did not save.");
            }
            Check(File.ReadAllText(legacy) == legacyText, "Selecting " + mode + " changed the older launcher's settings.");
            Check(File.ReadAllLines(ultrawide).Contains("LARP_RESOLUTION=" + mode), mode + " missing from the ultrawide options.");
            previous = mode;
        }
        using (var dialog = open())
        {
            var size = output(dialog);
            Check(OptionValue(size.SelectedItem) == previous, previous + " did not override the old profile.");
            size.SelectedItem = size.Items.Cast<object>().Single(item => OptionValue(item) == "2560x1440");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllLines(legacy).Contains("LARP_RESOLUTION=2560x1440"), "Standard resolution did not save to the old profile.");
        Check(!File.ReadAllLines(ultrawide).Any(line => line.StartsWith("LARP_RESOLUTION=", StringComparison.Ordinal)),
            "An old ultrawide override would shadow the new standard resolution.");
        using (var dialog = open())
        {
            var size = output(dialog);
            var inherited = size.Items.Cast<object>().Single(item => OptionValue(item) == "");
            Check(inherited.ToString().Contains("3840 \u00d7 1200"), "The inherited packed resolution was not recognized or labeled.");
            size.SelectedItem = inherited;
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        var saved = File.ReadAllLines(legacy);
        Check(saved.Contains("LARP_DISPLAY_MODE=borderless") && !saved.Any(line => line.StartsWith("LARP_RESOLUTION=", StringComparison.Ordinal)),
            "Selecting the inherited resolution should only clear the resolution override.");
        Check(File.ReadAllText(settings) == titleSettings, "Launcher overrides changed the resolution saved from the game.");

        const string handWritten = legacyText + " larp_resolution = 3840X1200 ; keep this note\r\n";
        File.Delete(ultrawide);
        File.WriteAllText(legacy, handWritten);
        using (var dialog = open())
        {
            Check(OptionValue(output(dialog).SelectedItem) == "3840x1200", "The manually saved ultrawide choice was not restored.");
            Click(ButtonOn(dialog, "StartupOptionsCancel"));
        }
        Check(File.ReadAllText(legacy) == handWritten && !File.Exists(ultrawide), "Opening and canceling migrated the legacy resolution.");
        using (var dialog = open())
        {
            Click(ButtonOn(dialog, "StartupOptionsSave"));
            Check(dialog.DialogResult == DialogResult.OK, "Saving did not migrate the manual ultrawide choice.");
        }
        Check(File.ReadAllText(legacy) == legacyText + "; keep this note\r\n",
            "Migration removed the standard backup resolution or comments.");
        Check(File.ReadAllLines(ultrawide).Contains("LARP_RESOLUTION=3840x1200"), "Manual resolution was not migrated into the new options file.");

        File.WriteAllText(legacy, "LARP_RESOLUTION=3440x1440\r\n" + legacyText);
        using (var dialog = open())
        {
            var size = output(dialog);
            Check(OptionValue(size.SelectedItem) == "3840x1200", "The new file should override a manual legacy setting.");
            size.SelectedItem = size.Items.Cast<object>().Single(item => OptionValue(item) == "5120x1440");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllText(legacy) == legacyText, "Switching ultrawide choices should only remove the legacy ultrawide line.");
        Check(File.ReadAllLines(ultrawide).Contains("LARP_RESOLUTION=5120x1440"), "The new ultrawide choice should replace the migrated one.");

        File.WriteAllText(legacy, "LARP_RESOLUTION=3440x1440\r\n" + legacyText);
        using (var dialog = open())
        {
            var size = output(dialog);
            size.SelectedItem = size.Items.Cast<object>().Single(item => OptionValue(item) == "1920x1080");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(File.ReadAllText(legacy) == legacyText, "Selecting the existing standard choice left a legacy ultrawide line.");
        Check(!File.ReadAllLines(ultrawide).Any(line => line.StartsWith("LARP_RESOLUTION=", StringComparison.Ordinal)),
            "Selecting the existing standard choice did not clear the new ultrawide override.");

        string style = Path.Combine(title, "menu_style.ini");
        const string savedMode = "display_mode = borderless\n";
        File.WriteAllText(style, savedMode);
        using (var dialog = open())
        {
            var mode = Descendants(dialog).OfType<ComboBox>().Single(item => item.Name == "LARP_DISPLAY_MODE");
            Check(OptionValue(mode.SelectedItem) == "borderless", "The explicit display mode was not restored.");
            mode.SelectedItem = mode.Items.Cast<object>().Single(item => OptionValue(item) == "");
            Click(ButtonOn(dialog, "StartupOptionsSave"));
        }
        Check(!File.ReadAllLines(legacy).Any(line => line.StartsWith("LARP_DISPLAY_MODE=", StringComparison.Ordinal)),
            "Selecting the inherited display mode should clear the launcher override for Alt+Enter persistence.");
        Check(File.ReadAllText(style) == savedMode, "Selecting the inherited display mode changed the saved game setting.");

        const string alias = "DARNER_DISPLAY_MODE";
        string originalAlias = Environment.GetEnvironmentVariable(alias);
        try
        {
            Environment.SetEnvironmentVariable(alias, " WINDOWED ");
            using (var dialog = open())
            {
                var mode = Descendants(dialog).OfType<ComboBox>().Single(item => item.Name == "LARP_DISPLAY_MODE");
                Check(OptionValue(mode.SelectedItem) == "" && mode.SelectedItem.ToString().EndsWith("\u7a97\u53e3\uff09"),
                    "A valid legacy windowed mode did not take precedence over the game's saved borderless mode.");
                mode.SelectedItem = mode.Items.Cast<object>().Single(item => OptionValue(item) == "borderless");
                Click(ButtonOn(dialog, "StartupOptionsSave"));
            }
            using (var dialog = open())
            {
                var mode = Descendants(dialog).OfType<ComboBox>().Single(item => item.Name == "LARP_DISPLAY_MODE");
                Check(OptionValue(mode.SelectedItem) == "borderless", "The explicit launcher mode should win over the legacy alias.");
                mode.SelectedItem = mode.Items.Cast<object>().Single(item => OptionValue(item) == "");
                Click(ButtonOn(dialog, "StartupOptionsSave"));
            }
            foreach (string value in new[] { null, "", "unknown" })
            {
                Environment.SetEnvironmentVariable(alias, value);
                using (var dialog = open())
                {
                    var mode = Descendants(dialog).OfType<ComboBox>().Single(item => item.Name == "LARP_DISPLAY_MODE");
                    Check(OptionValue(mode.SelectedItem) == "" && mode.SelectedItem.ToString().EndsWith("\u65e0\u8fb9\u6846\u5168\u5c4f\uff09"),
                        "An absent, empty, or unknown legacy alias hid the game's saved mode.");
                }
            }
            Check(File.ReadAllText(style) == savedMode, "The display override checks changed the game's saved mode.");
        }
        finally { Environment.SetEnvironmentVariable(alias, originalAlias); }
    }

    [STAThread]
    private static int Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        var exe = Assembly.LoadFile(args[0]);
        launcher = exe.GetType("Launcher", true);
        var runtime = exe.GetType("StandaloneRuntime", true);
        Func<string, bool> bundled = name =>
            (bool)runtime.GetField("HasBundled" + name, BindingFlags.Static | BindingFlags.NonPublic).GetValue(null);
        bool hasTrainer = bundled("Trainer");
        bool hasRadio = bundled("Radio");
        bool hasStreamline = bundled("Streamline");
        bool hasXeFG = bundled("XeFG");
        string output = args[1];
        string home = Path.Combine(args[2], "launcher-profile");
        CheckBackendOptions(exe, Path.Combine(home, "startup-options"), hasStreamline, hasXeFG);
        CheckResolutionOptions(exe, Path.Combine(home, "resolution-options"));
        string[] titles = (string[])launcher.GetField("Titles", BindingFlags.Static | BindingFlags.NonPublic).GetValue(null);
        int help = Array.IndexOf(titles, "\u4f7f\u7528\u8bf4\u660e");
        int mods = Array.IndexOf(titles, "\u6a21\u7ec4\u7ba1\u7406");
        int radio = Array.IndexOf(titles, "\u7535\u53f0\u8bbe\u7f6e");
        if (help < 0 || mods < 0 || radio < 0) throw new Exception("Help, mod or radio page missing.");
        foreach (var size in new[] { new Size(815, 568), new Size(1020, 710) })
        {
            using (Form form = MakeForm(home))
            {
                form.ShowInTaskbar = false;
                bool enlarged = size.Width == 1020;
                if (enlarged)
                {
                    // Exercise larger bounds and fonts without changing desktop DPI.
                    var fonts = Descendants(form).Concat(new Control[] { form })
                        .ToDictionary(control => control, control => control.Font);
                    form.AutoScaleMode = AutoScaleMode.None;
                    form.Scale(new SizeF(1.25f, 1.25f));
                    foreach (var entry in fonts)
                        entry.Key.Font = new Font(entry.Value.FontFamily, entry.Value.SizeInPoints * 1.25f, entry.Value.Style);
                }
                form.ClientSize = size;
                Check(form.ClientSize == size, "Wrong client size: " + form.ClientSize);
                var pages = Field<Panel[]>(form, "pages");
                for (int page = 0; page < pages.Length; page++)
                {
                    var boxes = Descendants(pages[page]).OfType<CheckBox>().ToArray();
                    int trainers = boxes.Count(box => box.Name == "BundledTrainer" || box.Name == "ManageBundledTrainer" ||
                        box.Text.Contains("\u4fee\u6539\u5668"));
                    int radios = boxes.Count(box => box.Name == "ManageBundledRadio" || box.Name == "RadioEnabled" ||
                        box.Text.Contains("\u7535\u53f0"));
                    Check(trainers == (page == mods && hasTrainer ? 1 : 0) && radios == (page == mods && hasRadio ? 1 : 0),
                        titles[page] + " has " + trainers + " trainer and " + radios + " radio switches.");
                }

                Select(form, help);
                CheckUsageHelp(pages[help], hasXeFG, hasStreamline);
                Capture(form, output, enlarged ? "usage-help-125pct" : "usage-help");

                Select(form, mods);
                foreach (string id in ModButtons) Fits(form, ButtonOn(pages[mods], id));
                foreach (var box in Descendants(pages[mods]).OfType<CheckBox>()) Fits(form, box);
                foreach (var button in Descendants(pages[mods]).OfType<Button>().Where(b => b.Name == "ManageRadio"))
                    Fits(form, button);
                Capture(form, output, enlarged ? "mod-manager-125pct" : "mod-manager");

                var trainer = Descendants(pages[mods]).OfType<CheckBox>().FirstOrDefault(box => box.Name == "BundledTrainer");
                var enableRadio = Descendants(pages[mods]).OfType<CheckBox>().FirstOrDefault(box => box.Name == "ManageBundledRadio");
                if (trainer != null && enableRadio != null)
                {
                    bool turnOn = size.Width == 815;
                    trainer.Checked = turnOn;
                    enableRadio.Checked = turnOn;
                    using (var restored = MakeForm(home))
                    {
                        Select(restored, mods);
                        var restoredBoxes = Descendants(Field<Panel[]>(restored, "pages")[mods]).OfType<CheckBox>().ToArray();
                        Check(restoredBoxes.Single(box => box.Name == "BundledTrainer").Checked == turnOn &&
                              restoredBoxes.Single(box => box.Name == "ManageBundledRadio").Checked == turnOn,
                              "Trainer or radio switch did not persist across launcher instances.");
                    }
                }

                Select(form, radio);
                foreach (string id in RadioButtons) Fits(form, ButtonOn(pages[radio], id));
                CheckRadioSettings(form, pages[radio], hasRadio);
                Capture(form, output, enlarged ? "radio-settings-125pct" : "radio-settings");
            }
        }
        foreach (string failure in Failures) Console.Error.WriteLine(failure);
        Console.WriteLine(Failures.Count == 0 ? "PASS both window sizes, help content and scrolling, bundled mod controls, backend and resolution option persistence" :
            "FAIL " + Failures.Count + " layout or persistence checks");
        return Failures.Count == 0 ? 0 : 1;
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $runner = Join-Path $scratch 'Probe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /langversion:5 /platform:x64 /reference:System.Windows.Forms.dll /reference:System.Drawing.dll "/out:$runner" $source
    if ($LASTEXITCODE) { throw 'Launcher layout probe compilation failed.' }
    & $runner $artifact $output $scratch
    if ($LASTEXITCODE) { throw 'Launcher layout regression failed.' }
} finally {
    $resolved = (Resolve-Path -LiteralPath $scratch).ProviderPath
    if ($resolved -cne $scratch -or !$resolved.StartsWith((Join-Path $root 'LarpLayoutTest-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Unexpected layout test cleanup path.'
    }
    [IO.Directory]::Delete($resolved, $true)
}
