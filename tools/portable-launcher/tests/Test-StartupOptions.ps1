[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LauncherExe,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$artifact = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath
$output = [IO.Directory]::CreateDirectory($OutputDirectory).FullName
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = [IO.Directory]::CreateDirectory((Join-Path $tempRoot ('LarpStartupOptionsTest-' + [Guid]::NewGuid().ToString('N')))).FullName
try {
    $source = Join-Path $work 'Probe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows.Forms;

internal static class Probe {
    private const BindingFlags Hidden = BindingFlags.Instance | BindingFlags.NonPublic;
    private const BindingFlags Static = BindingFlags.Static | BindingFlags.NonPublic;
    private static int checks;
    private static void Check(bool passed, string label) { checks++; if (!passed) throw new Exception(label); }
    private static IEnumerable<Control> All(Control root) {
        foreach (Control child in root.Controls) { yield return child; foreach (Control nested in All(child)) yield return nested; }
    }
    private static string Value(object choice) { return (string)choice.GetType().GetField("Value", Hidden).GetValue(choice); }
    private static ComboBox Field(Form form, string name) { return All(form).OfType<ComboBox>().Single(control => control.Name == name); }
    private static void Select(ComboBox field, string value) { field.SelectedItem = field.Items.Cast<object>().Single(choice => Value(choice) == value); }
    private static void Capture(Form form, string path) {
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height)) {
            form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size)); bitmap.Save(path, ImageFormat.Png);
        }
    }
    [STAThread] private static int Main(string[] args) {
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
        var assembly = Assembly.LoadFile(args[0]);
        var valuesType = assembly.GetType("StartupOptionValues", true);
        var formType = assembly.GetType("StartupOptionsDialog+StartupOptionsForm", true);
        var helpType = assembly.GetType("LaunchOptionHelp", true);
        string profile = Path.Combine(args[2], "profile"), game = Path.Combine(args[2], "game");
        Directory.CreateDirectory(profile); Directory.CreateDirectory(game);
        File.WriteAllText(Path.Combine(game, "MicrosoftGame.config"), "<Game><TitleId>11223344</TitleId></Game>");
        string title = Path.Combine(profile, "data", "11223344"); Directory.CreateDirectory(title);
        string settings = Path.Combine(title, "settings.ini"), menu = Path.Combine(title, "menu_style.ini");
        string bindings = Path.Combine(profile, "bindings.ini"), controls = Path.Combine(profile, "controls.ini");
        Func<object> read = () => Activator.CreateInstance(valuesType, Hidden, null, new object[] { profile, game }, null);
        Func<object, string, string> inherited = (data, key) => (string)valuesType.GetMethod("Inherited", Hidden).Invoke(data, new object[] { key });
        Func<string, string> budget = value => (string)valuesType.GetMethod("Budget", Static).Invoke(null, new object[] { value });
        File.WriteAllText(settings, "hdr=on\ndepth_of_field=0\nvignette=default\naim_vignette=off\ndark_edges=1.0\nheat_haze=on\n");
        var values = read();
        File.WriteAllText(menu, "ds_triggers=0\n");
        Check(inherited(read(), "LARP_DS_TRIGGERS") == "0", "F10 disabled triggers remain disabled in the launcher");
        File.WriteAllText(menu, "ds_triggers=1\n");
        Check(inherited(read(), "LARP_DS_TRIGGERS") == "1", "F10 enabled triggers remain enabled in the launcher");
        File.WriteAllText(menu, "");
        Check(inherited(read(), "LARP_DS_TRIGGERS") == "1", "Unconfigured triggers show the native automatic default");
        foreach (var expected in new[] {
            new[] { "LARP_HDR", "1" }, new[] { "LARP_DEPTH_OF_FIELD", "0" }, new[] { "LARP_VIGNETTE", "1" },
            new[] { "LARP_AIM_VIGNETTE", "0" }, new[] { "LARP_DARK_EDGES", "1" }, new[] { "LARP_HEAT_HAZE", "1" }
        }) Check(inherited(values, expected[0]) == expected[1], "Saved effect/HDR inheritance: " + expected[0]);
        string displayAlias = Environment.GetEnvironmentVariable("DARNER_DISPLAY_MODE");
        try {
            Environment.SetEnvironmentVariable("DARNER_DISPLAY_MODE", null);
            File.WriteAllText(settings, "display_mode=windowed\n"); File.WriteAllText(menu, "display_mode=borderless\n");
            Check(inherited(read(), "LARP_DISPLAY_MODE") == "windowed", "Saved Alt+Enter mode precedes old menu style");
            File.WriteAllText(settings, "display_mode=borderless\n");
            Check(inherited(read(), "LARP_DISPLAY_MODE") == "borderless", "Saved borderless mode inherited");
            File.WriteAllText(settings, "display_mode=0.0\n");
            Check(inherited(read(), "LARP_DISPLAY_MODE") == "windowed", "Saved numeric mode matches native settings parser");
            File.WriteAllText(settings, "display_mode=borderless\n");
            Environment.SetEnvironmentVariable("DARNER_DISPLAY_MODE", " window ");
            Check(inherited(read(), "LARP_DISPLAY_MODE") == "windowed", "Valid startup alias precedes saved mode");
            Environment.SetEnvironmentVariable("DARNER_DISPLAY_MODE", null);
            File.WriteAllText(settings, ""); File.WriteAllText(menu, "");
            Check(inherited(read(), "LARP_DISPLAY_MODE") == "borderless", "Native default remains borderless");
        } finally { Environment.SetEnvironmentVariable("DARNER_DISPLAY_MODE", displayAlias); }
        foreach (string size in new[] { "1280x800", "1680x1050", "1920x1200", "2560x1600", "3840x2400" }) {
            File.WriteAllText(settings, "resolution=" + size + " ; F10\n");
            Check(inherited(read(), "LARP_RESOLUTION") == size, "16:10 inheritance " + size);
        }
        File.WriteAllText(bindings, "Prompts=playstation\n"); File.WriteAllText(menu, "prompts=auto\nperf_overlay=mini\nfg_backend=ngx ; old\nstream_budget=3000\ncard_budget=6144\n");
        File.WriteAllText(Path.Combine(profile, "options.ini"), "stream_budget=4000\n");
        values = read();
        Check(inherited(values, "LARP_PROMPTS") == "playstation", "Bindings prompt overrides menu auto");
        Check(inherited(values, "LARP_PERF_OVERLAY") == "mini", "Miniature inherited as miniature");
        Check(inherited(values, "LARP_FG_BACKEND") == "streamline", "Menu NGX migrates to Streamline");
        Check(inherited(values, "LARP_STREAM_BUDGET") == "4000", "Main streaming budget precedes F10 budget");
        Check(inherited(values, "LARP_CARD_BUDGET") == "6144", "F10 card budget inherited");
        File.WriteAllText(menu, "prompts=keys\n"); Check(inherited(read(), "LARP_PROMPTS") == "keys", "Explicit menu prompt precedes bindings");
        File.WriteAllText(menu, ""); File.Delete(bindings); File.WriteAllText(controls, "prompts=keys\n");
        Check(inherited(read(), "LARP_PROMPTS") == "keys", "Legacy prompt choice inherited");
        File.WriteAllText(bindings, "MoveRight=Y\n");
        Check(inherited(read(), "LARP_PROMPTS") == "auto", "Native default prompt style remains authoritative");
        File.Delete(bindings);
        File.WriteAllText(controls, ""); Check(inherited(read(), "LARP_PROMPTS") == "auto", "Original prompt default remains auto");
        var saveDriving = valuesType.GetMethod("SaveKeyboardDriving", Static);
        File.WriteAllText(bindings, "# native remaps\nMoveRight=Y ; custom steering\nKeyboardDriving=0 ; driving note\nPrompts=keys\n");
        File.WriteAllText(controls, "profile=classic\nkeyboard_driving=1\nreload=RCtrl ; custom key\n");
        Check(inherited(read(), "LARP_KEYBOARD_DRIVING") == "0", "Native driving choice precedes legacy controls");
        File.WriteAllText(bindings, "MoveRight=Y\n"); File.WriteAllText(controls, "keyboard_driving=0\n");
        Check(inherited(read(), "LARP_KEYBOARD_DRIVING") == "1", "Native driving default precedes stale legacy settings");
        File.WriteAllText(bindings, "# native remaps\nMoveRight=Y ; custom steering\nKeyboardDriving=0 ; driving note\nPrompts=keys\n");
        File.WriteAllText(controls, "profile=classic\nkeyboard_driving=1\nreload=RCtrl ; custom key\n");
        saveDriving.Invoke(null, new object[] { profile, "1" });
        Check(inherited(read(), "LARP_KEYBOARD_DRIVING") == "1", "Driving Save updates the file actually loaded");
        Check(File.ReadAllText(bindings).Contains("MoveRight=Y ; custom steering") && File.ReadAllText(bindings).Contains("; driving note") && File.ReadAllText(bindings).Contains("Prompts=keys"), "Driving Save preserves native remaps and comments");
        Check(File.ReadAllText(controls).Contains("keyboard_driving=1") && File.ReadAllText(controls).Contains("reload=RCtrl ; custom key"), "Driving Save also preserves the legacy profile");
        File.Delete(bindings); saveDriving.Invoke(null, new object[] { profile, "0" });
        Check(!File.Exists(bindings) && File.ReadAllText(controls).Contains("keyboard_driving=0"), "Legacy-only Save never creates native bindings");
        Check(inherited(read(), "LARP_KEYBOARD_DRIVING") == "0", "Legacy-only driving choice inherited");
        foreach (string invalid in new[] { "0", "-1", "1048577", "18446744073709551615", "default" }) Check(budget(invalid) == null, "Budget bound " + invalid);
        Check(budget(" 1048576 ") == "1048576", "Budget maximum and whitespace");
        File.WriteAllText(settings, "resolution=2560x1600\nhdr=1\ndepth_of_field=0\n");
        File.WriteAllText(menu, "perf_overlay=mini\nfg_backend=fsr\ncard_budget=6144\n");
        string startup = Path.Combine(profile, "startup-options.ini");
        File.WriteAllText(startup, "# keep original comment\nLARP_HDR=1\nLARP_CARD_BUDGET=6500\n");
        using (var form = (Form)Activator.CreateInstance(formType, Hidden, null, new object[] { profile, game }, null)) {
            form.ShowInTaskbar = false;
            typeof(Control).GetMethod("CreateControl", Hidden, null, new[] { typeof(bool) }, null).Invoke(form, new object[] { true });
            form.PerformLayout(); foreach (Control control in All(form)) control.PerformLayout();
            Check(!All(form).OfType<ComboBox>().SelectMany(field => field.Items.Cast<object>()).Any(choice =>
                choice.ToString().Contains("沿用游戏") || choice.ToString().Contains("沿用 F10") || choice.ToString().Contains("游戏主机预设")),
                "Launcher choices use current values or automatic labels without inheritance wording");
            Check(Field(form, "LARP_RESOLUTION").Items.Cast<object>().Any(choice => Value(choice) == "2560x1600"), "Advanced 16:10 choices exist");
            Check(Value(Field(form, "LARP_PERF_OVERLAY").SelectedItem) == "mini", "Mini selected from F10");
            Check(Value(Field(form, "LARP_FG_BACKEND").SelectedItem) == "fsr", "FG backend selected from F10");
            Check(Field(form, "LARP_CARD_BUDGET").SelectedItem.ToString().Contains("6500 MB"), "Valid custom budget remains usable");
            foreach (string key in new[] { "LARP_DEPTH_OF_FIELD", "LARP_VIGNETTE", "LARP_AIM_VIGNETTE", "LARP_DARK_EDGES", "LARP_HEAT_HAZE", "LARP_STREAM_BUDGET", "LARP_CARD_BUDGET", "LARP_PERF_OVERLAY", "LARP_KEYBOARD_DRIVING" }) {
                var field = Field(form, key); Check(field.Enabled, "Advanced choice enabled: " + key);
                var help = helpType.GetMethod("For", Static).Invoke(null, new object[] { key });
                formType.GetMethod("ShowGuide", Hidden).Invoke(form, new[] { help }); form.PerformLayout();
                var guide = All(form).OfType<Label>().Single(control => control.Name == "StartupOptionGuideText");
                Check(guide.ClientSize.Height >= guide.GetPreferredSize(new Size(guide.ClientSize.Width, 0)).Height, "Guide fits: " + key);
            }
            Capture(form, Path.Combine(args[1], "advanced-top.png"));
            var scroll = All(form).OfType<Panel>().Single(panel => panel.AutoScroll);
            var last = Field(form, "LARP_MFG_UNLOCKER"); scroll.AutoScrollPosition = new Point(0, scroll.DisplayRectangle.Height);
            Check(scroll.ClientRectangle.Contains(scroll.RectangleToClient(last.RectangleToScreen(last.ClientRectangle))), "All advanced options remain reachable by scrolling");
            Capture(form, Path.Combine(args[1], "advanced-bottom.png"));
            Select(Field(form, "LARP_PERF_OVERLAY"), "1"); Select(Field(form, "LARP_DEPTH_OF_FIELD"), "1"); Select(Field(form, "LARP_CARD_BUDGET"), "8192"); Select(Field(form, "LARP_KEYBOARD_DRIVING"), "1");
            var save = All(form).OfType<Button>().Single(button => button.Name == "StartupOptionsSave");
            typeof(Button).GetMethod("OnClick", Hidden).Invoke(save, new object[] { EventArgs.Empty });
            Check(form.DialogResult == DialogResult.OK, "Advanced Save succeeds");
        }
        var overrides = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { startup });
        string extendedPath = Path.Combine(profile, "startup-extra.ini");
        var extended = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { extendedPath });
        Check(overrides["LARP_PERF_OVERLAY"] == "1" && extended["LARP_DEPTH_OF_FIELD"] == "1" && extended["LARP_CARD_BUDGET"] == "8192", "Actual saved startup values");
        Check(!overrides.ContainsKey("LARP_DEPTH_OF_FIELD") && !overrides.ContainsKey("LARP_CARD_BUDGET"), "New options cannot break the 1.1.19 startup file");
        Check(overrides["LARP_HDR"] == "1" && File.ReadAllText(startup).Contains("# keep original comment"), "Other overrides and comments preserved");
        Check(!overrides.ContainsKey("LARP_KEYBOARD_DRIVING") && inherited(read(), "LARP_KEYBOARD_DRIVING") == "1", "Driving UI saves real controls without a fake environment override");
        string oldStartup = File.ReadAllText(startup);
        using (var form = (Form)Activator.CreateInstance(formType, Hidden, null, new object[] { profile, game }, null)) {
            Check(Field(form, "LARP_CARD_BUDGET").SelectedItem.ToString().Contains("8192"), "Reopened budget reads the extended file");
            Select(Field(form, "LARP_PERF_OVERLAY"), "mini"); Select(Field(form, "LARP_RESOLUTION"), "1920x1200");
            var save = All(form).OfType<Button>().Single(button => button.Name == "StartupOptionsSave");
            typeof(Button).GetMethod("OnClick", Hidden).Invoke(save, new object[] { EventArgs.Empty });
            Check(form.DialogResult == DialogResult.OK, "Extended display Save succeeds");
        }
        extended = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { extendedPath });
        Check(extended["LARP_PERF_OVERLAY"] == "mini" && extended["LARP_RESOLUTION"] == "1920x1200", "Mini and 16:10 use the extended file");
        Check(File.ReadAllText(startup) == oldStartup, "New display values preserve the exact 1.1.19 startup file");
        using (var form = (Form)Activator.CreateInstance(formType, Hidden, null, new object[] { profile, game }, null)) {
            Check(Value(Field(form, "LARP_PERF_OVERLAY").SelectedItem) == "mini" && Value(Field(form, "LARP_RESOLUTION").SelectedItem) == "1920x1200", "Reopened extended display choices match");
            Select(Field(form, "LARP_PERF_OVERLAY"), "1"); Select(Field(form, "LARP_RESOLUTION"), "1920x1080");
            var save = All(form).OfType<Button>().Single(button => button.Name == "StartupOptionsSave");
            typeof(Button).GetMethod("OnClick", Hidden).Invoke(save, new object[] { EventArgs.Empty });
            Check(form.DialogResult == DialogResult.OK, "Legacy-compatible display Save succeeds");
        }
        extended = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { extendedPath });
        overrides = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { startup });
        Check(!extended.ContainsKey("LARP_PERF_OVERLAY") && !extended.ContainsKey("LARP_RESOLUTION"), "Compatible selections clear stale extended display overrides");
        Check(overrides["LARP_PERF_OVERLAY"] == "1" && overrides["LARP_RESOLUTION"] == "1920x1080", "Compatible choices remain readable by 1.1.19");
        string uppercaseProfile = Path.Combine(args[2], "uppercase-profile"); Directory.CreateDirectory(uppercaseProfile);
        string uppercaseLegacy = Path.Combine(uppercaseProfile, "startup-options.ini");
        string uppercaseExtra = Path.Combine(uppercaseProfile, "startup-extra.ini");
        File.WriteAllText(uppercaseLegacy, "# preserve\nLARP_PERF_OVERLAY=MINI\nLARP_RESOLUTION=1920X1200\n");
        using (var form = (Form)Activator.CreateInstance(formType, Hidden, null, new object[] { uppercaseProfile, game }, null)) {
            Check(Value(Field(form, "LARP_PERF_OVERLAY").SelectedItem).Equals("mini", StringComparison.OrdinalIgnoreCase), "Uppercase mini is recognized");
            Check(Value(Field(form, "LARP_RESOLUTION").SelectedItem).Equals("1920x1200", StringComparison.OrdinalIgnoreCase), "Uppercase 16:10 is recognized");
            var save = All(form).OfType<Button>().Single(button => button.Name == "StartupOptionsSave");
            typeof(Button).GetMethod("OnClick", Hidden).Invoke(save, new object[] { EventArgs.Empty });
            Check(form.DialogResult == DialogResult.OK, "Uppercase migration Save succeeds");
        }
        var migrated = (Dictionary<string,string>)valuesType.GetMethod("ReadOverrides", Static).Invoke(null, new object[] { uppercaseExtra });
        Check(migrated["LARP_PERF_OVERLAY"] == "MINI" && migrated["LARP_RESOLUTION"] == "1920X1200", "Uppercase migration preserves both original values");
        Check(File.ReadAllText(uppercaseLegacy).Trim() == "# preserve", "Only successfully migrated uppercase entries are removed");
        Console.WriteLine("PASS " + checks + " advanced inheritance, choices, bounds, save and scrolling checks"); return 0;
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $runner = Join-Path $work 'Probe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /langversion:5 /codepage:65001 /platform:x64 /reference:System.Windows.Forms.dll /reference:System.Drawing.dll "/out:$runner" $source
    if ($LASTEXITCODE) { throw 'Advanced startup probe compilation failed.' }
    & $runner $artifact $output $work
    if ($LASTEXITCODE) { throw 'Advanced startup regression failed.' }
} finally {
    $resolved = (Resolve-Path -LiteralPath $work).ProviderPath
    if ($resolved -cne $work -or !$resolved.StartsWith((Join-Path $tempRoot 'LarpStartupOptionsTest-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Unexpected startup test cleanup path.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
