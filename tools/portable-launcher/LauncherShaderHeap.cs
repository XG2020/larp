using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading.Tasks;

internal static class LauncherShaderHeap
{
    private const int ErrorCancelled = 1223;

    internal static void Apply(string runtime, int heapMiB)
    {
        if (heapMiB == 0) return;
        if (heapMiB != 1024 && heapMiB != 2048)
            throw new IOException("NVIDIA 着色器堆请选择 1024 MiB 或 2048 MiB。");

        string executable = Path.Combine(Path.GetFullPath(runtime), "bin", "larp.exe");
        if (!File.Exists(executable))
            throw new IOException("运行目录缺少 bin\\larp.exe。请重新准备便携版运行文件。");
        if (Query(executable) == heapMiB) return;

        SetElevated(executable, heapMiB);

        int applied;
        try { applied = Query(executable); }
        catch (IOException error)
        {
            throw new IOException("设置程序已运行，但无法确认 NVIDIA 着色器堆。\r\n" + error.Message, error);
        }
        if (applied != heapMiB)
            throw new IOException(String.Format(CultureInfo.InvariantCulture,
                "NVIDIA 驱动仍报告 {0} MiB，预期为 {1} MiB。\r\n"
                + "请在运行目录的 bin 下执行 .\\larp.exe nv-profile 核对驱动配置。",
                applied, heapMiB));
    }

    private static int Query(string executable)
    {
        var start = new ProcessStartInfo(executable, "nv-profile --heap-mib") {
            WorkingDirectory = Path.GetDirectoryName(executable),
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8
        };
        try
        {
            using (Process process = Process.Start(start))
            {
                if (process == null) throw new IOException("无法启动 NVIDIA 着色器堆查询。");
                Task<string> errors = process.StandardError.ReadToEndAsync();
                string output = process.StandardOutput.ReadToEnd().Trim();
                process.WaitForExit();
                string detail = errors.GetAwaiter().GetResult().Trim();
                if (process.ExitCode != 0)
                    throw new IOException(String.Format(CultureInfo.InvariantCulture,
                        "无法读取 NVIDIA 着色器堆（退出代码 {0}）。请确认已安装 NVIDIA 显卡驱动。{1}",
                        process.ExitCode, detail.Length == 0 ? "" : "\r\n" + detail));
                int heap;
                if (!Int32.TryParse(output, NumberStyles.None, CultureInfo.InvariantCulture, out heap))
                    throw new IOException("无法识别 NVIDIA 着色器堆查询结果。请确认正在使用本版运行文件。");
                return heap;
            }
        }
        catch (Win32Exception error)
        {
            throw new IOException("无法启动 NVIDIA 着色器堆查询。\r\n" + error.Message, error);
        }
    }

    private static void SetElevated(string executable, int heapMiB)
    {
        string arguments = "nv-profile --mb " + heapMiB.ToString(CultureInfo.InvariantCulture);
        var start = new ProcessStartInfo(executable, arguments) {
            WorkingDirectory = Path.GetDirectoryName(executable),
            UseShellExecute = true,
            Verb = "runas",
            WindowStyle = ProcessWindowStyle.Hidden
        };
        try
        {
            using (Process process = Process.Start(start))
            {
                if (process == null) throw new IOException("无法启动管理员着色器堆设置。");
                process.WaitForExit();
                if (process.ExitCode != 0)
                    throw new IOException(String.Format(CultureInfo.InvariantCulture,
                        "NVIDIA 着色器堆设置失败（退出代码 {0}）。\r\n"
                        + "请在运行目录的 bin 下用管理员 PowerShell 执行 .\\larp.exe {1} 查看详情。",
                        process.ExitCode, arguments));
            }
        }
        catch (Win32Exception error)
        {
            if (error.NativeErrorCode == ErrorCancelled)
                throw new IOException("已取消管理员授权。修改 NVIDIA 着色器堆需要管理员权限。", error);
            throw new IOException("无法以管理员身份启动 NVIDIA 着色器堆设置。\r\n" + error.Message, error);
        }
    }
}
