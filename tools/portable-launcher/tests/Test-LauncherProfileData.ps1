[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$scratch = [IO.Directory]::CreateDirectory((Join-Path $root ('LarpSaveFixture-' + [guid]::NewGuid().ToString('N')))).FullName
$junction = $null
try {
    $source = Join-Path $scratch 'ProfileDataProbe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Windows.Forms;

internal static class ProfileDataProbe
{
    private const string Title = "7952987A";
    private const string User = "0009000000000001";
    private const string Service = "fixture%2Eservice";
    private const string Container = "slot~6a771618f6fe31d1";

    [STAThread]
    public static int Main(string[] args)
    {
        try { Run(args[0]); return 0; }
        catch (Exception error) { Console.Error.WriteLine(error); return 1; }
    }

    private static void Require(bool value, string message)
    {
        if (!value) throw new InvalidOperationException(message);
    }

    private static void Reject(Action action, string message)
    {
        try { action(); }
        catch (InvalidDataException) { return; }
        catch (IOException) { return; }
        catch (UnauthorizedAccessException) { return; }
        throw new InvalidOperationException(message);
    }

    private static void Write(string path, string content)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllText(path, content);
    }

    private static void WriteVersion(string path, string display, string bytes)
    {
        Write(Path.Combine(path, "0"), bytes);
        File.WriteAllBytes(Path.Combine(path, "blobs"), new byte[] { 1, 0, 0, 0 });
        using (var output = new BinaryWriter(File.Create(Path.Combine(path, "manifest"))))
            foreach (string item in new[] { "slot", display, "blob" })
            {
                byte[] name = Encoding.UTF8.GetBytes(item);
                output.Write((uint)name.Length);
                output.Write(name);
            }
    }

    private static void Run(string root)
    {
        string state = Path.Combine(root, "profile");
        var data = new LauncherProfileData(state);
        Require(data.SaveTitles().Length == 0, "A missing profile must show no title.");
        Require(!Directory.Exists(state), "Viewing an empty profile must not create folders.");

        string provider = Path.Combine(data.SavesPath(Title), User, Service);
        string container = Path.Combine(provider, Container);
        WriteVersion(Path.Combine(container, "v1"), "Archived", "save 1");
        WriteVersion(Path.Combine(container, "v3"), "Current", "save 3");
        WriteVersion(Path.Combine(container, "v4"), "Broken", "broken");
        File.WriteAllBytes(Path.Combine(container, "v4", "blobs"), new byte[] { 2, 0, 0, 0 });
        WriteVersion(Path.Combine(container, "v5.new"), "Not committed", "partial");
        Write(Path.Combine(provider, "legacy%2Eslot", ".display"), "Legacy");
        Write(Path.Combine(provider, "legacy%2Eslot", "blob"), "old bytes");
        Require(data.SaveTitles().SequenceEqual(new[] { Title }), "Title identity should come from the current data folder.");
        var slots = data.Slots(Title);
        Require(slots.Any(x => x.Name == "slot" && x.Display == "Current" && x.Version == "v3" &&
            x.User == User && x.Provider == "fixture.service"), "List must use the highest complete committed version.");
        Require(slots.Any(x => x.Name == "legacy.slot" && x.Display == "Legacy"), "Legacy slot should still be listed.");
        Require(Directory.Exists(Path.Combine(container, "v5.new")), "Viewing saves must leave temporary versions alone.");

        string otherTitle = data.SavesPath("00000001");
        Write(Path.Combine(otherTitle, "sentinel"), "other title");
        string backups = Path.Combine(root, "backups");
        Directory.CreateDirectory(backups);
        string backup = data.Export(Title, backups);
        Require(data.InspectBackup(backup) == Title, "Backup marker lost its title.");
        Reject(() => data.Export(Title, provider), "Must reject writing a backup into live saves.");
        Reject(() => data.Restore(backup, "00000001"), "Must reject a different title from the confirmation.");

        string changingBlob = Path.Combine(container, "v3", "0");
        Write(changingBlob, "new local");
        string copiedBlob = Path.Combine(backup, "saves", User, Service, Container, "v3", "0");
        Write(copiedBlob, "altered backup");
        Reject(() => data.Restore(backup, Title), "Digest mismatch should reject the backup.");
        Require(File.ReadAllText(changingBlob) == "new local", "Invalid backup affected current saves.");
        Write(copiedBlob, "save 3");
        string previous = data.Restore(backup, Title);
        Require(File.ReadAllText(changingBlob) == "save 3", "Restore did not copy the backed-up bytes.");
        Require(File.ReadAllText(Path.Combine(previous, User, Service, Container, "v3", "0")) == "new local",
            "Restore failed to preserve current saves in the rollback directory.");
        Require(File.ReadAllText(Path.Combine(otherTitle, "sentinel")) == "other title", "Restore touched another game's saves.");
        var nextProfile = new LauncherProfileData(Path.Combine(root, "next-profile"));
        Require(nextProfile.Restore(backup, Title) == null && nextProfile.Slots(Title).Any(x => x.Name == "slot"),
            "Import into an empty profile failed.");
        Require(data.Slots(Title).Count == slots.Count, "Separate-profile import unexpectedly changed the original profile.");

        string shaders = data.CachePath(false);
        string pipelines = data.CachePath(true);
        string otherCache = Path.Combine(state, "cache", "dstorage", "distinct");
        Write(Path.Combine(shaders, "nested", "shader"), "shader");
        Write(Path.Combine(pipelines, "pipeline"), "pipeline");
        Write(otherCache, "storage");
        Require(data.CacheSize(false) == 6 && data.CacheSize(true) == 8, "Cache sizes must count the real scoped files.");
        using (data.LockForLaunch())
            Reject(() => data.ClearCache(false), "Cache cleanup must reject a profile in use.");
        string log = Path.Combine(state, "logs", "play.log");
        Write(log, "");
        using (var writer = File.Open(log, FileMode.Create, FileAccess.Write, FileShare.Read))
        {
            Reject(() => data.ClearCache(false), "A legacy launcher writing this profile's log must block cleanup.");
            Reject(() => data.Restore(backup, Title), "A legacy launcher writing this profile's log must block restore.");
            string idleCache = nextProfile.CachePath(false);
            Write(Path.Combine(idleCache, "shader"), "shader");
            Require(nextProfile.ClearCache(false), "A writer in one profile must not block another profile.");
            Require(File.Exists(Path.Combine(shaders, "nested", "shader")), "The activity guard changed the cache.");
        }
        string errorLog = log + ".err";
        using (var writer = File.Open(errorLog, FileMode.Create, FileAccess.Write, FileShare.Read))
            Reject(() => data.ClearCache(false), "The stderr log is also a live writer.");
        using (var viewer = File.Open(log, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
            Require(data.ClearCache(false), "A read-only log viewer must coexist with maintenance.");
        Require(!Directory.Exists(shaders) && Directory.Exists(pipelines), "Shader cleanup changed pipeline data.");
        Require(data.ClearCache(true) && !Directory.Exists(pipelines), "Pipeline cache was not cleared separately.");
        Require(data.CacheSize(false) == null && !data.ClearCache(false), "Missing cache should not be treated as data.");
        Require(File.Exists(otherCache) && File.Exists(changingBlob) && Directory.Exists(previous),
            "Cache cleanup touched saves, rollback data, or DirectStorage.");
        var linked = new LauncherProfileData(Path.Combine(root, "linked-profile"));
        Reject(() => linked.ClearCache(false), "Cleanup should reject nested junctions.");
        Require(File.ReadAllText(Path.Combine(root, "outside", "sentinel")) == "untouched",
            "Cleanup followed a junction outside the designated cache.");
        InspectCompactUi(root, data, nextProfile);
        Console.WriteLine("Save discovery, backup integrity, atomic restore, cache scope, and compact UI passed.");
    }

    private static void InspectCompactUi(string root, LauncherProfileData first, LauncherProfileData second)
    {
        const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
        using (var form = new Launcher(Path.Combine(root, "launcher")))
        {
            Type launcher = typeof(Launcher);
            var profile = launcher.GetField("stateDirectory", Private);
            var select = launcher.GetMethod("SelectPage", Private);
            form.ClientSize = new Size(815, 568);
            typeof(Control).GetMethod("CreateControl", Private, null, new[] { typeof(bool) }, null)
                .Invoke(form, new object[] { true });
            foreach (LauncherProfileData data in new[] { first, second })
            {
                profile.SetValue(form, data.Root);
                select.Invoke(form, new object[] { 5 });
                WaitForScan(form, launcher.GetField("saveScanning", Private));
                var titles = (ComboBox)form.Controls.Find("SaveTitle", true).Single();
                titles.SelectedItem = Title;
                WaitForScan(form, launcher.GetField("saveScanning", Private));
                form.PerformLayout();
                var list = (ListView)form.Controls.Find("SaveSlots", true).Single();
                Require(list.Items.Cast<ListViewItem>().Any(item => item.Text == "Current"), "Save page has no actual slot rows.");
                var path = (Label)form.Controls.Find("SaveFolder", true).Single();
                Require(path.Text == data.SavesPath(Title), "Save page retained another profile's path.");
                ButtonFits(form, "ExportSaveBackup");
                ButtonFits(form, "RestoreSaveBackup");
                ButtonFits(form, "OpenSaveFolder");
            }
            select.Invoke(form, new object[] { 1 });
            form.PerformLayout();
            ButtonFits(form, "ManageCaches");
        }
    }

    private static void WaitForScan(Form form, FieldInfo scanning)
    {
        DateTime deadline = DateTime.UtcNow.AddSeconds(3);
        while ((bool)scanning.GetValue(form))
        {
            Require(DateTime.UtcNow < deadline, "Save page refresh did not complete.");
            Application.DoEvents();
            System.Threading.Thread.Sleep(10);
        }
    }

    private static void ButtonFits(Form form, string name)
    {
        var button = (Button)form.Controls.Find(name, true).Single();
        Size text = TextRenderer.MeasureText(button.Text, button.Font, Size.Empty,
            TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
        Require(button.Width >= text.Width + 4 && button.Height >= text.Height + 2, name + " has clipped text.");
        Rectangle area = button.ClientRectangle;
        for (Control child = button; child.Parent != null; child = child.Parent)
        {
            area.Offset(child.Left, child.Top);
            Require(child.Parent.ClientRectangle.Contains(area), name + " extends outside " + child.Parent.GetType().Name);
        }
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $exe = Join-Path $scratch 'ProfileDataProbe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $sources = @(Get-ChildItem -LiteralPath (Split-Path -Parent $PSScriptRoot) -File -Filter '*.cs' | Select-Object -ExpandProperty FullName)
    & $compiler /nologo /langversion:5 /codepage:65001 /target:exe /platform:x64 /main:ProfileDataProbe /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/out:$exe" $source $sources
    if ($LASTEXITCODE -ne 0) { throw "Fixture compiler exited $LASTEXITCODE." }
    $outside = [IO.Directory]::CreateDirectory((Join-Path $scratch 'outside')).FullName
    [IO.File]::WriteAllText((Join-Path $outside 'sentinel'), 'untouched')
    $guardedCache = [IO.Directory]::CreateDirectory((Join-Path $scratch 'linked-profile/cache/shaders')).FullName
    $junction = Join-Path $guardedCache 'redirect'
    $null = New-Item -ItemType Junction -Path $junction -Target $outside
    & $exe $scratch
    if ($LASTEXITCODE -ne 0) { throw "Fixture exited $LASTEXITCODE." }
}
finally {
    $resolved = (Resolve-Path -LiteralPath $scratch).ProviderPath
    if (!$resolved.StartsWith((Join-Path $root 'LarpSaveFixture-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw "Unsafe fixture cleanup directory: $resolved"
    }
    if ($junction -and (Test-Path -LiteralPath $junction)) { [IO.Directory]::Delete($junction) }
    [IO.Directory]::Delete($resolved, $true)
}
