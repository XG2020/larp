using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Windows.Forms;

internal static class StartupOptionsDialog
{
    internal static void ShowFor(IWin32Window owner, string stateDirectory, string gameDirectory)
    {
        using (var dialog = new StartupOptionsForm(stateDirectory, gameDirectory))
            dialog.ShowDialog(owner);
    }

    private sealed class Choice
    {
        internal readonly string Value;
        private readonly string text;

        internal Choice(string value, string text)
        {
            Value = value;
            this.text = text;
        }

        public override string ToString()
        {
            return text;
        }
    }

    private sealed class StartupOptionsForm : NavyWindow
    {
        private static readonly Color Canvas = Color.FromArgb(242, 246, 251);
        private static readonly Color Ink = Color.FromArgb(22, 33, 54);
        private static readonly Color Muted = Color.FromArgb(70, 89, 112);
        private static readonly Color Navy = Color.FromArgb(23, 35, 57);
        private static readonly Color Accent = Color.FromArgb(37, 83, 190);
        private static readonly Color Pale = Color.FromArgb(231, 239, 252);
        private static readonly Choice[] Switches = { new Choice("1", "开启"), new Choice("0", "关闭") };
        private const string DirectStorageKey = "LARP_DSTORAGE_WORKERS";

        private readonly string path;
        private readonly string directStoragePath;
        private readonly Dictionary<string, string> values;
        private readonly Dictionary<string, string> directStorageValues;
        private readonly StartupOptionValues inherited;
        private readonly Dictionary<ComboBox, Choice> fields = new Dictionary<ComboBox, Choice>();
        private readonly Dictionary<string, string> edits = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        private readonly Dictionary<string, string> directStorageEdits = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        internal StartupOptionsForm(string stateDirectory, string gameDirectory) : base(true, false)
        {
            path = Path.Combine(stateDirectory, "startup-options.ini");
            directStoragePath = Path.Combine(stateDirectory, "directstorage-options.ini");
            values = StartupOptionValues.ReadOverrides(path);
            directStorageValues = StartupOptionValues.ReadOverrides(directStoragePath);
            inherited = new StartupOptionValues(stateDirectory, gameDirectory);

            Text = "高级启动设置";
            Name = "StartupOptions";
            Font = new Font("Microsoft YaHei UI", 9.5F);
            AutoScaleDimensions = new SizeF(96F, 96F);
            AutoScaleMode = AutoScaleMode.Dpi;
            StartPosition = FormStartPosition.CenterParent;
            SetContentSize(new Size(630, 510), new Size(490, 355));
            ForeColor = Ink;

            var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3, BackColor = Canvas };
            layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100F));
            layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 76));
            layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100F));
            layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 62));
            Controls.Add(layout);

            var header = new TableLayoutPanel {
                Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 2,
                Margin = Padding.Empty, Padding = new Padding(21, 8, 21, 6)
            };
            header.RowStyles.Add(new RowStyle(SizeType.Absolute, 35));
            header.RowStyles.Add(new RowStyle(SizeType.Percent, 100F));
            var title = TextLabel("启动选项");
            title.Font = new Font(Font.FontFamily, 17F, FontStyle.Bold);
            header.Controls.Add(title, 0, 0);
            var hint = TextLabel("显示下次启动使用的值。修改的选项在下次启动时生效。");
            hint.ForeColor = Muted;
            header.Controls.Add(hint, 0, 1);
            layout.Controls.Add(header, 0, 0);

            var scroll = new Panel { AutoScroll = true, Dock = DockStyle.Fill, Margin = Padding.Empty };
            var options = new TableLayoutPanel {
                Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
                ColumnCount = 2, GrowStyle = TableLayoutPanelGrowStyle.AddRows,
                Margin = Padding.Empty, Padding = new Padding(21, 0, 21, 6)
            };
            options.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50F));
            options.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50F));
            BuildOptions(options);
            scroll.Controls.Add(options);
            layout.Controls.Add(scroll, 0, 1);
            layout.Controls.Add(BuildActions(), 0, 2);
            BuildChrome();
        }

        private void BuildOptions(TableLayoutPanel options)
        {
            AddHeading(options, "显示");
            AddField(options, "LARP_DISPLAY_MODE", "显示模式",
                new Choice("windowed", "窗口"), new Choice("borderless", "无边框全屏"));
            AddField(options, "LARP_RESOLUTION", "输出分辨率",
                new Choice("1280x720", "1280 × 720"), new Choice("1664x936", "1664 × 936"),
                new Choice("1920x1080", "1920 × 1080"), new Choice("2560x1440", "2560 × 1440"),
                new Choice("3840x2160", "3840 × 2160"));
            AddField(options, "LARP_HDR", "HDR10", Switches);
            AddField(options, "LARP_STRETCH", "拉伸画面", Switches);
            AddField(options, "LARP_DARK_TITLE", "窗口标题栏主题",
                new Choice("auto", "系统主题"), new Choice("0", "窗口原主题"), new Choice("1", "深色"));

            AddHeading(options, "输入");
            AddField(options, "LARP_CONTROLS", "输入方式",
                new Choice("auto", "自动切换"), new Choice("mnk", "键盘和鼠标"), new Choice("pad", "手柄"));
            AddField(options, "LARP_PROMPTS", "按键提示样式",
                new Choice("auto", "自动识别"), new Choice("xbox", "Xbox"),
                new Choice("playstation", "PlayStation"), new Choice("keys", "键盘（显示实际绑定）"));
            AddField(options, "LARP_DS_TRIGGERS", "DualSense 自适应扳机", Switches);
            AddField(options, "LARP_KEYBOARD_DRIVING", "键盘驾驶", Switches);

            AddHeading(options, "性能与加载");
            AddField(options, "LARP_PERF_OVERLAY", "启动时显示性能面板", Switches);
            AddField(options, "LARP_NO_ADVISOR", "启动时显示配置提醒",
                new Choice("0", "开启"), new Choice("1", "关闭"));
            AddField(options, "LARP_PRELOAD_THREADS", "着色器与管线预编译线程数", ThreadChoices(32,
                new Choice("low", "低"), new Choice("medium", "中"),
                new Choice("high", "高"), new Choice("max", "最大")));
            AddField(options, DirectStorageKey, "DirectStorage 线程数",
                ThreadChoices(64, new Choice("auto", "自动（按可用逻辑处理器）")));
            AddField(options, "LARP_PIPELINE_WAIT_MS", "管线等待时间上限",
                new Choice("0", "不设单帧上限"), new Choice("4", "4 毫秒"), new Choice("8", "8 毫秒"),
                new Choice("16", "16 毫秒"), new Choice("32", "32 毫秒"));

            AddHeading(options, "NVIDIA 兼容性");
            AddField(options, "LARP_MFG_UNLOCKER", "多帧生成解锁器（MFG）", Switches);
            AddField(options, "LARP_CVV", "CPU 可见显存（CVV）", Switches);
        }

        private static Choice[] ThreadChoices(int maximum, params Choice[] presets)
        {
            var choices = new Choice[presets.Length + maximum];
            presets.CopyTo(choices, 0);
            for (int number = 1; number <= maximum; number++)
            {
                string count = number.ToString(CultureInfo.InvariantCulture);
                choices[presets.Length + number - 1] = new Choice(count, count + " 个线程");
            }
            return choices;
        }

        private static void AddHeading(TableLayoutPanel options, string text)
        {
            int row = options.RowCount++;
            options.RowStyles.Add(new RowStyle(SizeType.Absolute, 38));
            var heading = TextLabel(text);
            heading.BackColor = Pale;
            heading.ForeColor = Navy;
            heading.Margin = new Padding(0, 8, 0, 0);
            heading.Padding = new Padding(10, 0, 0, 0);
            options.Controls.Add(heading, 0, row);
            options.SetColumnSpan(heading, 2);
        }

        private void AddField(TableLayoutPanel options, string key, string text, params Choice[] choices)
        {
            int row = options.RowCount++;
            options.RowStyles.Add(new RowStyle(SizeType.Absolute, 36));
            bool fileControlsDriving = key == "LARP_KEYBOARD_DRIVING" && inherited.SavedKeyboardDriving != null;
            var label = TextLabel(fileControlsDriving ? text + "（控制配置）" : text);
            label.Padding = new Padding(10, 0, 0, 0);
            options.Controls.Add(label, 0, row);

            var field = new StyledComboBox {
                Name = key, AccessibleName = text, Enabled = !fileControlsDriving,
                AccessibleDescription = fileControlsDriving ? "由控制配置决定，可在游戏的 F10 控制页修改" : "选择下次启动时使用的值",
                Anchor = AnchorStyles.Left | AnchorStyles.Right,
                Margin = new Padding(5, 0, 6, 0), MaxDropDownItems = 11,
                TabIndex = fields.Count
            };
            string effective = inherited.Inherited(key);
            Choice defaultChoice = Array.Find(choices, choice => choice.Value == effective);
            if (defaultChoice == null)
            {
                // Both buttons can still use a game-selected resolution or
                // its own console preset. A worker count can stay automatic.
                string description = key == "LARP_PRELOAD_THREADS" ? "自动检测" :
                    effective == null ? "游戏主机预设" : effective.Replace("x", " × ");
                defaultChoice = new Choice("", description);
                field.Items.Add(defaultChoice);
            }
            field.Items.AddRange(choices);
            string saved;
            Choice selected = defaultChoice;
            var savedValues = key == DirectStorageKey ? directStorageValues : values;
            if (!fileControlsDriving && savedValues.TryGetValue(key, out saved))
            {
                selected = Array.Find(choices, choice => choice.Value.Equals(saved, StringComparison.OrdinalIgnoreCase));
                if (selected == null)
                {
                    selected = new Choice(saved, "不支持的已保存值");
                    field.Items.Add(selected);
                }
            }
            field.SelectedItem = selected;
            var pending = EditsFor(key);
            field.SelectedIndexChanged += delegate
            {
                var choice = (Choice)field.SelectedItem;
                if (ReferenceEquals(choice, selected)) pending.Remove(key);
                else if (choice != null) pending[key] = choice.Value;
            };
            options.Controls.Add(field, 1, row);
            fields.Add(field, defaultChoice);
        }

        private Dictionary<string, string> EditsFor(string key)
        {
            return key == DirectStorageKey ? directStorageEdits : edits;
        }

        private Control BuildActions()
        {
            var bar = new TableLayoutPanel {
                Dock = DockStyle.Fill, ColumnCount = 4, RowCount = 1,
                Margin = Padding.Empty, Padding = new Padding(21, 12, 21, 11)
            };
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 110));
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100F));
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 87));
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 87));
            bar.RowStyles.Add(new RowStyle(SizeType.Percent, 100F));
            Button reset = LauncherButtons.Create("恢复默认", Pale, Accent, "StartupOptionsRestoreDefaults");
            reset.Click += delegate
            {
                foreach (var field in fields)
                {
                    field.Key.SelectedItem = field.Value;
                    EditsFor(field.Key.Name)[field.Key.Name] = "";
                }
            };
            bar.Controls.Add(reset, 0, 0);

            Button cancel = LauncherButtons.Create("取消", Color.White, Ink, "StartupOptionsCancel");
            cancel.Margin = new Padding(0, 0, 7, 0);
            cancel.DialogResult = DialogResult.Cancel;
            bar.Controls.Add(cancel, 2, 0);
            CancelButton = cancel;

            Button save = LauncherButtons.Create("保存", Accent, Color.White, "StartupOptionsSave");
            save.Click += Save;
            bar.Controls.Add(save, 3, 0);
            AcceptButton = save;
            return bar;
        }

        private void Save(object sender, EventArgs args)
        {
            try
            {
                StartupOptionValues.SaveOverrides(path, edits);
                StartupOptionValues.SaveOverrides(directStoragePath, directStorageEdits);
                DialogResult = DialogResult.OK;
            }
            catch (IOException error) { ShowSaveError(error); }
            catch (UnauthorizedAccessException error) { ShowSaveError(error); }
        }

        private void ShowSaveError(Exception error)
        {
            MessageBox.Show(this, "无法保存启动选项。\n" + error.Message, Text,
                MessageBoxButtons.OK, MessageBoxIcon.Error);
        }

        private static Label TextLabel(string text)
        {
            return new Label {
                Text = text, Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft,
                Margin = Padding.Empty, AutoEllipsis = true
            };
        }

    }
}
