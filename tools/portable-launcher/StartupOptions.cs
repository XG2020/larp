using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;

internal static class StartupOptionsDialog
{
    internal static void ShowFor(IWin32Window owner, string stateDirectory)
    {
        using (var dialog = new StartupOptionsForm(stateDirectory))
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

    private sealed class StartupOptionsForm : Form
    {
        private static readonly Color Canvas = Color.FromArgb(242, 246, 251);
        private static readonly Color Ink = Color.FromArgb(22, 33, 54);
        private static readonly Color Muted = Color.FromArgb(70, 89, 112);
        private static readonly Color Navy = Color.FromArgb(23, 35, 57);
        private static readonly Color Accent = Color.FromArgb(37, 83, 190);
        private static readonly Color Pale = Color.FromArgb(231, 239, 252);
        private static readonly Choice[] Switches = { new Choice("1", "开启"), new Choice("0", "关闭") };

        private readonly string path;
        private readonly Dictionary<string, string> values;
        private readonly List<ComboBox> fields = new List<ComboBox>();

        internal StartupOptionsForm(string stateDirectory)
        {
            path = Path.Combine(stateDirectory, "startup-options.ini");
            values = ReadOptions(path);

            Text = "Larp 启动选项";
            Name = "StartupOptions";
            Font = new Font("Microsoft YaHei UI", 9.5F);
            AutoScaleDimensions = new SizeF(96F, 96F);
            AutoScaleMode = AutoScaleMode.Dpi;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(630, 550);
            MinimumSize = SizeFromClientSize(new Size(490, 355));
            BackColor = Canvas;
            ForeColor = Ink;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;

            var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3 };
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
            var hint = TextLabel("选项在下次启动时生效。选择“跟随默认”会沿用现有设置。");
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
                new Choice("auto", "跟随系统"), new Choice("0", "浅色"), new Choice("1", "深色"));

            AddHeading(options, "输入");
            AddField(options, "LARP_CONTROLS", "输入方式",
                new Choice("auto", "自动切换"), new Choice("mnk", "键盘和鼠标"), new Choice("pad", "手柄"));
            AddField(options, "LARP_PROMPTS", "按键提示样式",
                new Choice("auto", "自动识别"), new Choice("xbox", "Xbox"),
                new Choice("playstation", "PlayStation"), new Choice("keys", "键盘"));
            AddField(options, "LARP_DS_TRIGGERS", "DualSense 自适应扳机", Switches);
            AddField(options, "LARP_KEYBOARD_DRIVING", "键盘驾驶", Switches);

            AddHeading(options, "性能与加载");
            AddField(options, "LARP_PERF_OVERLAY", "启动时显示性能面板", Switches);
            AddField(options, "LARP_NO_ADVISOR", "启动时显示配置提醒",
                new Choice("0", "开启"), new Choice("1", "关闭"));
            var workers = new List<Choice> {
                new Choice("low", "低"), new Choice("medium", "中"),
                new Choice("high", "高"), new Choice("max", "最大")
            };
            for (int number = 1; number <= 32; number++)
            {
                string count = number.ToString(CultureInfo.InvariantCulture);
                workers.Add(new Choice(count, count + " 个线程"));
            }
            AddField(options, "LARP_PRELOAD_THREADS", "预编译线程", workers.ToArray());
            AddField(options, "LARP_PIPELINE_WAIT_MS", "管线等待时间上限",
                new Choice("0", "关闭"), new Choice("4", "4 毫秒"), new Choice("8", "8 毫秒"),
                new Choice("16", "16 毫秒"), new Choice("32", "32 毫秒"));

            AddHeading(options, "NVIDIA 兼容性");
            AddField(options, "LARP_MFG_UNLOCKER", "多帧生成解锁器（MFG）", Switches);
            AddField(options, "LARP_CVV", "CPU 可见显存（CVV）", Switches);
        }

