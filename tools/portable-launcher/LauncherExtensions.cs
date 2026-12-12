using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

internal sealed partial class Launcher
{
    private CheckBox bundledTrainer;
    private CheckBox radioModSetting;
    private Label modListStatus;
    private ListView modList;
    private Button importMod;
    private Button toggleMod;
    private Button removeMod;

    private Control BuildExtensions()
    {
        bool hasTrainer = StandaloneRuntime.HasBundledTrainer;
        var content = Grid(1, hasTrainer ? 126 : 94, 8, 254);
        var builtIn = hasTrainer ? Card(24, 32, 42) : Card(24, 42);
        builtIn.Controls.Add(LabelText("内置组件", 11, FontStyle.Bold), 0, 0);
        if (hasTrainer)
        {
            bundledTrainer = new CheckBox {
                Name = "BundledTrainer", Text = "启用内置修改器（F4）",
                AccessibleDescription = "下次启动游戏时加载 Kerosene。进入游戏后按 F4 打开修改器。",
                Checked = preferences.BundledTrainerEnabled, Dock = DockStyle.Fill, Margin = Padding.Empty
            };
            tips.SetToolTip(bundledTrainer, bundledTrainer.AccessibleDescription);
            bundledTrainer.CheckedChanged += SaveBundledTrainer;
            builtIn.Controls.Add(bundledTrainer, 0, 1);
        }
        var radio = Grid(2);
        radio.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        radio.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 120));
        if (StandaloneRuntime.HasBundledRadio)
        {
            radioModSetting = new CheckBox {
                Name = "ManageBundledRadio", Text = "启用个人电台",
                Enabled = false, Dock = DockStyle.Fill, Margin = Padding.Empty
            };
            radioModSetting.CheckedChanged += SaveRadioEnabled;
            radio.Controls.Add(radioModSetting, 0, 0);
        }
        else radio.Controls.Add(LabelText("此启动包未包含个人电台。", 9.5F), 0, 0);
        var configure = LauncherButtons.Create("电台设置", Pale, Highlight, "ManageRadio");
        configure.Enabled = StandaloneRuntime.HasBundledRadio;
        configure.Margin = new Padding(8, 2, 0, 2);
        configure.Click += delegate { SelectPage(RadioPage); };
        radio.Controls.Add(configure, 1, 0);
        builtIn.Controls.Add(radio, 0, hasTrainer ? 2 : 1);
        content.Controls.Add(builtIn, 0, 0);

        var mods = Card(22, 23, 124, 23, 38);
        mods.Controls.Add(LabelText("其他模组", 11, FontStyle.Bold), 0, 0);
        var hint = LabelText("导入适用于 LARP 的单个 .asi 或 .dll。新导入的模组默认停用。", 9);
        hint.ForeColor = Muted;
        mods.Controls.Add(hint, 0, 1);
        modList = new ListView {
            Name = "ModList", AccessibleName = "已管理的 LARP 模组", Dock = DockStyle.Fill,
            View = View.Details, FullRowSelect = true, MultiSelect = false, HideSelection = false,
            ShowItemToolTips = true, Margin = Padding.Empty, ForeColor = Ink
        };
        modList.Columns.Add("文件名", 356);
        modList.Columns.Add("加载设置", 120);
        modList.SizeChanged += delegate {
            modList.Columns[0].Width = Math.Max(120, modList.ClientSize.Width - modList.Columns[1].Width - 22);
        };
        modList.SelectedIndexChanged += delegate { UpdateExtensionActions(); };
        mods.Controls.Add(modList, 0, 2);
        modListStatus = LabelText("", 9);
        modListStatus.ForeColor = Muted;
        modListStatus.AutoEllipsis = true;
        mods.Controls.Add(modListStatus, 0, 3);

        var actions = Grid(6);
        for (int column = 0; column < 3; column++)
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 93));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 74));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 107));
        importMod = LauncherButtons.Create("导入模组…", Highlight, Color.White, "ImportMod");
        toggleMod = LauncherButtons.Create("启用", Pale, Highlight, "ToggleMod");
        removeMod = LauncherButtons.Create("移除…", Pale, Highlight, "RemoveMod");
        var refresh = LauncherButtons.Create("刷新", Pale, Highlight, "RefreshMods");
        var open = LauncherButtons.Create("打开模组目录", Pale, Highlight, "OpenModsFolder");
        foreach (Button button in new[] { importMod, toggleMod, removeMod, refresh })
            button.Margin = new Padding(0, 1, 7, 0);
        open.Margin = new Padding(0, 1, 0, 0);
        importMod.Click += delegate { ImportMod(); };
        toggleMod.Click += delegate { ChangeSelectedMod(false); };
        removeMod.Click += delegate { ChangeSelectedMod(true); };
        refresh.Click += delegate { RefreshExtensions(); };
        open.Click += delegate {
            try
            {
                Directory.CreateDirectory(modLibrary.DirectoryPath);
                OpenFolder(modLibrary.DirectoryPath, "模组目录尚未创建。");
            }
            catch (Exception error) { ShowError("无法打开模组目录", error.Message); }
        };
        actions.Controls.Add(importMod, 0, 0);
        actions.Controls.Add(toggleMod, 1, 0);
        actions.Controls.Add(removeMod, 2, 0);
        actions.Controls.Add(refresh, 4, 0);
        actions.Controls.Add(open, 5, 0);
        mods.Controls.Add(actions, 0, 4);
        content.Controls.Add(mods, 0, 2);
        UpdateExtensionActions();
        return content;
    }

    private LauncherModEntry SelectedMod()
    {
        return modList.SelectedItems.Count == 0 ? null : (LauncherModEntry)modList.SelectedItems[0].Tag;
    }

    private void SaveBundledTrainer(object sender, EventArgs args)
    {
        bool enabled = bundledTrainer.Checked;
        if (enabled == preferences.BundledTrainerEnabled) return;
        try
        {
            preferences.SetBundledTrainer(enabled);
            SetStatus(enabled ? "下次启动游戏将加载修改器，进入游戏后按 F4 打开。" : "下次启动游戏将停用内置修改器。");
        }
        catch (Exception error)
        {
            bundledTrainer.Checked = preferences.BundledTrainerEnabled;
            ShowError("无法保存修改器设置", error.Message);
        }
    }

    private void UpdateExtensionActions()
    {
        if (bundledTrainer != null) bundledTrainer.Enabled = !launching;
        if (importMod == null) return;
        LauncherModEntry selected = SelectedMod();
        importMod.Enabled = !launching;
        toggleMod.Enabled = !launching && selected != null;
        toggleMod.Text = selected != null && selected.Enabled ? "停用" : "启用";
        removeMod.Enabled = !launching && selected != null;
    }

    private void RefreshExtensions(string select = null)
    {
        LauncherModEntry current = SelectedMod();
        if (select == null && current != null) select = current.Name;
        modList.BeginUpdate();
        try
        {
            modList.Items.Clear();
            foreach (LauncherModEntry mod in modLibrary.List())
            {
                var item = new ListViewItem(mod.Name) { Tag = mod, ToolTipText = mod.Name };
                item.SubItems.Add(mod.Enabled ? "已启用" : "已停用");
                modList.Items.Add(item);
                if (String.Equals(select, mod.Name, StringComparison.OrdinalIgnoreCase))
                    item.Selected = true;
            }
            modListStatus.Text = modList.Items.Count == 0 ? "暂无其他模组。" : "启停设置在下次启动游戏时生效。";
        }
        catch (Exception error) { modListStatus.Text = "无法读取模组目录。 " + error.Message; }
        finally { modList.EndUpdate(); }
        UpdateExtensionActions();
    }

    private void ImportMod()
    {
        if (launching) return;
        using (var picker = new OpenFileDialog {
            Title = "导入 LARP 模组", Filter = "LARP 模组 (*.asi;*.dll)|*.asi;*.dll", RestoreDirectory = true
        })
        {
            if (picker.ShowDialog(this) != DialogResult.OK) return;
            try
            {
                modLibrary.Import(picker.FileName);
                RefreshExtensions(Path.GetFileName(picker.FileName));
                SetStatus("模组已导入。需要使用时请在列表中启用。");
            }
            catch (Exception error) { ShowError("无法导入模组", error.Message); }
        }
    }

    private void ChangeSelectedMod(bool remove)
    {
        LauncherModEntry selected = SelectedMod();
        if (launching || selected == null) return;
        if (remove && MessageBox.Show(this, "从模组目录移除 " + selected.Name + "？", "移除模组",
            MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2) != DialogResult.Yes)
            return;
        try
        {
            if (remove) modLibrary.Remove(selected.Name, selected.Enabled);
            else modLibrary.SetEnabled(selected.Name, !selected.Enabled);
            RefreshExtensions(remove ? null : selected.Name);
            SetStatus(remove ? "模组已移除。" : selected.Enabled ? "下次启动游戏将停用该模组。" : "下次启动游戏将加载该模组。");
        }
        catch (Exception error)
        {
            RefreshExtensions();
            ShowError("无法更新模组", error.Message);
        }
    }
}
