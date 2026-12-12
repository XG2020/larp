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

    private sealed class OptionOverrides
    {
        private readonly string path;
        internal readonly Dictionary<string, string> Values;
        internal readonly Dictionary<string, string> Edits = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        internal OptionOverrides(string directory, string file)
        {
            path = Path.Combine(directory, file);
            Values = Read();
        }

        internal Dictionary<string, string> Read()
        {
            return StartupOptionValues.ReadOverrides(path);
        }

        internal void Save(Func<string, string, bool> remove = null)
        {
            StartupOptionValues.SaveOverrides(path, Edits, remove);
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
        private const string DisplayModeKey = "LARP_DISPLAY_MODE";
        private const string ResolutionKey = "LARP_RESOLUTION";
        private const string DirectStorageKey = "LARP_DSTORAGE_WORKERS";
        private const string ResidencyKey = "LARP_RESIDENCY_ALIAS_POOL";
        private const string AliasSharingKey = "LARP_ALIAS_SHARE";
        private const string FrameGenerationBackendKey = "LARP_FG_BACKEND";

        private readonly OptionOverrides startupOverrides;
        private readonly OptionOverrides extendedOverrides;
        private readonly OptionOverrides ultrawideOverrides;
        private readonly OptionOverrides directStorageOverrides;
        private readonly OptionOverrides residencyOverrides;
        private readonly OptionOverrides aliasSharingOverrides;
        private readonly OptionOverrides streamlineOverrides;
        private readonly OptionOverrides xefgOverrides;
        private readonly StartupOptionValues inherited;
        private readonly string controlDirectory;
        private string keyboardDrivingEdit;
        private readonly bool migratedBackend;
        private readonly Dictionary<ComboBox, Choice> fields = new Dictionary<ComboBox, Choice>();
        private readonly Label guideTitle = TextLabel("");
        private readonly Label guideText = TextLabel("");

        internal StartupOptionsForm(string stateDirectory, string gameDirectory) : base(true, false)
        {
            controlDirectory = stateDirectory;
            startupOverrides = new OptionOverrides(stateDirectory, "startup-options.ini");
            extendedOverrides = new OptionOverrides(stateDirectory, "startup-extra.ini");
            foreach (var option in startupOverrides.Values)
                if (StartupOptionValues.IsExtendedValue(option.Key, option.Value)
                    && !extendedOverrides.Values.ContainsKey(option.Key))
                    extendedOverrides.Values[option.Key] = option.Value;
            ultrawideOverrides = new OptionOverrides(stateDirectory, "ultrawide-options.ini");
            directStorageOverrides = new OptionOverrides(stateDirectory, "directstorage-options.ini");
            residencyOverrides = new OptionOverrides(stateDirectory, "residency-options.ini");
            aliasSharingOverrides = new OptionOverrides(stateDirectory, "alias-sharing-options.ini");
            streamlineOverrides = new OptionOverrides(stateDirectory, "streamline-options.ini");
            string legacyBackend;
            if (streamlineOverrides.Values.TryGetValue(FrameGenerationBackendKey, out legacyBackend)
                && String.Equals(legacyBackend, "ngx", StringComparison.OrdinalIgnoreCase))
            {
                streamlineOverrides.Values[FrameGenerationBackendKey] = "streamline";
                streamlineOverrides.Edits[FrameGenerationBackendKey] = "streamline";
                migratedBackend = true;
            }
            xefgOverrides = new OptionOverrides(stateDirectory, "xefg-options.ini");
            inherited = new StartupOptionValues(stateDirectory, gameDirectory);

            Text = "高级启动设置";
            Name = "StartupOptions";
            Font = new Font("Microsoft YaHei UI", 9.5F);
            AutoScaleDimensions = new SizeF(96F, 96F);
            AutoScaleMode = AutoScaleMode.Dpi;
            StartPosition = FormStartPosition.CenterParent;
            SetContentSize(new Size(630, 540), new Size(490, 388));
            ForeColor = Ink;

            var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 4, BackColor = Canvas };
            layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100F));
            layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 76));
            layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100F));
            layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 102));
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
            var hint = TextLabel(migratedBackend ? "旧 NGX 选择已迁移为 Streamline。保存后，下次启动游戏时生效。" :
                "指向或选中一项即可看说明。保存后，下次启动游戏时生效。");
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
            layout.Controls.Add(BuildGuide(), 0, 2);
            layout.Controls.Add(BuildActions(), 0, 3);
            ShowGuide(LaunchOptionHelp.For(DisplayModeKey));
            BuildChrome();
        }

        private void BuildOptions(TableLayoutPanel options)
        {
            AddHeading(options, "显示");
            AddField(options, DisplayModeKey,
                new Choice("windowed", "窗口"), new Choice("borderless", "无边框全屏"));
            AddField(options, ResolutionKey,
                new Choice("1280x720", "1280 × 720"), new Choice("1664x936", "1664 × 936"),
                new Choice("1920x1080", "1920 × 1080"), new Choice("2560x1440", "2560 × 1440"),
                new Choice("3840x2160", "3840 × 2160"), new Choice("3440x1440", "3440 × 1440"),
                new Choice("3840x1200", "3840 × 1200"), new Choice("5120x1440", "5120 × 1440"),
                new Choice("1280x800", "1280 × 800"), new Choice("1680x1050", "1680 × 1050"),
                new Choice("1920x1200", "1920 × 1200"), new Choice("2560x1600", "2560 × 1600"),
                new Choice("3840x2400", "3840 × 2400"));
            AddField(options, "LARP_HDR", Switches);

            AddHeading(options, "画面效果（实验，需重启游戏）");
            foreach (string key in new[] { "LARP_DEPTH_OF_FIELD", "LARP_VIGNETTE", "LARP_AIM_VIGNETTE", "LARP_DARK_EDGES", "LARP_HEAT_HAZE" })
                AddField(options, key, Switches);

            AddHeading(options, "输入");
            AddField(options, "LARP_CONTROLS",
                new Choice("auto", "默认输入"), new Choice("mnk", "启用键鼠模拟"), new Choice("pad", "禁用键鼠模拟"));
            AddField(options, "LARP_PROMPTS",
                new Choice("auto", "自动识别"), new Choice("xbox", "Xbox"),
                new Choice("playstation", "PlayStation"), new Choice("keys", "键盘（显示实际绑定）"));
            AddField(options, "LARP_DS_TRIGGERS", Switches);
            AddField(options, "LARP_KEYBOARD_DRIVING", Switches);

            AddHeading(options, "性能与加载");
            AddField(options, "LARP_PERF_OVERLAY", new Choice("0", "隐藏"),
                new Choice("mini", "迷你（半透明底）"), new Choice("1", "详细"));
            AddField(options, "LARP_STREAM_BUDGET", new Choice("default", "自动"),
                new Choice("2000", "2000 MB"), new Choice("3000", "3000 MB"), new Choice("4000", "4000 MB"),
                new Choice("5000", "5000 MB"), new Choice("6000", "6000 MB"));
            AddField(options, "LARP_CARD_BUDGET", new Choice("default", "自动"),
                new Choice("4096", "4096 MB"), new Choice("6144", "6144 MB"), new Choice("8192", "8192 MB"),
                new Choice("10240", "10240 MB"), new Choice("12288", "12288 MB"));
            AddField(options, "LARP_PRELOAD_THREADS", ThreadChoices(32,
                new Choice("low", "低"), new Choice("medium", "中"),
                new Choice("high", "高"), new Choice("max", "最大")));
            AddField(options, DirectStorageKey,
                ThreadChoices(64, new Choice("auto", "自动（按可用逻辑处理器）")));

            AddHeading(options, "NVIDIA 兼容性");
            {
                var backends = new List<Choice> {
                    new Choice("", "自动"), new Choice("fsr", "AMD FSR")
                };
                if (StandaloneRuntime.HasBundledStreamline || migratedBackend)
                    backends.Add(new Choice("streamline", "NVIDIA Streamline"));
                if (StandaloneRuntime.HasBundledXeFG)
                    backends.Add(new Choice("xefg", "Intel XeFG（2×）"));
                AddField(options, FrameGenerationBackendKey, backends.ToArray());
            }
            AddField(options, ResidencyKey, Switches);
            AddField(options, AliasSharingKey,
                new Choice("", "自动"), new Choice("0", "独立分配"));
            AddField(options, "LARP_MFG_UNLOCKER", Switches);
        }

        private Control BuildGuide()
        {
            var guide = new TableLayoutPanel {
                Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 2, BackColor = Pale,
                Margin = new Padding(21, 4, 21, 0), Padding = new Padding(10, 4, 10, 5)
            };
            guide.RowStyles.Add(new RowStyle(SizeType.Absolute, 25));
            guide.RowStyles.Add(new RowStyle(SizeType.Percent, 100F));
            guideTitle.Name = "StartupOptionGuideTitle";
            guideTitle.Font = new Font(Font.FontFamily, 10F, FontStyle.Bold);
            guideTitle.ForeColor = Navy;
            guideText.Name = "StartupOptionGuideText";
            guideText.ForeColor = Muted;
            guideText.TextAlign = ContentAlignment.TopLeft;
            guideText.AutoEllipsis = false;
            guide.Controls.Add(guideTitle, 0, 0);
            guide.Controls.Add(guideText, 0, 1);
            return guide;
        }

        private void ShowGuide(LaunchOptionHelp.Entry help)
        {
            guideTitle.Text = help.Title;
            guideText.Text = help.Description;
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

        private void AddField(TableLayoutPanel options, string key, params Choice[] choices)
        {
            int row = options.RowCount++;
            options.RowStyles.Add(new RowStyle(SizeType.Absolute, 36));
            LaunchOptionHelp.Entry help = LaunchOptionHelp.For(key);
            bool fileControlsDriving = key == "LARP_KEYBOARD_DRIVING";
            var label = TextLabel(help.Title);
            label.Padding = new Padding(10, 0, 0, 0);
            options.Controls.Add(label, 0, row);

            var field = new StyledComboBox {
                Name = key, AccessibleName = help.Title,
                AccessibleDescription = help.Description,
                Anchor = AnchorStyles.Left | AnchorStyles.Right,
                Margin = new Padding(5, 0, 6, 0), MaxDropDownItems = 11,
                TabIndex = fields.Count
            };
            EventHandler explain = delegate { ShowGuide(help); };
            field.Enter += explain;
            field.MouseEnter += explain;
            label.MouseEnter += explain;
            string effective = inherited.Inherited(key);
            Choice inheritedChoice = Array.Find(choices, choice => choice.Value == effective);
            bool displayOption = key == DisplayModeKey || key == ResolutionKey;
            Choice defaultChoice = displayOption ? null : inheritedChoice;
            if (effective == null && (key == "LARP_STREAM_BUDGET" || key == "LARP_CARD_BUDGET"))
                defaultChoice = Array.Find(choices, choice => choice.Value == "default");
            if (defaultChoice == null)
            {
                // Both buttons can still use a game-selected resolution or
                // its own console preset. A worker count can stay automatic.
                string description = key == "LARP_PRELOAD_THREADS" ? "自动检测" :
                    effective == null ? "自动" : effective.Replace("x", " × ");
                if (displayOption && effective != null)
                    description = "自动（" + (inheritedChoice == null ? description : inheritedChoice.ToString()) + "）";
                defaultChoice = new Choice("", description);
                field.Items.Add(defaultChoice);
            }
            field.Items.AddRange(choices);
            string saved;
            Choice selected = defaultChoice;
            var extra = ExtraOverridesFor(key);
            var savedValues = extra != null && extra.Values.ContainsKey(key)
                ? extra.Values : OverridesFor(key).Values;
            if (extendedOverrides.Values.ContainsKey(key)) savedValues = extendedOverrides.Values;
            if (!fileControlsDriving && savedValues.TryGetValue(key, out saved))
            {
                selected = Array.Find(choices, choice => choice.Value.Equals(saved, StringComparison.OrdinalIgnoreCase));
                if (selected == null)
                {
                    bool customBudget = (key == "LARP_STREAM_BUDGET" || key == "LARP_CARD_BUDGET")
                        && StartupOptionValues.Budget(saved) != null;
                    selected = new Choice(saved, customBudget ? saved + " MB（自定义）" : "不支持的已保存值");
                    field.Items.Add(selected);
                }
            }
            field.SelectedItem = selected;
            field.SelectedIndexChanged += delegate
            {
                var choice = (Choice)field.SelectedItem;
                if (choice != null)
                    RecordEdit(key, ReferenceEquals(choice, selected) ? null : choice.Value);
            };
            options.Controls.Add(field, 1, row);
            fields.Add(field, defaultChoice);
        }

        private OptionOverrides OverridesFor(string key)
        {
            if (StartupOptionValues.IsExtendedValue(key, "")) return extendedOverrides;
            switch (key)
            {
                case DirectStorageKey: return directStorageOverrides;
                case ResidencyKey: return residencyOverrides;
                case AliasSharingKey: return aliasSharingOverrides;
                case FrameGenerationBackendKey: return streamlineOverrides;
                default: return startupOverrides;
            }
        }

        private OptionOverrides ExtraOverridesFor(string key)
        {
            switch (key)
            {
                case ResolutionKey: return ultrawideOverrides;
                case FrameGenerationBackendKey: return xefgOverrides;
                case "LARP_PERF_OVERLAY": return extendedOverrides;
                default: return null;
            }
        }

        private void RecordEdit(string key, string value)
        {
            if (key == "LARP_KEYBOARD_DRIVING") {
                keyboardDrivingEdit = value == null ? null : value.Length == 0 ? "1" : value;
                return;
            }
            var edits = OverridesFor(key).Edits;
            if (key == ResolutionKey)
            {
                if (value == null) extendedOverrides.Edits.Remove(key);
                else extendedOverrides.Edits[key] = StartupOptionValues.IsExtendedValue(key, value) ? value : "";
                if (value != null && StartupOptionValues.IsExtendedValue(key, value))
                {
                    edits.Remove(key);
                    ultrawideOverrides.Edits.Remove(key);
                    return;
                }
            }
            bool useExtraOverride = (key == ResolutionKey && StartupOptionValues.IsNativeUltrawide(value))
                || (key == FrameGenerationBackendKey && value == "xefg")
                || (key == "LARP_PERF_OVERLAY" && value == "mini");
            // Keep the legacy option file readable by older launchers sharing this profile.
            if (value == null || useExtraOverride) edits.Remove(key);
            else edits[key] = value;

            var extra = ExtraOverridesFor(key);
            if (extra == null) return;
            if (value == null) extra.Edits.Remove(key);
            else extra.Edits[key] = useExtraOverride ? value : "";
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
                    field.Key.SelectedItem = field.Key.Name == "LARP_KEYBOARD_DRIVING"
                        ? Array.Find(Switches, choice => choice.Value == "1") : field.Value;
                    RecordEdit(field.Key.Name, "");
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
                if (keyboardDrivingEdit != null) StartupOptionValues.SaveKeyboardDriving(controlDirectory, keyboardDrivingEdit);
                // Write the new file before removing intermediate 1.1.20 values
                // from the old file. Cancelling the dialog never migrates data.
                var existingExtended = extendedOverrides.Read();
                foreach (var option in startupOverrides.Read())
                    if (StartupOptionValues.IsExtendedValue(option.Key, option.Value)
                        && !existingExtended.ContainsKey(option.Key) && !extendedOverrides.Edits.ContainsKey(option.Key))
                        extendedOverrides.Edits[option.Key] = option.Value;
                extendedOverrides.Save();
                SaveDisplayOverrides();
                directStorageOverrides.Save();
                residencyOverrides.Save();
                aliasSharingOverrides.Save();
                streamlineOverrides.Save();
                xefgOverrides.Save();
                DialogResult = DialogResult.OK;
            }
            catch (IOException error) { ShowSaveError(error); }
            catch (UnauthorizedAccessException error) { ShowSaveError(error); }
        }

        private void SaveDisplayOverrides()
        {
            string size;
            if (!ultrawideOverrides.Edits.TryGetValue(ResolutionKey, out size) &&
                !ultrawideOverrides.Read().TryGetValue(ResolutionKey, out size))
            {
                startupOverrides.Read().TryGetValue(ResolutionKey, out size);
                size = (size ?? "").ToLowerInvariant();
                if (StartupOptionValues.IsNativeUltrawide(size))
                    ultrawideOverrides.Edits[ResolutionKey] = size;
            }

            // Save a new ultrawide value before removing its old assignment.
            // Keep any standard resolution for old releases.
            bool wide = StartupOptionValues.IsNativeUltrawide((size ?? "").ToLowerInvariant());
            if (wide) ultrawideOverrides.Save();
            startupOverrides.Save((key, value) => StartupOptionValues.IsExtendedValue(key, value.ToLowerInvariant())
                || (key.Equals(ResolutionKey, StringComparison.OrdinalIgnoreCase)
                    && StartupOptionValues.IsNativeUltrawide(value.ToLowerInvariant())));
            if (!wide) ultrawideOverrides.Save();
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
