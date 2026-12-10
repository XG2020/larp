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

    private static void CheckRadioSettings(Form form, Control page)
    {
        var choose = ButtonOn(page, "ChooseRadioMusic");
        var reload = ButtonOn(page, "ReloadRadio");
        var save = ButtonOn(page, "SaveRadio");
        var caption = Descendants(page).OfType<Label>().FirstOrDefault(item => item.Name == "RadioMusicFolderCaption");
        var header = Descendants(page).OfType<Label>().FirstOrDefault(item => item.Name == "RadioSelectedMusicFolder");
        Check(choose != null && choose.Text == "\u9009\u62e9\u6587\u4ef6\u5939", "Incorrect song folder button caption.");
        Check(caption != null && caption.Text == "\u5f53\u524d\u6b4c\u66f2\u6587\u4ef6\u5939", "Missing current song folder caption.");
        Check(header != null, "Missing current song folder in radio header.");
        Check(reload != null && reload.Enabled, "Radio reload was disabled in the bundled edition.");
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

    [STAThread]
    private static int Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        var exe = Assembly.LoadFile(args[0]);
        launcher = exe.GetType("Launcher", true);
        string output = args[1];
        string home = Path.Combine(args[2], "launcher-profile");
        string[] titles = (string[])launcher.GetField("Titles", BindingFlags.Static | BindingFlags.NonPublic).GetValue(null);
        int mods = Array.IndexOf(titles, "\u6a21\u7ec4\u7ba1\u7406");
        int radio = Array.IndexOf(titles, "\u7535\u53f0\u8bbe\u7f6e");
        if (mods < 0 || radio < 0) throw new Exception("Mod or radio page missing.");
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
                    Check(trainers == (page == mods ? 1 : 0) && radios == (page == mods ? 1 : 0),
                        titles[page] + " has " + trainers + " trainer and " + radios + " radio switches.");
                }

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
                CheckRadioSettings(form, pages[radio]);
                Capture(form, output, enlarged ? "radio-settings-125pct" : "radio-settings");
            }
        }
        foreach (string failure in Failures) Console.Error.WriteLine(failure);
        Console.WriteLine(Failures.Count == 0 ? "PASS both window sizes, unique mod switches, persistence and current radio folder" :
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
