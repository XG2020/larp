using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

internal static class LauncherProgram
{
    [STAThread]
    private static void Main()
    {
        using (var instance = LauncherSingleInstance.Enter())
        {
            if (!instance.IsPrimary) return;
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var launcher = new Launcher())
            {
                instance.Attach(launcher, launcher.RestoreWindow);
                Application.Run(launcher);
            }
        }
    }
}

internal sealed partial class Launcher : NavyWindow
{
    private const string GameExecutable = "game_scarlett_master.exe";
    private const string ProjectUrl = "https://github.com/XG2020/larp";
    private const string FontFamilyName = "Microsoft YaHei UI";
    private static readonly Color Canvas = Color.FromArgb(242, 246, 251);
    private static readonly Color Ink = Color.FromArgb(22, 33, 54);
    private static readonly Color Muted = Color.FromArgb(70, 89, 112);
    private static readonly Color Sidebar = Color.FromArgb(23, 35, 57);
    private static readonly Color NavText = Color.FromArgb(217, 230, 247);
    private static readonly Color Highlight = Color.FromArgb(37, 83, 190);
    private static readonly Color Pale = Color.FromArgb(231, 239, 252);
    private static readonly Color HelpBorder = Color.FromArgb(216, 226, 239);
    private const int HelpHeadingHeight = 30;
    private const int HelpRowHeight = 48;
    private static readonly int[] ShaderHeapSizes = { 0, 1024, 2048 };
    private const int ExtensionsPage = 3;
    private const int RadioPage = 4;
    private const int SavesPage = 5;
    private static readonly string[] Titles = { "启动游戏", "启动器设置", "使用说明", "模组管理", "电台设置", "存档管理" };
    private static readonly string[] Subtitles = {
        "选择游戏目录、着色器堆和主机模式。",
        "管理存档与配置所在的目录、开场动画和窗口行为。",
        "启动器各项设置及游戏内快捷键。",
        "管理内置组件和其他扩展模组。",
        "选择本地曲库和游戏内显示的电台名称。",
        "查看此数据目录中的游戏存档，并导出或恢复完整备份。"
    };

    private readonly string launcherHome;
    private readonly string defaultStateDirectory;
    private readonly LauncherPreferences preferences;
    private readonly LauncherModLibrary modLibrary;
    private readonly Icon executableIcon;
    private string stateDirectory;

    private readonly Panel[] pages = new Panel[Titles.Length];
    private readonly Button[] navButtons = new Button[Titles.Length];
    private readonly ToolTip tips = new ToolTip();
    private Label pageTitle;
    private Label pageSubtitle;
    private Label status;
    private Label currentData;
    private Label closeStatus;
    private TextBox gameFolder;
    private TextBox customDataFolder;
    private CheckBox intro;
    private ComboBox shaderHeapDropdown;
    private Control shaderHeapGuide;
    private ComboBox frameRateDropdown;
    private TextBox streamBudgetField;
    private string optionsDirectory;
    private Button seriesS;
    private Button seriesX;
    private NotifyIcon tray;
    private ContextMenuStrip trayMenu;
    private int activePage;
    private bool launching;
    private bool explicitExit;

