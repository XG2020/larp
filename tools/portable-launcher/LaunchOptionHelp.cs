using System.Collections.Generic;

internal static class LaunchOptionHelp
{
    internal sealed class Entry
    {
        internal readonly string Title;
        internal readonly string Description;

        internal Entry(string title, string description)
        {
            Title = title;
            Description = description;
        }
    }

    private const string KeepDriver = "游戏能正常运行就选这一档，保持驱动当前值。";
    private const string SmallerHeap = "日志提示堆过小时，8–10 GB 显存先试这一档。";
    private const string LargerHeap = "日志提示堆过小时，12 GB 及以上显存可以试这一档。";

    internal static readonly string[,] ShaderHeapGuide = {
        { "用途", "这是 NVIDIA 驱动给游戏着色器使用的空间。着色器是显卡用来绘制画面的程序。通常在日志明确提示堆过小时才需要调整。" },
        { "驱动当前设置", KeepDriver + " 之前写入驱动的档位也会继续使用。" },
        { "1024 MiB（约 1 GB）", SmallerHeap },
        { "2048 MiB（约 2 GB）", LargerHeap + " 显存紧张时，优先用能正常运行的较小档。" },
        { "管理员确认", "选数字档后点启动，只有驱动当前值不同时才会弹出管理员确认。写入的值会保存在驱动里。取消确认会停止本次启动。" }
    };

