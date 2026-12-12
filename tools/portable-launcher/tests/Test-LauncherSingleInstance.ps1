[CmdletBinding()]
param([string]$LauncherExe)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$scratch = [IO.Directory]::CreateDirectory((Join-Path $root ('LarpSingleInstance-' + [guid]::NewGuid().ToString('N')))).FullName
try {
    $source = Join-Path $scratch 'SingleInstanceProbe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows.Forms;

internal static class SingleInstanceProbe
{
    private static int checks;
    private static string testedAssembly = "";
    private static void Check(bool value, string message)
    {
        checks++;
        if (!value) throw new InvalidOperationException(message);
    }
    private static void Wait(Func<bool> condition, string message)
    {
        var limit = Stopwatch.StartNew();
        while (!condition())
        {
            if (limit.ElapsedMilliseconds > 10000) throw new InvalidOperationException(message);
            Thread.Sleep(25);
        }
    }
    private static Process Start(string exe, string key, string folder, string mode)
    {
        Directory.CreateDirectory(folder);
        return Process.Start(new ProcessStartInfo {
            FileName = exe, UseShellExecute = false, CreateNoWindow = true,
            Arguments = "--child " + LauncherFiles.QuoteArgument(key) + " "
                + LauncherFiles.QuoteArgument(folder) + " " + mode + " " + LauncherFiles.QuoteArgument(testedAssembly)
        });
    }
    private static string Read(string path)
    {
        try { return File.ReadAllText(path); } catch (IOException) { return ""; }
    }
    private static void Stop(Process process, string folder)
    {
        File.WriteAllText(Path.Combine(folder, "quit"), "");
        if (!process.WaitForExit(5000)) { process.Kill(); process.WaitForExit(); }
    }
    private static bool WaitSecond(Process process)
    {
        bool exited = process.WaitForExit(5000);
        if (!exited) { process.Kill(); process.WaitForExit(); }
        return exited;
    }
    [STAThread]
    public static int Main(string[] args)
    {
        try
        {
            if (args[0] == "--child") return Child(args[1], args[2], args[3], args[4]);
            testedAssembly = args.Length > 1 ? args[1] : "";
            Run(args[0]);
            Console.WriteLine("PASS " + checks + " real multiprocess single-instance, restore, startup and crash-recovery checks");
            return 0;
        }
        catch (Exception error) { Console.Error.WriteLine(error); return 1; }
    }
    private static int Child(string key, string folder, string mode, string assemblyPath)
    {
        Assembly tested = assemblyPath.Length == 0 ? Assembly.GetExecutingAssembly() : Assembly.LoadFrom(assemblyPath);
        const BindingFlags HiddenStatic = BindingFlags.Static | BindingFlags.NonPublic;
        const BindingFlags HiddenInstance = BindingFlags.Instance | BindingFlags.NonPublic;
        Type gateType = tested.GetType("LauncherSingleInstance", true);
        Type launcherType = tested.GetType("Launcher", true);
        using (var instance = (IDisposable)gateType.GetMethod("Enter", HiddenStatic, null, new[] { typeof(string) }, null).Invoke(null, new object[] { key }))
        {
            if (!(bool)gateType.GetProperty("IsPrimary", HiddenInstance).GetValue(instance, null))
            {
                File.WriteAllText(Path.Combine(folder, "secondary"), "");
                return 0;
            }
            File.WriteAllText(Path.Combine(folder, "owner"), Process.GetCurrentProcess().Id.ToString());
            if (mode == "slow") Thread.Sleep(800);
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var form = (Form)Activator.CreateInstance(launcherType, HiddenInstance, null, new object[] { Path.Combine(folder, "profile-home") }, null))
            {
                int activated = 0;
                form.Text = "Changed title: " + Guid.NewGuid().ToString();
                Action restore = delegate {
                    launcherType.GetMethod("RestoreWindow", HiddenInstance).Invoke(form, null);
                    activated++;
                    var tray = (NotifyIcon)launcherType.GetField("tray", HiddenInstance).GetValue(form);
                    File.WriteAllText(Path.Combine(folder, "activated"), activated + ":" + form.Visible + ":" + form.WindowState + ":" + tray.Visible);
                };
                gateType.GetMethod("Attach", HiddenInstance).Invoke(instance, new object[] { form, restore });
                form.Shown += delegate {
                    if (mode == "hidden") form.Hide();
                    if (mode == "minimized") form.WindowState = FormWindowState.Minimized;
                    File.WriteAllText(Path.Combine(folder, "ready"), "");
                };
                using (var timer = new System.Windows.Forms.Timer { Interval = 30 })
                {
                    timer.Tick += delegate {
                        if (File.Exists(Path.Combine(folder, "quit")))
                        {
                            launcherType.GetField("explicitExit", HiddenInstance).SetValue(form, true);
                            form.Close();
                        }
                    };
                    timer.Start();
                    Application.Run(form);
                }
            }
        }
        return 0;
    }
    private static void Run(string root)
    {
        string exe = Assembly.GetExecutingAssembly().Location;
        string copy = Path.Combine(root, "renamed-launcher.exe");
        File.Copy(exe, copy);
        string key = "test-" + Guid.NewGuid().ToString("N");
        foreach (string mode in new[] { "hidden", "minimized", "slow" })
        {
            string ownerFolder = Path.Combine(root, mode + "-owner");
            using (var owner = Start(exe, key, ownerFolder, mode))
            {
                try
                {
                    Wait(() => File.Exists(Path.Combine(ownerFolder, mode == "slow" ? "owner" : "ready")), "Primary never acquired its instance or created its window.");
                    string secondFolder = Path.Combine(root, mode + "-secondary");
                    using (var second = Start(copy, key, secondFolder, "normal"))
                    {
                        Check(WaitSecond(second), "Repeated launch did not exit promptly.");
                        Check(second.ExitCode == 0 && File.Exists(Path.Combine(secondFolder, "secondary")), "Repeated launch became a primary.");
                        Check(!Directory.Exists(Path.Combine(secondFolder, "profile-home")), "Repeated launch initialized a separate launcher profile.");
                    }
                    Wait(() => Read(Path.Combine(ownerFolder, "activated")).EndsWith(":True:Normal:False"), "Existing hidden/minimized/starting launcher was not restored; activation must hide the tray icon.");
                    Check(!owner.HasExited, "Activation terminated the original launcher.");
                    Check(!File.Exists(Path.Combine(ownerFolder, "quit")), "Activation requested an exit.");
                }
                finally { Stop(owner, ownerFolder); }
                Check(owner.ExitCode == 0, "Clean launcher shutdown failed.");
            }
        }
        string killedFolder = Path.Combine(root, "killed-owner");
        using (var killed = Start(exe, key, killedFolder, "normal"))
        {
            try
            {
                Wait(() => File.Exists(Path.Combine(killedFolder, "ready")), "Crash fixture never became ready.");
                killed.Kill(); killed.WaitForExit();
            }
            finally { if (!killed.HasExited) { killed.Kill(); killed.WaitForExit(); } }
        }
        string recoveryFolder = Path.Combine(root, "recovered-owner");
        using (var recovered = Start(copy, key, recoveryFolder, "hidden"))
        {
            try
            {
                Wait(() => File.Exists(Path.Combine(recoveryFolder, "ready")), "A crashed owner left the launcher locked.");
                Check(File.Exists(Path.Combine(recoveryFolder, "owner")), "Crash recovery did not acquire the singleton.");
                string secondFolder = Path.Combine(root, "recovery-secondary");
                using (var second = Start(exe, key, secondFolder, "normal"))
                {
                    Check(WaitSecond(second) && second.ExitCode == 0 && File.Exists(Path.Combine(secondFolder, "secondary")), "Recovered launcher did not retain exclusive ownership.");
                }
                Wait(() => Read(Path.Combine(recoveryFolder, "activated")).EndsWith(":True:Normal:False"), "Recovered launcher could not be restored.");
            }
            finally { Stop(recovered, recoveryFolder); }
            Check(recovered.ExitCode == 0, "Recovered launcher shutdown failed.");
        }
        Check(!String.IsNullOrWhiteSpace(LauncherBranding.Title), "Single-instance behavior must retain dynamic branding.");
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $sources = @(Get-ChildItem -LiteralPath (Split-Path $PSScriptRoot -Parent) -File -Filter '*.cs' | Sort-Object Name | Select-Object -ExpandProperty FullName)
    $runner = Join-Path $scratch 'SingleInstanceProbe.exe'
    & $compiler /nologo /langversion:5 /codepage:65001 /platform:x64 /target:exe /main:SingleInstanceProbe /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/out:$runner" @sources $source
    if ($LASTEXITCODE) { throw 'Single-instance source fixture compilation failed.' }
    if ($LauncherExe) { $artifact = (Resolve-Path -LiteralPath $LauncherExe).ProviderPath; & $runner $scratch $artifact }
    else { & $runner $scratch }
    if ($LASTEXITCODE) { throw 'Single-instance multiprocess regression failed.' }
} finally {
    $resolved = (Resolve-Path -LiteralPath $scratch).ProviderPath
    if ($resolved -cne $scratch -or !$resolved.StartsWith((Join-Path $root 'LarpSingleInstance-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Unexpected single-instance fixture cleanup path.'
    }
    [IO.Directory]::Delete($resolved, $true)
}
