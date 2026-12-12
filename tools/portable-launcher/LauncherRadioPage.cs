using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

internal sealed partial class Launcher
{
    private string radioStateDirectory;
    private OurRadioSettings radioDraft;
    private bool radioSavedEnabled;
    private Label radioStatus;
    private Label radioSelectedMusicFolder;
    private Button radioReload;
    private Control radioFields;
    private TextBox radioName;

    private Control BuildRadioSettings()
    {
        var content = Grid(1, 97, 8, 166, 8, 100);
        var state = Card(26, 44);
        radioStatus = RadioNote("", "RadioStatus");
        state.Controls.Add(radioStatus, 0, 0);
        var folder = Grid(2, 44);
        folder.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        folder.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 118));
        var folderPath = Grid(1, 19, 25);
        folderPath.Controls.Add(RadioNote("当前歌曲文件夹", "RadioMusicFolderCaption"), 0, 0);
        radioSelectedMusicFolder = RadioNote("未选择", "RadioSelectedMusicFolder");
        radioSelectedMusicFolder.UseMnemonic = false;
        folderPath.Controls.Add(radioSelectedMusicFolder, 0, 1);
        radioReload = LauncherButtons.Create("重新读取", Pale, Highlight, "ReloadRadio");
        radioReload.Margin = new Padding(8, 3, 0, 3);
        radioReload.Click += delegate { RefreshRadioContext(true); };
        folder.Controls.Add(folderPath, 0, 0);
        folder.Controls.Add(radioReload, 1, 0);
        state.Controls.Add(folder, 0, 1);
        content.Controls.Add(state, 0, 0);

        var fields = Card(23, 31, 38, 46);
        radioFields = fields;
        radioName = PathField();
        radioName.Name = "RadioStationName";
        radioName.AccessibleName = "电台名称";
        radioName.Margin = new Padding(0, 2, 0, 4);
        fields.Controls.Add(LabelText("电台名称", 10, FontStyle.Bold), 0, 0);
        fields.Controls.Add(radioName, 0, 1);

        var choose = LauncherButtons.Create("选择文件夹", Pale, Highlight, "ChooseRadioMusic");
        choose.Margin = new Padding(0, 0, 7, 0);
        choose.Click += delegate {
            if (radioDraft == null || launching) return;
            ApplySelectedRadioMusicFolder(ChooseFolder(radioDraft.MusicDirectory, true, "选择存放本地音乐的文件夹。"));
        };
        var open = LauncherButtons.Create("打开文件夹", Pale, Highlight, "OpenRadioMusic");
        open.Click += delegate { OpenRadioMusicDirectory(); };
        var music = Grid(3);
        music.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 128));
        music.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 116));
        music.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        music.Controls.Add(choose, 0, 0);
        music.Controls.Add(open, 1, 0);
        fields.Controls.Add(music, 0, 2);

        var actions = Grid(2);
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 134));
        var save = LauncherButtons.Create("保存电台设置", Highlight, Color.White, "SaveRadio");
        save.Margin = new Padding(0, 5, 0, 2);
        save.Click += delegate { SaveRadioSettings(); };
        actions.Controls.Add(save, 1, 0);
        fields.Controls.Add(actions, 0, 3);
        fields.Enabled = false;
        content.Controls.Add(fields, 0, 2);

        var help = Card(22, 22, 32);
        help.Controls.Add(LabelText("游戏内操作", 10, FontStyle.Bold), 0, 0);
        help.Controls.Add(RadioNote("支持 MP3、FLAC、WAV、OGG、M4A，包含子文件夹。下次启动游戏时扫描。"), 0, 1);
        help.Controls.Add(RadioNote("选中个人电台并打开电台轮盘后，Page Up 上一首，Page Down 下一首，− / + 调音量。"), 0, 2);
        content.Controls.Add(help, 0, 4);
        return content;
    }

    private static Label RadioNote(string caption, string name = "")
    {
        var label = LabelText(caption, 9);
        label.Name = name;
        label.ForeColor = Muted;
        label.AutoEllipsis = true;
        return label;
    }

    private void RefreshRadioContext(bool reload)
    {
        if (!StandaloneRuntime.HasBundledRadio)
        {
            UpdateRadioActions();
            return;
        }

        try
        {
            OurRadioSettings settings = OurRadioSettings.Load(stateDirectory);
            if (reload || radioDraft == null
                || !String.Equals(radioStateDirectory, stateDirectory, StringComparison.OrdinalIgnoreCase))
            {
                radioDraft = settings;
                radioName.Text = settings.StationName;
                radioStateDirectory = stateDirectory;
            }
            radioSavedEnabled = settings.Enabled;
            radioModSetting.Checked = radioSavedEnabled;
        }
        catch (Exception error)
        {
            radioDraft = null;
            radioStateDirectory = null;
            radioName.Clear();
            radioSavedEnabled = false;
            radioModSetting.Checked = false;
            radioStatus.Text = "无法读取电台设置。 " + error.Message;
        }
        UpdateRadioMusicFolder();
        UpdateRadioActions();
    }

    private void ApplySelectedRadioMusicFolder(string selected)
    {
        if (selected == null) return;
        radioDraft.MusicDirectory = selected;
        UpdateRadioMusicFolder();
    }

    private void UpdateRadioMusicFolder()
    {
        string path = radioDraft == null ? "" : radioDraft.MusicDirectory;
        radioSelectedMusicFolder.Text = String.IsNullOrEmpty(path) ? "未选择" : path;
        tips.SetToolTip(radioSelectedMusicFolder, path);
    }

    private void UpdateRadioActions()
    {
        if (radioStatus == null) return;
        bool available = StandaloneRuntime.HasBundledRadio;
        bool canEdit = available && radioDraft != null && !launching;
        radioFields.Enabled = canEdit;
        radioReload.Enabled = available && !launching;
        if (radioModSetting != null) radioModSetting.Enabled = canEdit;
        if (!available) radioStatus.Text = "此启动包未包含个人电台。";
        else if (radioDraft != null)
            radioStatus.Text = launching ? "游戏运行中。退出后可更改电台设置。"
                : radioSavedEnabled ? "个人电台已启用。在「模组管理」可切换状态。"
                : "个人电台已停用。在「模组管理」可启用。";
        tips.SetToolTip(radioStatus, radioStatus.Text);
    }

    private void SaveRadioEnabled(object sender, EventArgs args)
    {
        if (radioDraft == null || launching) return;
        bool enabled = radioModSetting.Checked;
        if (enabled == radioSavedEnabled) return;
        try
        {
            OurRadioSettings settings = OurRadioSettings.Load(stateDirectory);
            settings.Enabled = enabled;
            settings.Save();
            radioSavedEnabled = settings.Enabled;
            UpdateRadioActions();
            SetStatus(enabled ? "下次启动游戏将加载个人电台。" : "下次启动游戏将停用个人电台。");
        }
        catch (Exception error)
        {
            radioModSetting.Checked = radioSavedEnabled;
            ShowError("无法保存电台设置", error.Message);
        }
    }

    private void SaveRadioSettings()
    {
        if (radioDraft == null || launching) return;
        try
        {
            radioDraft.StationName = radioName.Text;
            radioDraft.Save();
            RefreshRadioContext(true);
            SetStatus("电台设置已保存。");
        }
        catch (Exception error) { ShowError("无法保存电台设置", error.Message); }
    }

    private void OpenRadioMusicDirectory()
    {
        if (radioDraft == null || launching) return;
        try
        {
            string folder = LauncherFiles.AbsoluteDirectory(radioDraft.MusicDirectory);
            Directory.CreateDirectory(folder);
            OpenFolder(folder, "音乐文件夹不可用。");
        }
        catch (Exception error) { ShowError("无法打开音乐文件夹", error.Message); }
    }
}