    internal Launcher()
        : this(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LarpLauncher"),
               Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "larp", "mods"))
    {
    }

    internal Launcher(string home) : this(home, Path.Combine(home, "larp-user", "mods"))
    {
    }

    internal Launcher(string home, string modsDirectory) : base(true, true)
    {
        launcherHome = home;
        defaultStateDirectory = Path.Combine(launcherHome, "profile");
        preferences = new LauncherPreferences(launcherHome);
        modLibrary = new LauncherModLibrary(modsDirectory);
        try { stateDirectory = ResolveStateDirectory(preferences.DataDirectory); }
        catch (Exception error)
        {
            if (!(error is IOException) && !(error is ArgumentException) && !(error is NotSupportedException)) throw;
            stateDirectory = defaultStateDirectory;
        }

        Text = LauncherBranding.Title;
        executableIcon = ReadExecutableIcon();
        Icon = executableIcon ?? SystemIcons.Application;
        StartPosition = FormStartPosition.CenterScreen;
        Font = new Font(FontFamilyName, 9.5F);
        AutoScaleMode = AutoScaleMode.Font;
        SetContentSize(new Size(878, 555), new Size(815, 526));
        ForeColor = Ink;

        BuildLayout();
        BuildChrome(tips);
        BuildTray();
        gameFolder.Text = FirstGameDirectory(stateDirectory, preferences.GameDirectory);
        RefreshSettings();
        SelectPage(0);
        SetStatus(String.IsNullOrEmpty(gameFolder.Text) ? "请选择游戏目录后启动。" : "就绪");
    }

    private static Icon ReadExecutableIcon()
    {
        try { return System.Drawing.Icon.ExtractAssociatedIcon(typeof(Launcher).Assembly.Location); }
        catch (ArgumentException) { return null; }
        catch (IOException) { return null; }
        catch (System.Runtime.InteropServices.ExternalException) { return null; }
    }

    private void BuildLayout()
    {
        var frame = Grid(2);
        frame.BackColor = Canvas;
        frame.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 164));
        frame.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        frame.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        Controls.Add(frame);

        var menu = Grid(1, 46, 24, 24, 44, 44, 44, 44, 44, 44);
        menu.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        menu.RowStyles.Add(new RowStyle(SizeType.Absolute, 37));
        menu.Padding = new Padding(16, 25, 16, 18);
        menu.BackColor = Sidebar;
        var brand = LabelText(LauncherBranding.Brand, 28, FontStyle.Bold);
        brand.ForeColor = Color.White;
        menu.Controls.Add(brand, 0, 0);
        var version = LabelText(LauncherBranding.Version, 10);
        version.ForeColor = NavText;
        menu.Controls.Add(version, 0, 1);
        string[] nav = { "启动", "设置", "使用说明", "模组管理", "电台设置", "存档管理" };
        int[] navOrder = { 0, 1, SavesPage, ExtensionsPage, RadioPage, 2 };
        for (int index = 0; index < nav.Length; index++)
        {
            int page = navOrder[index];
            Button button = LauncherButtons.Create(nav[page], Sidebar, NavText);
            button.Margin = new Padding(0, 0, 0, 5);
            button.Padding = new Padding(10, 0, 0, 0);
            button.TextAlign = ContentAlignment.MiddleLeft;
            button.Click += delegate { SelectPage(page); };
            navButtons[page] = button;
            menu.Controls.Add(button, 0, index + 3);
        }
        Button logs = LauncherButtons.Create("打开日志", Color.FromArgb(37, 54, 80), NavText);
        logs.Click += delegate { OpenLogs(); };
        menu.Controls.Add(logs, 0, nav.Length + 4);
        frame.Controls.Add(menu, 0, 0);

        var main = Grid(1, 44, 29);
        main.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        main.RowStyles.Add(new RowStyle(SizeType.Absolute, 30));
        main.Padding = new Padding(28, 17, 28, 10);
        pageTitle = LabelText("", 24, FontStyle.Bold);
        pageSubtitle = LabelText("", 10);
        pageSubtitle.ForeColor = Muted;
        main.Controls.Add(pageTitle, 0, 0);
        main.Controls.Add(pageSubtitle, 0, 1);

        var stage = new Panel { Dock = DockStyle.Fill, Margin = new Padding(0, 11, 0, 0) };
        pages[0] = HostPage(BuildHome());
        pages[1] = HostPage(BuildSettings());
        pages[2] = HostPage(BuildHelp());
        pages[ExtensionsPage] = HostPage(BuildExtensions());
        pages[RadioPage] = HostPage(BuildRadioSettings());
        pages[SavesPage] = HostPage(BuildSaveManagement());
        foreach (Panel panel in pages) stage.Controls.Add(panel);
        main.Controls.Add(stage, 0, 2);

        status = LabelText("", 9);
        status.ForeColor = Muted;
        status.AutoEllipsis = true;
        main.Controls.Add(status, 0, 3);
        frame.Controls.Add(main, 1, 0);
    }

    private Control BuildHome()
    {
        var content = Grid(1, 92, 9, 82, 9, 156, 30);
        var folder = Card(25, 35);
        folder.Controls.Add(LabelText("游戏目录", 10, FontStyle.Bold), 0, 0);
        gameFolder = PathField();
        gameFolder.AccessibleName = "游戏目录";
        Button choose = LauncherButtons.Create("浏览…", Pale, Highlight);
        choose.Click += delegate { BrowseFolder(gameFolder, false, "选择包含游戏程序的目录。"); };
        folder.Controls.Add(FieldRow(gameFolder, choose), 0, 1);
        content.Controls.Add(folder, 0, 0);

        var heap = Card(32, 24);
        var heapRow = Grid(3);
        heapRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        heapRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 78));
        heapRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 164));
        heapRow.Controls.Add(LabelText("NVIDIA 着色器堆", 10, FontStyle.Bold), 0, 0);
        var heapHelp = new LinkLabel {
            Name = "ShaderHeapHelpLink", Text = "选档说明", AccessibleName = "NVIDIA 着色器堆选档说明",
            Dock = DockStyle.Fill, Margin = Padding.Empty, TextAlign = ContentAlignment.MiddleCenter,
            LinkColor = Highlight, ActiveLinkColor = Ink, LinkBehavior = LinkBehavior.HoverUnderline,
            TabStop = true
        };
        heapHelp.LinkClicked += delegate {
            SelectPage(2);
            pages[2].ScrollControlIntoView(shaderHeapGuide);
        };
        heapRow.Controls.Add(heapHelp, 1, 0);
        shaderHeapDropdown = new StyledComboBox() {
            Name = "ShaderHeap", AccessibleName = "NVIDIA 着色器堆",
            Dock = DockStyle.Fill, DropDownStyle = ComboBoxStyle.DropDownList, Margin = Padding.Empty
        };
        shaderHeapDropdown.Items.Add("驱动当前设置");
        foreach (int size in ShaderHeapSizes)
            if (size != 0) shaderHeapDropdown.Items.Add(size + " MiB");
        shaderHeapDropdown.SelectedIndex = Math.Max(0, Array.IndexOf(ShaderHeapSizes, preferences.ShaderHeapMiB));
        heapRow.Controls.Add(shaderHeapDropdown, 2, 0);
        heap.Controls.Add(heapRow, 0, 0);
        var heapHint = LabelText("", 9);
        heapHint.Name = "ShaderHeapHint";
        heapHint.ForeColor = Muted;
        Action showHeapHint = delegate {
            int size = ShaderHeapSizes[Math.Max(0, shaderHeapDropdown.SelectedIndex)];
            heapHint.Text = LaunchOptionHelp.ShaderHeapHint(size);
            shaderHeapDropdown.AccessibleDescription = heapHint.Text;
            tips.SetToolTip(shaderHeapDropdown, heapHint.Text);
        };
        shaderHeapDropdown.SelectedIndexChanged += delegate { showHeapHint(); };
        showHeapHint();
        heap.Controls.Add(heapHint, 0, 1);
        content.Controls.Add(heap, 0, 2);

        var modes = Grid(2);
        modes.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        modes.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
        modes.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
        Control preferred = MakeMode(true, out seriesS);
        Control fidelity = MakeMode(false, out seriesX);
        preferred.Margin = new Padding(0, 0, 7, 0);
        fidelity.Margin = new Padding(7, 0, 0, 0);
        modes.Controls.Add(preferred, 0, 0);
        modes.Controls.Add(fidelity, 1, 0);
        content.Controls.Add(modes, 0, 4);

        string keys = StandaloneRuntime.HasBundledTrainer ? "F4  修改器  ·  " : "";
        var shortcuts = LabelText(keys + "F9  性能面板  ·  F10  设置菜单  ·  Alt + Enter  无边框全屏", 9.5F);
        shortcuts.ForeColor = Muted;
        content.Controls.Add(shortcuts, 0, 5);
        return content;
    }

    private Control MakeMode(bool useSeriesS, out Button launch)
    {
        var card = Card(34, 43, 10, 43);
        var title = LabelText(useSeriesS ? "Xbox Series S" : "Xbox Series X", 15, FontStyle.Bold);
        var summary = LabelText(useSeriesS ? "较低画质，适合 8 GB 显存。" : "较高画质，帧率通常较低。", 10);
        summary.ForeColor = Muted;
        card.Controls.Add(title, 0, 0);
        card.Controls.Add(summary, 0, 1);
        launch = LauncherButtons.Create(useSeriesS ? "启动 Series S" : "启动 Series X", useSeriesS ? Highlight : Pale,
            useSeriesS ? Color.White : Highlight);
        launch.Font = new Font(FontFamilyName, 11F, FontStyle.Bold);
        launch.Click += async delegate { await LaunchAsync(useSeriesS); };
        card.Controls.Add(launch, 0, 3);
        return card;
    }

    private Control BuildSettings()
    {
        var content = Grid(1, 127, 8, 100, 8, 94, 8, 39);
        var data = Card(21, 32, 21, 27);
        data.Controls.Add(LabelText("数据目录", 11, FontStyle.Bold), 0, 0);
        customDataFolder = PathField();
        customDataFolder.AccessibleName = "自定义数据目录";
        Button choose = LauncherButtons.Create("浏览…", Pale, Highlight);
        choose.Click += delegate {
            BrowseFolder(customDataFolder, true, "选择存档、设置和日志所在的目录。");
            PreviewLaunchOptions();
        };
        customDataFolder.Validated += delegate { PreviewLaunchOptions(); };
        data.Controls.Add(FieldRow(customDataFolder, choose), 0, 1);
        var instruction = LabelText("留空使用默认目录。存档、设置、日志和缓存都保存在生效的目录下。", 9);
        instruction.ForeColor = Muted;
        data.Controls.Add(instruction, 0, 2);
        var current = Grid(2);
        current.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        current.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 113));
        currentData = LabelText("", 9);
        currentData.ForeColor = Muted;
        currentData.AutoEllipsis = true;
        Button open = LauncherButtons.Create("打开数据目录", Pale, Highlight);
        open.Margin = new Padding(8, 0, 0, 0);
        open.Click += delegate { OpenFolder(stateDirectory, "启动游戏后将在此保存数据。"); };
        current.Controls.Add(currentData, 0, 0);
        current.Controls.Add(open, 1, 0);
        data.Controls.Add(current, 0, 3);
        content.Controls.Add(data, 0, 0);

        var performance = Card(25, 51);
        performance.Controls.Add(LabelText("启动性能", 11, FontStyle.Bold), 0, 0);
        var limits = Grid(2);
        limits.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
        limits.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
        var frameRate = Grid(1, 20, 27);
        frameRate.Margin = new Padding(0, 0, 10, 0);
        frameRate.Controls.Add(LabelText("帧率上限（FPS）", 9), 0, 0);
        frameRateDropdown = new StyledComboBox(20) {
            AccessibleName = "帧率上限", Dock = DockStyle.Fill,
            DropDownStyle = ComboBoxStyle.DropDownList, Margin = Padding.Empty
        };
        frameRateDropdown.Items.AddRange(new object[] { "30", "40", "60" });
        frameRate.Controls.Add(frameRateDropdown, 0, 1);
        limits.Controls.Add(frameRate, 0, 0);

        var budget = Grid(1, 20, 27);
        budget.Margin = new Padding(10, 0, 0, 0);
        budget.Controls.Add(LabelText("纹理流送预算（MB 或 default）", 9), 0, 0);
        streamBudgetField = PathField();
        streamBudgetField.AccessibleName = "纹理流送预算";
        streamBudgetField.Margin = Padding.Empty;
        tips.SetToolTip(streamBudgetField, "填 default 由运行时和游戏设置决定，或填 1 至 9999999 MB。");
        budget.Controls.Add(streamBudgetField, 0, 1);
        limits.Controls.Add(budget, 1, 0);
        performance.Controls.Add(limits, 0, 1);
        content.Controls.Add(performance, 0, 2);

        var behavior = Card(27, 43);
        intro = new CheckBox {
            Text = "播放游戏开场动画", Dock = DockStyle.Fill, Margin = Padding.Empty,
            ForeColor = Ink
        };
        behavior.Controls.Add(intro, 0, 0);
        var closeRow = Grid(2);
        closeRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        closeRow.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        closeStatus = LabelText("", 10);
        closeRow.Controls.Add(closeStatus, 0, 0);
        Button resetClose = LauncherButtons.Create("恢复关闭时询问", Pale, Highlight, "RestoreClosePrompt");
        resetClose.AutoSize = true;
        resetClose.AutoSizeMode = AutoSizeMode.GrowAndShrink;
        resetClose.Margin = new Padding(12, 3, 0, 3);
        resetClose.Padding = new Padding(13, 0, 13, 0);
        resetClose.Click += delegate {
            if (preferences.CloseWindow == CloseAction.Ask)
                SetStatus("关闭窗口时会询问处理方式。");
            else
                SaveCloseAction(CloseAction.Ask);
        };
        closeRow.Controls.Add(resetClose, 1, 0);
        behavior.Controls.Add(closeRow, 0, 1);
        content.Controls.Add(behavior, 0, 4);

        var saveRow = Grid(4);
        saveRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 164));
        saveRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 126));
        saveRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        saveRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 132));
        Button advanced = LauncherButtons.Create("高级启动设置…", Pale, Highlight);
        advanced.Click += delegate {
            try { StartupOptionsDialog.ShowFor(this, stateDirectory, gameFolder.Text); }
            catch (Exception error) { ShowError("无法打开高级启动设置", error.Message); }
        };
        saveRow.Controls.Add(advanced, 0, 0);
        Button cache = LauncherButtons.Create("缓存管理…", Pale, Highlight, "ManageCaches");
        cache.Margin = new Padding(8, 0, 0, 0);
        cache.Click += delegate { ShowCacheManagement(); };
        saveRow.Controls.Add(cache, 1, 0);
        Button save = LauncherButtons.Create("保存设置", Highlight, Color.White);
        save.Click += delegate { SaveSettings(); };
        saveRow.Controls.Add(save, 3, 0);
        content.Controls.Add(saveRow, 0, 6);
        return content;
    }

    private Control BuildHelp()
    {
        var content = Grid(1);
        content.Padding = new Padding(0, 0, 8, 0);
        var keys = HelpSurface(3);
        keys.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        for (int column = 0; column < 3; column++)
            keys.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100F / 3));
        keys.Controls.Add(Shortcut("F9", "性能面板", 45), 0, 0);
        keys.Controls.Add(Shortcut("F10", "游戏设置", 45), 1, 0);
        keys.Controls.Add(Shortcut("Alt + Enter", "无边框全屏", 88), 2, 0);
        AddHelpBlock(content, keys, 62);

        if (StandaloneRuntime.HasBundledXeFG)
            AddHelpCard(content, "Intel XeFG（2×）", new[,] {
                { "启动器", "在「设置 → 高级启动设置… → NVIDIA 兼容性」中，将「帧生成后端」选为「Intel XeFG（2×）」，点「保存」。下次启动游戏时生效。" },
                { "启动时启用", "选择 Intel XeFG 后，下次启动游戏时启用固定 2×。更改后端或倍数需重启游戏；F10 可调整超分辨率。" },
                { "游戏内 F9", "按 F9 切到迷你或详细性能面板，查看 XeFG 输出帧率和 Intel SDK 报告的最近一次呈现帧数。" },
                { "读数", "2 帧表示含一帧插帧，1 帧表示只呈现基础帧。短横线（-）表示暂无 SDK 报告。" },
                { "回退与画面", "缺少画面数据或后端不可用时继续呈现基础帧。XeFG 使用 XeLL 降低延迟，HUD 随整张画面插值。" }
            }, 66).Name = "XeFGGuide";
        if (StandaloneRuntime.HasBundledStreamline)
            AddHelpCard(content, "NVIDIA 帧生成后端", new[,] {
                { "帧生成后端", "在「高级启动设置… → NVIDIA 兼容性」选择「NVIDIA Streamline」使用 DLSS-G。旧 NGX 选择会自动迁移为 Streamline；也可选择 AMD FSR。" },
                { "切换后端", "保存后重新启动游戏，再用 F10 调整「超分辨率」和「帧生成」。" }
            }, 66).Name = "StreamlineGuide";

        shaderHeapGuide = AddHelpCard(content, "NVIDIA 着色器堆", LaunchOptionHelp.ShaderHeapGuide, 66, 150);
        shaderHeapGuide.Name = "ShaderHeapGuide";

        AddHelpCard(content, "启动", new[,] {
            { "游戏目录", "点「浏览…」选择包含游戏程序的目录。" },
            { "主机模式", "优先考虑帧率可先选 Series S。需要更高画质时可试 Series X。" }
        });
        AddHelpCard(content, "设置", new[,] {
            { "帧率上限", "在「启动性能」选择 30、40 或 60 FPS。用 F9 查看基础帧率，选择能稳定达到的档位。" },
            { "纹理流送预算", "填 default 取消启动器的固定预算。手动预算过低时，贴图和模型可能无法完整加载。" },
            { "数据目录与日志", "点「保存设置」应用数据目录，运行日志可从左侧「打开日志」查看。" },
            { "缓存管理", "点「缓存管理…」查看或分别清理当前数据目录的着色器、管线缓存。清理后按需重新生成。" },
            { "高级启动设置", "在「设置」打开「高级启动设置…」。在窗口中选中某一项，便可看到它的说明。" },
            { "游戏内画面", "游戏内按 F10 调整「超分辨率」和「帧生成」。排查帧时间时可以先关闭帧生成。" }
        });
        AddHelpCard(content, "存档管理", new[,] {
            { "导出存档备份", "在左侧「存档管理」点「导出存档备份…」。备份包含当前数据目录中所选游戏的全部存档槽位。" },
            { "恢复备份", "点「恢复备份…」，选择启动器导出的整个备份目录。启动器会校验备份，并把原有存档保留为副本。" }
        }, 66).Name = "SaveGuide";
        AddHelpCard(content, "模组管理", new[,] {
            { "导入模组", "点「导入模组…」添加兼容的 .asi 或 .dll 模组。新导入的模组默认停用，选中后点「启用」，下次启动游戏时加载。" },
            { "内置修改器", StandaloneRuntime.HasBundledTrainer
                ? "勾选「启用内置修改器（F4）」，下次进游戏后按 F4。"
                : "带有内置修改器的启动包会显示「启用内置修改器（F4）」。" },
            { "个人电台", StandaloneRuntime.HasBundledRadio
                ? "勾选「启用个人电台」，在「电台设置」选择歌曲文件夹，填写名称后点「保存电台设置」。下次启动游戏时生效。"
                : "个人电台设置随带有该组件的启动包提供。" }
        }, 66).Name = "ModsGuide";
        AddHelpCard(content, "高级启动 · 显示", LaunchOptionHelp.Rows(
            "LARP_DISPLAY_MODE", "LARP_RESOLUTION", "LARP_HDR"), 66, 150);
        AddHelpCard(content, "高级启动 · 输入", LaunchOptionHelp.Rows(
            "LARP_CONTROLS", "LARP_PROMPTS", "LARP_DS_TRIGGERS"), 66, 150);
        AddHelpCard(content, "高级启动 · 性能与加载", LaunchOptionHelp.Rows(
            "LARP_PERF_OVERLAY", "LARP_PRELOAD_THREADS", "LARP_DSTORAGE_WORKERS"), 66, 150);
        AddHelpCard(content, "高级启动 · NVIDIA 兼容性", LaunchOptionHelp.Rows(
            "LARP_RESIDENCY_ALIAS_POOL", "LARP_ALIAS_SHARE", "LARP_MFG_UNLOCKER"), 66, 150);

        AddHelpCard(content, "游戏内快捷键", new[,] {
            { "F4 / Alt + F4", StandaloneRuntime.HasBundledTrainer
                ? "在「模组管理」启用内置修改器后，进入游戏按 F4 打开 Kerosene。Alt + F4 关闭游戏窗口。"
                : "F4 的用途由当前安装的修改器或自定义键位决定。Alt + F4 关闭游戏窗口。" },
            { "Backspace", "外置 MFG Unlocker 成功加载后，打开插件菜单。" },
            { "F5 / F6", "键鼠输入可用时，F5 临时切换步行键位，F6 捕获或释放鼠标。" },
            { "F7", "在常规构建中切换第一人称视角，需游戏版本 1.0.2.1。" },
            { "F8", "键鼠输入与车辆镜头功能可用时，循环自动、关闭、开启三种镜头回正模式。" },
            { "[ / ]", "鼠标被捕获时，按 [ 降低视角灵敏度，按 ] 提高。" },
            { "F9", "依次切换迷你面板、详细面板和关闭。迷你显示基础帧率、帧时间、1% Low 以及启用补帧时的呈现帧率。" },
            { "手柄组合键", "按 View + Menu（PS 为 Create／Share + Options）或 LB + RB + View 开关设置菜单。" },
            { "F10 设置菜单", "方向键导航，Enter 确认，Esc 返回，Q／E 切换标签。新版菜单用 Space 重置当前项，F 请求重置本页。" },
            { "诊断版 F7 / F8", "F7 用于抓帧，需设置 LARP_CAPTURE。启用 LARP_RECORD 后，F8 开始或停止连续渲染记录。" }
        });

        var project = new LinkLabel {
            Name = "ProjectLink", Text = "XG.GM", Tag = ProjectUrl,
            AccessibleName = "XG.GM GitHub 项目", Dock = DockStyle.Fill, Margin = Padding.Empty,
            TextAlign = ContentAlignment.MiddleRight, LinkColor = Highlight, ActiveLinkColor = Ink,
            LinkBehavior = LinkBehavior.HoverUnderline, TabStop = true
        };
        project.LinkClicked += delegate {
            try { Process.Start(new ProcessStartInfo((string)project.Tag) { UseShellExecute = true }); }
            catch (Exception error) { SetStatus("无法打开项目页面：" + error.Message); }
        };
        AddHelpBlock(content, project, 32);
        return content;
    }

    private static TableLayoutPanel HelpSurface(int columns)
    {
        var surface = Grid(columns);
        surface.BackColor = Color.White;
        surface.Padding = new Padding(16, 12, 16, 12);
        surface.Paint += delegate(object sender, PaintEventArgs args) {
            using (var pen = new Pen(HelpBorder))
                args.Graphics.DrawRectangle(pen, 0, 0, surface.Width - 1, surface.Height - 1);
        };
        return surface;
    }

    private static void AddHelpBlock(TableLayoutPanel content, Control block, int height)
    {
        int row = content.RowCount++;
        content.RowStyles.Add(new RowStyle(SizeType.Absolute, height + 12));
        block.Margin = new Padding(0, 0, 0, 12);
        content.Controls.Add(block, 0, row);
    }

    private static Control AddHelpCard(TableLayoutPanel content, string title, string[,] entries,
        int rowHeight = HelpRowHeight, int labelWidth = 132)
    {
        var card = HelpSurface(2);
        card.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, labelWidth));
        card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        card.RowStyles.Add(new RowStyle(SizeType.Absolute, HelpHeadingHeight));
        var heading = LabelText(title, 12, FontStyle.Bold);
        card.Controls.Add(heading, 0, 0);
        card.SetColumnSpan(heading, 2);

        int row = 1;
        for (int index = 0; index < entries.GetLength(0); index++)
        {
            card.RowStyles.Add(new RowStyle(SizeType.Absolute, 1));
            var divider = new Panel { Dock = DockStyle.Fill, BackColor = HelpBorder, Margin = Padding.Empty };
            card.Controls.Add(divider, 0, row++);
            card.SetColumnSpan(divider, 2);

            card.RowStyles.Add(new RowStyle(SizeType.Absolute, rowHeight));
            card.Controls.Add(LabelText(entries[index, 0], 9.5F, FontStyle.Bold), 0, row);
            var body = LabelText(entries[index, 1], 9.5F);
            body.ForeColor = Muted;
            card.Controls.Add(body, 1, row++);
        }

        int height = card.Padding.Vertical + HelpHeadingHeight + entries.GetLength(0) * (rowHeight + 1);
        AddHelpBlock(content, card, height);
        return card;
    }

    private static Control Shortcut(string key, string explanation, int keyWidth)
    {
        var row = Grid(2);
        row.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, keyWidth + 9));
        row.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        var cap = LabelText(key, 9, FontStyle.Bold);
        cap.TextAlign = ContentAlignment.MiddleCenter;
        cap.ForeColor = Highlight;
        cap.BackColor = Pale;
        cap.Margin = new Padding(0, 4, 9, 4);
        row.Controls.Add(cap, 0, 0);
        row.Controls.Add(LabelText(explanation, 9.5F), 1, 0);
        return row;
    }

    private async void SelectPage(int page)
    {
        activePage = page;
        for (int index = 0; index < pages.Length; index++)
        {
            pages[index].Visible = index == page;
            LauncherButtons.SetColors(navButtons[index], index == page ? Highlight : Sidebar,
                index == page ? Color.White : NavText);
        }
        pages[page].BringToFront();
        pageTitle.Text = Titles[page];
        pageSubtitle.Text = Subtitles[page];
        UpdateGameLaunchButtons();
        if (page == ExtensionsPage) RefreshExtensions();
        if (page == ExtensionsPage || page == RadioPage) RefreshRadioContext(false);
        if (page == SavesPage) await RefreshSaveManagement();
    }

    private string ResolveStateDirectory(string value)
    {
        return String.IsNullOrWhiteSpace(value) ? defaultStateDirectory : LauncherFiles.AbsoluteDirectory(value);
    }

    private string FirstGameDirectory(string state, string currentGame)
    {
        string[] candidates = {
            LauncherFiles.ReadGameDirectory(state),
            currentGame,
            LauncherFiles.ReadGameDirectory(defaultStateDirectory),
            LauncherFiles.ReadGameDirectory(Application.StartupPath)
        };
        foreach (string candidate in candidates)
            if (IsGameDirectory(candidate)) return LauncherFiles.AbsoluteDirectory(candidate);
        return "";
    }

    private static bool IsGameDirectory(string value)
    {
        if (String.IsNullOrWhiteSpace(value)) return false;
        try { return File.Exists(Path.Combine(LauncherFiles.AbsoluteDirectory(value), GameExecutable)); }
        catch (Exception exception)
        {
            if (exception is IOException || exception is ArgumentException
                || exception is NotSupportedException || exception is UnauthorizedAccessException) return false;
            throw;
        }
    }

    private void BrowseFolder(TextBox target, bool allowNew, string description)
    {
        string selected = ChooseFolder(target.Text.Trim(), allowNew, description);
        if (selected != null) target.Text = selected;
    }

    private string ChooseFolder(string current, bool allowNew, string description)
    {
        string selected;
        if (NativeFolderPicker.TryShow(this, description, current, out selected)) return selected;

        using (var chooser = new FolderBrowserDialog {
            Description = description, ShowNewFolderButton = allowNew
        })
        {
            if (Directory.Exists(current)) chooser.SelectedPath = current;
            return chooser.ShowDialog(this) == DialogResult.OK ? chooser.SelectedPath : null;
        }
    }

    private void SaveSettings()
    {
        if (dataOperationBusy) { SetStatus("请等待存档或缓存操作完成。"); return; }
        string oldData = preferences.DataDirectory;
        string oldGame = preferences.GameDirectory;
        bool oldIntro = preferences.PlayIntro;
        try
        {
            string newState = ResolveStateDirectory(customDataFolder.Text);
            LoadLaunchOptions(newState);
            LauncherLaunchOptions options = SelectedLaunchOptions();
            options.Save(newState);
            string selected = String.Equals(newState, stateDirectory, StringComparison.OrdinalIgnoreCase)
                && IsGameDirectory(gameFolder.Text) ? LauncherFiles.AbsoluteDirectory(gameFolder.Text)
                : FirstGameDirectory(newState, gameFolder.Text);
            preferences.DataDirectory = String.IsNullOrWhiteSpace(customDataFolder.Text) ? "" : newState;
            if (!String.IsNullOrEmpty(selected)) preferences.GameDirectory = selected;
            preferences.PlayIntro = intro.Checked;
            preferences.Save();
            stateDirectory = newState;
            gameFolder.Text = selected;
            RefreshSettings();
            SetStatus("设置已保存。");
        }
        catch (Exception error)
        {
            preferences.DataDirectory = oldData;
            preferences.GameDirectory = oldGame;
            preferences.PlayIntro = oldIntro;
            ShowError("无法保存设置", error.Message);
        }
    }

    private void RefreshSettings()
    {
        customDataFolder.Text = preferences.DataDirectory;
        intro.Checked = preferences.PlayIntro;
        currentData.Text = "当前：" + stateDirectory;
        tips.SetToolTip(currentData, stateDirectory);
        RefreshCloseStatus();
        PreviewLaunchOptions();
    }

    private void PreviewLaunchOptions()
    {
        try { LoadLaunchOptions(ResolveStateDirectory(customDataFolder.Text)); }
        catch (Exception error)
        {
            SetStatus("无法读取该目录的启动设置：" + error.Message);
        }
    }

    private void LoadLaunchOptions(string directory)
    {
        if (String.Equals(optionsDirectory, directory, StringComparison.OrdinalIgnoreCase)) return;
        LauncherLaunchOptions options = LauncherLaunchOptions.Read(directory);
        frameRateDropdown.SelectedItem = frameRateDropdown.Items.Contains(options.FrameRate)
            ? options.FrameRate : LauncherLaunchOptions.DefaultFrameRate;
        streamBudgetField.Text = options.StreamBudget;
        optionsDirectory = directory;
    }

    private LauncherLaunchOptions SelectedLaunchOptions()
    {
        return new LauncherLaunchOptions(Convert.ToString(frameRateDropdown.SelectedItem), streamBudgetField.Text);
    }

    private void RefreshCloseStatus()
    {
        closeStatus.Text = preferences.CloseWindow == CloseAction.Hide ? "关闭窗口时隐藏到托盘"
            : preferences.CloseWindow == CloseAction.Exit ? "关闭窗口时退出启动器" : "关闭窗口时询问";
    }

    private void SaveCloseAction(CloseAction action)
    {
        CloseAction previous = preferences.CloseWindow;
        try
        {
            preferences.CloseWindow = action;
            preferences.Save();
            RefreshCloseStatus();
            SetStatus(action == CloseAction.Ask ? "已恢复为关闭窗口时询问。" : "关闭窗口的行为已保存。");
        }
        catch (Exception error)
        {
            preferences.CloseWindow = previous;
            ShowError("无法保存关闭窗口的设置", error.Message);
        }
    }

    private async Task LaunchAsync(bool useSeriesS)
    {
        if (launching || dataOperationBusy) return;
        if (!IsGameDirectory(gameFolder.Text))
        {
            ShowError("请选择有效的游戏目录", "目录中应包含 " + GameExecutable + "。");
            gameFolder.Focus();
            return;
        }
        string game = LauncherFiles.AbsoluteDirectory(gameFolder.Text);
        string state = stateDirectory;
        string mode = useSeriesS ? "Series S" : "Series X";
        bool playIntro = preferences.PlayIntro;
        bool useTrainer = StandaloneRuntime.HasBundledTrainer && preferences.BundledTrainerEnabled;
        int heapMiB = ShaderHeapSizes[shaderHeapDropdown.SelectedIndex];
        SetLaunching(true);
        SetStatus("正在准备 " + mode + "…");
        FileStream profileLease = null;
        try
        {
            profileLease = new LauncherProfileData(state).LockForLaunch();
            LauncherLaunchOptions options = String.Equals(optionsDirectory, state, StringComparison.OrdinalIgnoreCase)
                ? SelectedLaunchOptions() : LauncherLaunchOptions.Read(state);
            options.Validate();
            OurRadioSettings radio = OurRadioSettings.Load(state);
            string runtime = await Task.Run(delegate {
                string runtimeRoot = Path.Combine(launcherHome, "runtime");
                return StandaloneRuntime.HasBundledRadio
                    ? StandaloneRuntime.PrepareWithRadio(runtimeRoot, useTrainer, radio)
                    : StandaloneRuntime.PrepareForLaunch(runtimeRoot, useTrainer);
            });
            if (IsDisposed || explicitExit) return;

            if (heapMiB != 0)
            {
                SetStatus("正在检查 NVIDIA 着色器堆…");
                await Task.Run(delegate { LauncherShaderHeap.Apply(runtime, heapMiB); });
                if (IsDisposed || explicitExit) return;
                SetStatus("正在启动 " + mode + "…");
            }

            LauncherFiles.InitializeProfile(state, runtime, game);
            options.Save(state);
            preferences.GameDirectory = game;
            preferences.ShaderHeapMiB = heapMiB;
            preferences.Save();
            var launch = new ProcessStartInfo {
                FileName = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe"),
                Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "
                    + LauncherFiles.QuoteArgument(Path.Combine(runtime, "bin", "launch.ps1"))
                    + " -StateDirectory " + LauncherFiles.QuoteArgument(state)
                    + " -ModsDirectory " + LauncherFiles.QuoteArgument(modLibrary.DirectoryPath)
                    + " -GameTitle " + LauncherFiles.QuoteArgument(LauncherBranding.Title)
                    + (useSeriesS ? " -SeriesS" : "") + (playIntro ? " -Intro" : ""),
                WorkingDirectory = state,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardError = true,
                StandardErrorEncoding = Encoding.UTF8
            };
            radio.ApplyTo(launch);
            using (Process process = new Process { StartInfo = launch })
            {
                var errors = new StringBuilder();
                process.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs args) {
                    if (!String.IsNullOrWhiteSpace(args.Data) && errors.Length < 6000)
                        errors.AppendLine(args.Data);
                };
                if (!process.Start()) throw new IOException("系统无法启动游戏进程。");
                process.BeginErrorReadLine();
                Task<int> finished = Task.Run(delegate {
                    process.WaitForExit();
                    return process.ExitCode;
                });
                if (await Task.WhenAny(finished, Task.Delay(550)) != finished || await finished == 0)
                {
                    if (IsDisposed) return;
                    SetStatus(mode + " 正在运行");
                    if (Visible) WindowState = FormWindowState.Minimized;
                }
                int exit = await finished;
                if (IsDisposed) return;
                if (exit == 0)
                    SetStatus(mode + " 已退出。");
                else
                {
                    SetStatus(mode + " 已结束，退出代码 " + exit + "。");
                    string message = errors.ToString().Trim();
                    if (message.Length > 800) message = message.Substring(0, 800) + "…";
                    if (Visible && WindowState != FormWindowState.Minimized)
                        ShowError("游戏未能正常运行", (message.Length == 0 ? "" : message + "\n\n")
                            + "可在「打开日志」中查看运行详情。");
                }
            }
        }
        catch (Exception error)
        {
            if (!IsDisposed)
            {
                SetStatus("启动失败。");
                if (!Visible) RestoreWindow();
                ShowError("无法启动 " + mode, error.Message);
            }
        }
        finally
        {
            if (profileLease != null) profileLease.Dispose();
            if (!IsDisposed) SetLaunching(false);
        }
    }

    private void SetLaunching(bool value)
    {
        launching = value;
        shaderHeapDropdown.Enabled = !value;
        UpdateExtensionActions();
        UpdateRadioActions();
        UpdateSaveActions();
        UpdateGameLaunchButtons();
    }

    private void SetStatus(string message)
    {
        status.Text = message;
    }

    private void OpenLogs()
    {
        OpenFolder(Path.Combine(stateDirectory, "logs"), "首次运行游戏后会生成日志。");
    }

    private void OpenFolder(string folder, string emptyMessage)
    {
        try
        {
            if (!Directory.Exists(folder))
            {
                SetStatus(emptyMessage);
                return;
            }
            Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true });
        }
        catch (Exception error)
        {
            ShowError("无法打开目录", error.Message);
        }
    }

    private void ShowError(string title, string detail)
    {
        MessageBox.Show(this, detail, title, MessageBoxButtons.OK, MessageBoxIcon.Warning);
    }

    private void BuildTray()
    {
        trayMenu = new ContextMenuStrip();
        trayMenu.Items.Add("显示启动器", null, delegate { RestoreWindow(); });
        trayMenu.Items.Add("打开日志", null, delegate { OpenLogs(); });
        trayMenu.Items.Add(new ToolStripSeparator());
        trayMenu.Items.Add("退出启动器", null, delegate {
            explicitExit = true;
            Close();
        });
        tray = new NotifyIcon { Text = Text, Icon = Icon, ContextMenuStrip = trayMenu };
        tray.DoubleClick += delegate { RestoreWindow(); };
    }

    internal void RestoreWindow()
    {
        Show();
        WindowState = FormWindowState.Normal;
        Activate();
        tray.Visible = false;
    }

    protected override void OnFormClosing(FormClosingEventArgs args)
    {
        if (dataOperationBusy && args.CloseReason == CloseReason.UserClosing)
        {
            args.Cancel = true;
            explicitExit = false;
            SetStatus("请等待存档或缓存操作完成。");
            return;
        }
        if (!explicitExit && args.CloseReason == CloseReason.UserClosing)
        {
            CloseAction choice = preferences.CloseWindow;
            if (choice == CloseAction.Ask)
            {
                bool remember;
                choice = AskClose(out remember);
                if (remember && choice != CloseAction.Ask) SaveCloseAction(choice);
            }
            if (choice == CloseAction.Ask)
                args.Cancel = true;
            else if (choice == CloseAction.Hide)
            {
                args.Cancel = true;
                tray.Visible = true;
                Hide();
            }
        }
        base.OnFormClosing(args);
    }

    private CloseAction AskClose(out bool remember)
    {
        using (var dialog = new NavyWindow(false, false) {
            Text = "关闭启动器", StartPosition = FormStartPosition.CenterParent, Font = Font,
            ForeColor = Ink, AutoScaleMode = AutoScaleMode.Font
        })
        {
            dialog.SetContentSize(new Size(486, 177), Size.Empty);
            var body = Grid(1, 29, 27, 38, 40);
            body.BackColor = Canvas;
            body.Padding = new Padding(18, 15, 18, 14);
            body.Controls.Add(LabelText("如何关闭启动器？", 13, FontStyle.Bold), 0, 0);
            body.Controls.Add(LabelText("隐藏到托盘后，可双击任务栏的托盘图标恢复窗口。", 9), 0, 1);
            var keep = new CheckBox { Text = "记住选择，下次直接执行", Dock = DockStyle.Fill, Margin = Padding.Empty };
            body.Controls.Add(keep, 0, 2);
            var buttons = Grid(3);
            buttons.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 34));
            buttons.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 33));
            buttons.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 33));
            Button hide = LauncherButtons.Create("隐藏到托盘", Highlight, Color.White);
            hide.DialogResult = DialogResult.Yes;
            hide.Margin = new Padding(0, 0, 8, 0);
            Button quit = LauncherButtons.Create("退出启动器", Pale, Highlight);
            quit.DialogResult = DialogResult.No;
            quit.Margin = new Padding(0, 0, 8, 0);
            Button cancel = LauncherButtons.Create("取消", Color.White, Ink);
            cancel.DialogResult = DialogResult.Cancel;
            buttons.Controls.Add(hide, 0, 0);
            buttons.Controls.Add(quit, 1, 0);
            buttons.Controls.Add(cancel, 2, 0);
            body.Controls.Add(buttons, 0, 3);
            dialog.Controls.Add(body);
            dialog.AcceptButton = hide;
            dialog.CancelButton = cancel;
            dialog.BuildChrome();
            DialogResult answer = dialog.ShowDialog(this);
            remember = keep.Checked;
            return answer == DialogResult.Yes ? CloseAction.Hide
                : answer == DialogResult.No ? CloseAction.Exit : CloseAction.Ask;
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            if (tray != null)
            {
                tray.Visible = false;
                tray.Dispose();
            }
            if (trayMenu != null) trayMenu.Dispose();
            tips.Dispose();
        }
        base.Dispose(disposing);
        if (disposing && executableIcon != null) executableIcon.Dispose();
    }

    private static Panel HostPage(Control inner)
    {
        var box = new Panel { Dock = DockStyle.Fill, AutoScroll = true, Visible = false };
        inner.Dock = DockStyle.Top;
        inner.Height = ((TableLayoutPanel)inner).GetPreferredSize(new Size(600, 0)).Height;
        box.Controls.Add(inner);
        return box;
    }

    private static TableLayoutPanel FieldRow(TextBox input, Button button)
    {
        var field = Grid(2);
        field.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        field.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 100));
        input.Margin = new Padding(0, 4, 9, 0);
        field.Controls.Add(input, 0, 0);
        field.Controls.Add(button, 1, 0);
        return field;
    }

    private static TextBox PathField()
    {
        return new TextBox { Dock = DockStyle.Fill, BorderStyle = BorderStyle.FixedSingle, ForeColor = Ink };
    }

    private static TableLayoutPanel Card(params int[] heights)
    {
        var card = Grid(1, heights);
        card.BackColor = Color.White;
        card.Padding = new Padding(16, 12, 16, 12);
        return card;
    }

    private static TableLayoutPanel Grid(int columns, params int[] rowHeight)
    {
        var layout = new TableLayoutPanel { ColumnCount = columns, Dock = DockStyle.Fill, Margin = Padding.Empty };
        if (columns == 1) layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        foreach (int height in rowHeight) layout.RowStyles.Add(new RowStyle(SizeType.Absolute, height));
        return layout;
    }

    private static Label LabelText(string text, float size, FontStyle style = FontStyle.Regular)
    {
        return new Label {
            Text = text, Dock = DockStyle.Fill, Margin = Padding.Empty,
            Font = new Font(FontFamilyName, size, style), ForeColor = Ink, TextAlign = ContentAlignment.MiddleLeft
        };
    }

}