    private static readonly Dictionary<string, Entry> Advanced = new Dictionary<string, Entry> {
        { "LARP_DISPLAY_MODE", new Entry("显示模式",
            "游戏中用 Alt + Enter 切换窗口和无边框全屏。没有启动覆盖时会记住下次启动游戏的模式。这里指定的模式优先。") },
        { "LARP_RESOLUTION", new Entry("输出分辨率",
            "F10 支持标准和 16:10 分辨率，以及 3440 × 1440、3840 × 1200、5120 × 1440 三档原生 SDR 超宽。自动模式下可在 F10 更改，重启游戏后生效；这里指定的分辨率优先。") },
        { "LARP_HDR", new Entry("HDR10",
            "让支持 HDR 的屏幕显示更丰富的亮暗。屏幕支持且 Windows 里已打开 HDR 时再开启。普通屏幕选「关闭」。") },
        { "LARP_DEPTH_OF_FIELD", new Entry("景深（实验）",
            "关闭后跳过景深模糊，远近画面保持清晰。属于实验选项，保存后需重启游戏才能生效。") },
        { "LARP_VIGNETTE", new Entry("暗角（实验）",
            "关闭后不再压暗画面四角，最终画面处理可能略慢。属于实验选项，保存后需重启游戏才能生效。") },
        { "LARP_AIM_VIGNETTE", new Entry("瞄准与速度暗角（实验）",
            "关闭瞄准或高速移动时的暗角，同时保持原曝光。仅支持零售版 1.0.2.1，保存后需重启游戏才能生效。") },
        { "LARP_DARK_EDGES", new Entry("屏幕边缘变暗（实验）",
            "关闭画面上下及两侧的变暗效果。此项仍属部分实验支持；出现方块时请重新开启。保存后需重启游戏才能生效。") },
        { "LARP_HEAT_HAZE", new Entry("热浪扭曲（实验）",
            "关闭热浪造成的扭曲，保留天空和大气效果。属于实验选项，保存后需重启游戏才能生效。") },
        { "LARP_STRETCH", new Entry("拉伸画面",
            "屏幕和游戏画面比例不同时，开启会拉满画面，关闭可保留原比例。原生超宽使用居中 HUD 时，过场的上下黑边会延伸到两侧。") },
        { "LARP_DARK_TITLE", new Entry("窗口标题栏主题",
            "只改游戏窗口顶栏的颜色。平时选「系统主题」随 Windows 明暗变化。想固定深色就选「深色」，想保留游戏原样就选「窗口原主题」。") },
        { "LARP_CONTROLS", new Entry("键鼠模拟",
            "启用后可用键盘和鼠标模拟手柄操作，真实手柄仍可接入。禁用时只使用真实手柄。默认模式允许手柄与键鼠同时使用。具体按键和驾驶模式可在 F10 的键位设置中调整。") },
        { "LARP_PROMPTS", new Entry("按键提示样式",
            "决定屏幕上出现键盘按键、Xbox 或 PlayStation 图标。「自动识别」在启动时选一次。提示看不习惯时可以手动指定。") },
        { "LARP_DS_TRIGGERS", new Entry("DualSense 自适应扳机",
            "让兼容的 PS5 手柄在扣动 L2 或 R2 时产生阻力或反馈。喜欢扳机反馈可以开，想让扳机轻一点就关。") },
        { "LARP_KEYBOARD_DRIVING", new Entry("键盘驾驶",
            "开启后，驾驶位可用 W 和 S 加速、刹车。与 F10 键位设置使用同一个选项，保留其余按键。保存后下次启动游戏采用新值。") },
        { "LARP_PERF_OVERLAY", new Entry("启动时显示性能面板",
            "可选隐藏、半透明底的单行迷你面板或详细面板。游戏中按 F9 循环切换。判断游戏实际跑得多快，先看基础帧率。") },
        { "LARP_STREAM_BUDGET", new Entry("纹理与几何预算（MB）",
            "限制游戏用于纹理和几何细节的目标预算。指定数字优先于主启动页和 F10；自动模式按游戏内预算运行。保存后需重启游戏才能生效。") },
        { "LARP_CARD_BUDGET", new Entry("显存预算（MB）",
            "限制兼容层使用的显存预算，适合显卡还被其他程序占用时调整。自动模式按当前预算运行。可用正整数 1–1048576，保存后需重启游戏才能生效。") },
        { "LARP_NO_ADVISOR", new Entry("启动时显示配置提醒",
            "启动时提示着色器堆或内存速度可能需要检查。平时建议开启，确认过配置后可以关闭这些提醒。") },
        { "LARP_PRELOAD_THREADS", new Entry("着色器与管线预编译线程数",
            "管同时用多少 CPU 线程准备画面效果。通常选「自动检测」，它会考虑处理器和内存。编译时电脑卡或内存紧张，可以试「低」。") },
        { "LARP_DSTORAGE_WORKERS", new Entry("DirectStorage 线程数",
            "管同时用多少线程读取和解压游戏资源。通常先选自动。进场或加载时 CPU 很忙、内存紧张，可以试更少的线程再对照。") },
        { "LARP_PIPELINE_WAIT_MS", new Entry("管线等待时间上限",
            "某个效果第一次出现时，游戏可能要等它编译。平时选「默认等待方式」。遇到这类卡顿可先试 8 毫秒，个别效果可能短暂少画一帧。") },
        { "LARP_RESIDENCY_ALIAS_POOL", new Entry("低显存驻留（实验）",
            "让 Windows 上的 NVIDIA 独显优先保留画面缓冲，适用于显存预算低于 10 GiB 的设备。平时关闭，久玩后持续掉帧再开关对照。") },
        { "LARP_ALIAS_SHARE", new Entry("渲染缓冲共享（实验）",
            "自动会按显卡的显存预算决定是否共享。遇到异常色边或闪点时，可以用「独立分配」对照，显存用量可能增加。保存后需重启游戏才能生效。") },
        { "LARP_FG_BACKEND", new Entry("帧生成后端",
            "选择后下次启动游戏时生效。DLSS 补帧使用 Streamline，旧 NGX 选择会自动迁移。FSR 和 Streamline 可在 F10 开启帧生成。选择 Intel XeFG 后，启动时启用固定 2×，并由 XeLL 提供低延迟；更改后端或倍数需重启游戏。") },
        { "LARP_MFG_UNLOCKER", new Entry("多帧生成解锁器（MFG）",
            "提供更多 DLSS 补帧倍数。RTX 40 系列需运行库支持，RTX 50 系列可先用驱动自带倍率。平时关闭，需要时开启并重启游戏，再到 F10 选倍率。") },
        { "LARP_CVV", new Entry("CPU 可见显存（CVV）",
            "让 CPU 直接把部分数据写入显存。需要 NVIDIA 独显开启可调整大小的 BAR（Resizable BAR），适用于系统缺少原生直传的情况。平时关闭。") }
    };

    internal static string ShaderHeapHint(int sizeMiB)
    {
        if (sizeMiB == 1024) return SmallerHeap;
        if (sizeMiB == 2048) return LargerHeap;
        return KeepDriver;
    }

    internal static Entry For(string key)
    {
        return Advanced[key];
    }

    internal static string[,] Rows(params string[] keys)
    {
        var rows = new string[keys.Length, 2];
        for (int index = 0; index < keys.Length; index++)
        {
            Entry entry = For(keys[index]);
            rows[index, 0] = entry.Title;
            rows[index, 1] = entry.Description;
        }
        return rows;
    }
}