        private static void AddHeading(TableLayoutPanel options, string text)
        {
            int row = options.RowCount++;
            options.RowStyles.Add(new RowStyle(SizeType.Absolute, 38));
            var heading = TextLabel(text);
            heading.BackColor = Navy;
            heading.ForeColor = Color.White;
            heading.Margin = new Padding(0, 8, 0, 0);
            heading.Padding = new Padding(10, 0, 0, 0);
            options.Controls.Add(heading, 0, row);
            options.SetColumnSpan(heading, 2);
        }

        private void AddField(TableLayoutPanel options, string key, string text, params Choice[] choices)
        {
            int row = options.RowCount++;
            options.RowStyles.Add(new RowStyle(SizeType.Absolute, 36));
            var label = TextLabel(text);
            label.Padding = new Padding(10, 0, 0, 0);
            options.Controls.Add(label, 0, row);

            var field = new ComboBox {
                Name = key, AccessibleName = text, AccessibleDescription = "选择下次启动时使用的值",
                DropDownStyle = ComboBoxStyle.DropDownList, Anchor = AnchorStyles.Left | AnchorStyles.Right,
                Margin = new Padding(5, 0, 6, 0), MaxDropDownItems = 11,
                BackColor = Color.White, ForeColor = Ink, TabIndex = fields.Count
            };
            field.Items.Add(new Choice("", "跟随默认"));
            field.Items.AddRange(choices);
            string saved;
            field.SelectedIndex = 0;
            if (values.TryGetValue(key, out saved))
            {
                for (int index = 0; index < choices.Length; index++)
                {
                    if (!String.Equals(choices[index].Value, saved, StringComparison.OrdinalIgnoreCase)) continue;
                    field.SelectedIndex = index + 1;
                    break;
                }
            }
            options.Controls.Add(field, 1, row);
            fields.Add(field);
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
            Button reset = ActionButton("StartupOptionsRestoreDefaults", "恢复默认", Pale, Accent);
            reset.Click += delegate
            {
                foreach (ComboBox field in fields) field.SelectedIndex = 0;
            };
            bar.Controls.Add(reset, 0, 0);

            Button cancel = ActionButton("StartupOptionsCancel", "取消", Color.White, Ink);
            cancel.Margin = new Padding(0, 0, 7, 0);
            cancel.DialogResult = DialogResult.Cancel;
            bar.Controls.Add(cancel, 2, 0);
            CancelButton = cancel;

            Button save = ActionButton("StartupOptionsSave", "保存", Accent, Color.White);
            save.Click += Save;
            bar.Controls.Add(save, 3, 0);
            AcceptButton = save;
            return bar;
        }

        private void Save(object sender, EventArgs args)
        {
            var text = new StringBuilder();
            foreach (ComboBox field in fields)
            {
                var choice = (Choice)field.SelectedItem;
                if (choice.Value.Length != 0)
                    text.Append(field.Name).Append('=').Append(choice.Value).Append('\n');
            }
            try
            {
                if (text.Length != 0 || File.Exists(path))
                    LauncherFiles.WriteText(path, text.ToString());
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

        private static Dictionary<string, string> ReadOptions(string path)
        {
            var result = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            if (!File.Exists(path)) return result;
            foreach (string line in File.ReadLines(path, Encoding.UTF8))
            {
                int separator = line.IndexOf('=');
                if (separator > 0)
                    result[line.Substring(0, separator).Trim()] = line.Substring(separator + 1).Trim();
            }
            return result;
        }

        private static Label TextLabel(string text)
        {
            return new Label {
                Text = text, Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft,
                Margin = Padding.Empty, AutoEllipsis = true
            };
        }

        private static Button ActionButton(string name, string text, Color background, Color foreground)
        {
            var button = new Button {
                Name = name, Text = text, Dock = DockStyle.Fill, Margin = Padding.Empty,
                FlatStyle = FlatStyle.Flat, BackColor = background, ForeColor = foreground,
                UseVisualStyleBackColor = false
            };
            button.FlatAppearance.BorderSize = 0;
            return button;
        }
    }
}
