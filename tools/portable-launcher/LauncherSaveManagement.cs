using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Launcher
{
    private ComboBox saveTitle;
    private ListView saveSlots;
    private Label saveFolder;
    private Label saveNotice;
    private Button saveExport;
    private Button saveRestore;
    private Button saveOpen;
    private string saveProfile;
    private int saveScan;
    private bool fillingSaveTitles;
    private bool saveScanning;
    private bool dataOperationBusy;

    private Control BuildSaveManagement()
    {
        var content = Grid(1, 92, 8, 270);
        var selection = Card(37, 24);
        var select = Grid(4);
        select.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 82));
        select.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        select.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 86));
        select.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 126));
        select.Controls.Add(LabelText("游戏标识", 10, FontStyle.Bold), 0, 0);
        saveTitle = new StyledComboBox(21) {
            Name = "SaveTitle", AccessibleName = "游戏标识", Dock = DockStyle.Fill,
            DropDownStyle = ComboBoxStyle.DropDownList, Margin = new Padding(0, 3, 8, 3)
        };
        saveTitle.SelectedIndexChanged += async delegate { if (!fillingSaveTitles) await LoadSaveSlots(); };
        select.Controls.Add(saveTitle, 1, 0);
        Button refresh = LauncherButtons.Create("刷新", Pale, Highlight, "RefreshSaves");
        refresh.Margin = new Padding(0, 3, 8, 3);
        refresh.Click += async delegate { await RefreshSaveManagement(); };
        select.Controls.Add(refresh, 2, 0);
        saveOpen = LauncherButtons.Create("打开存档目录", Pale, Highlight, "OpenSaveFolder");
        saveOpen.Margin = new Padding(0, 3, 0, 3);
        saveOpen.Click += delegate {
            if (saveTitle.SelectedItem != null)
                OpenFolder(new LauncherProfileData(stateDirectory).SavesPath((string)saveTitle.SelectedItem), "游戏写入后可打开存档目录。");
        };
        select.Controls.Add(saveOpen, 3, 0);
        selection.Controls.Add(select, 0, 0);
        saveFolder = ProfileNote("", "SaveFolder");
        selection.Controls.Add(saveFolder, 0, 1);
        content.Controls.Add(selection, 0, 0);

        var list = Card(24, 154, 26, 42);
        list.Controls.Add(LabelText("存档槽位", 11, FontStyle.Bold), 0, 0);
        saveSlots = new ListView {
            Name = "SaveSlots", AccessibleName = "XGameSave 存档槽位", Dock = DockStyle.Fill, Margin = Padding.Empty,
            View = View.Details, FullRowSelect = true, MultiSelect = false, ShowItemToolTips = true
        };
        saveSlots.Columns.Add("显示名称", 147);
        saveSlots.Columns.Add("槽位标识", 137);
        saveSlots.Columns.Add("版本", 60);
        saveSlots.Columns.Add("用户标识", 125);
        saveSlots.Columns.Add("服务配置", 110);
        list.Controls.Add(saveSlots, 0, 1);
        saveNotice = ProfileNote("每份备份包含所选游戏的全部存档槽位。", "SaveNotice");
        list.Controls.Add(saveNotice, 0, 2);
        var actions = Grid(3);
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 132));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 132));
        saveRestore = LauncherButtons.Create("恢复备份…", Pale, Highlight, "RestoreSaveBackup");
        saveRestore.Margin = new Padding(0, 4, 8, 4);
        saveRestore.Click += async delegate { await RestoreSaves(); };
        actions.Controls.Add(saveRestore, 1, 0);
        saveExport = LauncherButtons.Create("导出存档备份…", Highlight, Color.White, "ExportSaveBackup");
        saveExport.Margin = new Padding(0, 4, 0, 4);
        saveExport.Click += async delegate { await ExportSaves(); };
        actions.Controls.Add(saveExport, 2, 0);
        list.Controls.Add(actions, 0, 3);
        content.Controls.Add(list, 0, 2);
        UpdateSaveActions();
        return content;
    }

    private static Label ProfileNote(string text, string name)
    {
        Label label = LabelText(text, 9);
        label.Name = name;
        label.ForeColor = Muted;
        label.AutoEllipsis = true;
        label.UseMnemonic = false;
        return label;
    }

    private async Task RefreshSaveManagement(string preferredTitle = null)
    {
        string state = stateDirectory;
        string current = String.Equals(saveProfile, state, StringComparison.OrdinalIgnoreCase) ? saveTitle.SelectedItem as string : null;
        var data = new LauncherProfileData(state);
        int scan = ++saveScan;
        saveScanning = true;
        saveSlots.Items.Clear();
        fillingSaveTitles = true;
        saveTitle.Items.Clear();
        fillingSaveTitles = false;
        saveFolder.Text = Path.Combine(state, "data");
        tips.SetToolTip(saveFolder, saveFolder.Text);
        saveNotice.Text = "正在读取存档…";
        UpdateSaveActions();
        try
        {
            string[] titles = await Task.Run(() => data.SaveTitles());
            if (!IsCurrentSaveScan(scan, state)) return;
            saveProfile = state;
            fillingSaveTitles = true;
            saveTitle.Items.AddRange(titles);
            int index = Array.IndexOf(titles, preferredTitle ?? current);
            if (titles.Length != 0) saveTitle.SelectedIndex = index < 0 ? 0 : index;
            fillingSaveTitles = false;
            await LoadSaveSlots();
        }
        catch (Exception error)
        {
            if (!IsCurrentSaveScan(scan, state)) return;
            saveScanning = false;
            saveNotice.Text = "无法读取存档。";
            tips.SetToolTip(saveNotice, error.Message);
            UpdateSaveActions();
        }
    }

    private async Task LoadSaveSlots()
    {
        string state = stateDirectory;
        string title = saveTitle.SelectedItem as string;
        int scan = ++saveScan;
        saveSlots.Items.Clear();
        var data = new LauncherProfileData(state);
        saveFolder.Text = title == null ? Path.Combine(state, "data") : data.SavesPath(title);
        tips.SetToolTip(saveFolder, saveFolder.Text);
        saveScanning = title != null;
        saveNotice.Text = title == null ? "此数据目录还没有存档。可恢复以前导出的备份。" : "正在读取存档槽位…";
        tips.SetToolTip(saveNotice, null);
        UpdateSaveActions();
        if (title == null) return;
        try
        {
            List<LauncherProfileData.SaveSlot> slots = await Task.Run(() => data.Slots(title));
            if (!IsCurrentSaveScan(scan, state)) return;
            saveSlots.BeginUpdate();
            try
            {
                foreach (LauncherProfileData.SaveSlot slot in slots)
                {
                    var item = new ListViewItem(new[] { String.IsNullOrEmpty(slot.Display) ? slot.Name : slot.Display,
                        slot.Name, slot.Version, slot.User, slot.Provider });
                    item.ToolTipText = slot.Name + "\n" + slot.User + "\n" + slot.Provider + "\n" + slot.Version;
                    saveSlots.Items.Add(item);
                }
            }
            finally { saveSlots.EndUpdate(); }
            saveNotice.Text = slots.Count == 0 ? "没有找到可读取的存档槽位。仍可备份现有文件。"
                : slots.Count + " 个可读取槽位。备份包含所选游戏的全部存档文件。";
        }
        catch (Exception error)
        {
            if (!IsCurrentSaveScan(scan, state)) return;
            saveNotice.Text = "无法读取此游戏的存档槽位。";
            tips.SetToolTip(saveNotice, error.Message);
        }
        finally
        {
            if (IsCurrentSaveScan(scan, state)) { saveScanning = false; UpdateSaveActions(); }
        }
    }

    private bool IsCurrentSaveScan(int scan, string state)
    {
        return !IsDisposed && scan == saveScan && String.Equals(state, stateDirectory, StringComparison.OrdinalIgnoreCase);
    }

    private void UpdateSaveActions()
    {
        if (saveTitle == null || saveRestore == null) return;
        bool idle = !launching && !dataOperationBusy;
        bool hasTitle = !saveScanning && saveTitle.SelectedItem != null;
        saveExport.Enabled = idle && hasTitle;
        saveRestore.Enabled = idle && !saveScanning;
        saveOpen.Enabled = hasTitle;
        saveTitle.Enabled = idle && !saveScanning;
    }

    private async Task ExportSaves()
    {
        if (launching || dataOperationBusy || saveScanning) return;
        string title = saveTitle.SelectedItem as string;
        if (title == null) return;
        string folder = ChooseFolder(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), true, "选择存档备份保存位置。");
        if (folder == null) return;
        var data = new LauncherProfileData(stateDirectory);
        SetDataOperationBusy(true);
        SetStatus("正在导出存档…");
        try
        {
            string backup = await Task.Run(() => data.Export(title, folder));
            if (IsDisposed) return;
            SetStatus("存档备份已导出。");
            MessageBox.Show(this, "备份已保存到以下目录。恢复时请选择整个目录。\n\n" + backup,
                "存档备份已导出", MessageBoxButtons.OK, MessageBoxIcon.Information);
        }
        catch (Exception error) { if (!IsDisposed) ShowError("无法导出存档", error.Message); }
        finally { if (!IsDisposed) SetDataOperationBusy(false); }
    }

    private async Task RestoreSaves()
    {
        if (launching || dataOperationBusy || saveScanning) return;
        string folder = ChooseFolder(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), false, "选择启动器导出的存档备份目录。");
        if (folder == null) return;
        var data = new LauncherProfileData(stateDirectory);
        SetDataOperationBusy(true);
        try
        {
            string title = await Task.Run(() => data.InspectBackup(folder));
            if (IsDisposed) return;
            string destination = data.SavesPath(title);
            string detail = "将恢复游戏 " + title + " 的全部存档。\n当前存档会保留为同级目录中的副本。\n\n" +
                "备份目录\n" + folder + "\n\n恢复位置\n" + destination + "\n\n继续恢复？";
            if (MessageBox.Show(this, detail, "确认恢复存档", MessageBoxButtons.YesNo, MessageBoxIcon.Warning,
                MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            SetStatus("正在校验并恢复存档…");
            string previous = await Task.Run(() => data.Restore(folder, title));
            if (IsDisposed) return;
            SetStatus("存档已恢复。");
            MessageBox.Show(this, previous == null ? "存档已恢复到以下目录。\n\n" + destination
                : "存档已恢复。原存档保留在以下目录。\n\n" + previous,
                "存档已恢复", MessageBoxButtons.OK, MessageBoxIcon.Information);
            await RefreshSaveManagement(title);
        }
        catch (Exception error) { if (!IsDisposed) ShowError("无法恢复存档", error.Message); }
        finally { if (!IsDisposed) SetDataOperationBusy(false); }
    }

    private void SetDataOperationBusy(bool value)
    {
        dataOperationBusy = value;
        UpdateGameLaunchButtons();
        UpdateSaveActions();
    }

    private void UpdateGameLaunchButtons()
    {
        bool ready = !launching && !dataOperationBusy;
        seriesS.Enabled = ready;
        seriesX.Enabled = ready;
        AcceptButton = activePage == 0 && ready ? seriesS : null;
    }

    private void ShowCacheManagement()
    {
        if (dataOperationBusy) return;
        var data = new LauncherProfileData(stateDirectory);
        using (var dialog = new NavyWindow(false, false) {
            Text = "着色器和管线缓存", StartPosition = FormStartPosition.CenterParent, Font = Font,
            ForeColor = Ink, AutoScaleMode = AutoScaleMode.Font
        })
        {
            dialog.SetContentSize(new Size(626, 245), Size.Empty);
            var rows = Grid(1, 28, 73, 73, 38);
            rows.BackColor = Canvas;
            rows.Padding = new Padding(16, 14, 16, 12);
            rows.Controls.Add(LabelText("显示当前数据目录内的缓存。清理后会在需要时重新生成。", 10), 0, 0);
            var sizes = new Label[2];
            var buttons = new Button[2];
            bool busy = false;
            Func<Task> update = async delegate {
                for (int i = 0; i < buttons.Length; i++) { buttons[i].Enabled = false; sizes[i].Text = "正在计算大小…"; }
                for (int i = 0; i < buttons.Length; i++)
                {
                    bool pipelines = i == 1;
                    try
                    {
                        long? size = await Task.Run(() => data.CacheSize(pipelines));
                        if (dialog.IsDisposed) return;
                        sizes[i].Text = size.HasValue ? ByteSize(size.Value) : "未生成";
                        tips.SetToolTip(sizes[i], null);
                        buttons[i].Enabled = size.HasValue && !launching && !dataOperationBusy;
                    }
                    catch (Exception error)
                    {
                        if (dialog.IsDisposed) return;
                        sizes[i].Text = "无法安全读取";
                        tips.SetToolTip(sizes[i], error.Message);
                    }
                }
            };
            for (int i = 0; i < buttons.Length; i++)
            {
                bool pipelines = i == 1;
                string label = pipelines ? "管线缓存" : "着色器缓存";
                var row = Grid(2, 28, 29);
                row.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                row.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 100));
                var heading = Grid(2);
                heading.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 70));
                heading.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 30));
                heading.Controls.Add(LabelText(label, 10, FontStyle.Bold), 0, 0);
                sizes[i] = ProfileNote("", pipelines ? "PipelineCacheSize" : "ShaderCacheSize");
                heading.Controls.Add(sizes[i], 1, 0);
                row.Controls.Add(heading, 0, 0);
                string path = data.CachePath(pipelines);
                Label pathLabel = ProfileNote(path, pipelines ? "PipelineCachePath" : "ShaderCachePath");
                pathLabel.Margin = new Padding(0, 0, 8, 0);
                tips.SetToolTip(pathLabel, path);
                row.Controls.Add(pathLabel, 0, 1);
                Button clear = LauncherButtons.Create("清理…", Pale, Highlight, pipelines ? "ClearPipelineCache" : "ClearShaderCache");
                clear.Enabled = false;
                clear.Margin = new Padding(8, 3, 0, 3);
                row.Controls.Add(clear, 1, 0);
                row.SetRowSpan(clear, 2);
                clear.Click += async delegate {
                    if (busy || launching || dataOperationBusy) return;
                    if (MessageBox.Show(dialog, "清理以下目录中的" + label + "？\n\n" + path,
                        "确认清理缓存", MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
                    busy = true;
                    SetDataOperationBusy(true);
                    foreach (Button button in buttons) button.Enabled = false;
                    try
                    {
                        bool removed = await Task.Run(() => data.ClearCache(pipelines));
                        SetStatus(removed ? label + "已清理。" : label + "尚未生成。");
                    }
                    catch (Exception error)
                    {
                        MessageBox.Show(dialog, error.Message, "缓存清理未完成", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                    }
                    finally
                    {
                        busy = false;
                        SetDataOperationBusy(false);
                    }
                    if (!dialog.IsDisposed) await update();
                };
                buttons[i] = clear;
                rows.Controls.Add(row, 0, i + 1);
            }
            var actions = Grid(2);
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 100));
            Button close = LauncherButtons.Create("关闭", Highlight, Color.White);
            close.DialogResult = DialogResult.Cancel;
            actions.Controls.Add(close, 1, 0);
            rows.Controls.Add(actions, 0, 3);
            dialog.CancelButton = close;
            dialog.FormClosing += delegate(object sender, FormClosingEventArgs args) {
                if (busy && args.CloseReason == CloseReason.UserClosing) { args.Cancel = true; dialog.DialogResult = DialogResult.None; }
            };
            dialog.Shown += async delegate { await update(); };
            dialog.Controls.Add(rows);
            dialog.BuildChrome();
            dialog.ShowDialog(this);
        }
    }

    private static string ByteSize(long bytes)
    {
        if (bytes >= (1L << 30)) return (bytes / (double)(1L << 30)).ToString("0.0") + " GiB";
        if (bytes >= (1L << 20)) return (bytes / (double)(1L << 20)).ToString("0.0") + " MiB";
        if (bytes >= 1024) return (bytes / 1024.0).ToString("0.0") + " KiB";
        return bytes + " B";
    }
}
