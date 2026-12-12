[CmdletBinding()]
param([string]$ComboBoxSource = (Join-Path $PSScriptRoot '../StyledComboBox.cs'))
$ErrorActionPreference = 'Stop'
$comboSource = (Resolve-Path -LiteralPath $ComboBoxSource).ProviderPath
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = [IO.Directory]::CreateDirectory((Join-Path $tempRoot ('LarpComboWheelTest-' + [Guid]::NewGuid().ToString('N')))).FullName
try {
    $source = Join-Path $work 'Probe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Drawing;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal sealed class QuietForm : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get { var result = base.CreateParams; result.ExStyle |= 0x08000000; return result; }
    }
}

internal static class Probe {
    [StructLayout(LayoutKind.Sequential)] private struct Rect { internal int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct ComboInfo {
        internal int Size; internal Rect Item, Button; internal int State; internal IntPtr Combo, Edit, List;
    }
    [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool GetComboBoxInfo(IntPtr combo, ref ComboInfo info);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    private static int checks;
    private static void Check(bool passed, string message) { checks++; if (!passed) throw new Exception(message); }
    private static IntPtr PointParam(Point point) { return new IntPtr((point.Y << 16) | (point.X & 0xffff)); }
    private static void Wheel(IntPtr window, int delta, Point screen) {
        SendMessage(window, 0x020A, new IntPtr(delta << 16), PointParam(screen)); Application.DoEvents();
    }
    private static IntPtr OpenList(StyledComboBox combo) {
        combo.DroppedDown = true; Application.DoEvents();
        var info = new ComboInfo { Size = Marshal.SizeOf(typeof(ComboInfo)) };
        Check(GetComboBoxInfo(combo.Handle, ref info) && info.List != IntPtr.Zero && combo.DroppedDown, "Real native list did not open");
        // Keep the test popup outside the desktop while exercising its real HWND.
        SetWindowPos(info.List, IntPtr.Zero, -9000, -9000, 0, 0, 0x0015);
        return info.List;
    }
    [STAThread] private static int Main() {
        try { return Run(); }
        catch (Exception error) { Console.Error.WriteLine(error.Message); return 1; }
    }
    private static int Run() {
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
        using (var form = new QuietForm { StartPosition = FormStartPosition.Manual, Location = new Point(-8000, -8000), ClientSize = new Size(500, 250), ShowInTaskbar = false }) {
            var scroll = new Panel { Dock = DockStyle.Fill, AutoScroll = true };
            var contents = new Panel { Size = new Size(420, 1000) };
            var combo = new StyledComboBox { Location = new Point(20, 20), Width = 260, MaxDropDownItems = 8 };
            for (int index = 0; index < 20; index++) combo.Items.Add("Choice " + index);
            combo.SelectedIndex = 2; contents.Controls.Add(combo); scroll.Controls.Add(contents); form.Controls.Add(scroll);
            form.Show(); form.PerformLayout(); Application.DoEvents();
            int changes = 0; combo.SelectedIndexChanged += delegate { changes++; };
            Point cursor = combo.PointToScreen(new Point(10, 10));
            Wheel(combo.Handle, -120, cursor); Wheel(combo.Handle, -120, cursor);
            Check(combo.SelectedIndex == 2 && changes == 0, "Closed wheel changed a saved selection");
            Check(scroll.AutoScrollPosition.Y < 0, "Closed wheel did not scroll the nearest page");
            scroll.AutoScrollPosition = Point.Empty;
            var managed = new HandledMouseEventArgs(MouseButtons.None, 0, 10, 10, -120);
            typeof(StyledComboBox).GetMethod("OnMouseWheel", BindingFlags.Instance | BindingFlags.NonPublic).Invoke(combo, new object[] { managed });
            Check(managed.Handled && combo.SelectedIndex == 2 && changes == 0, "Managed wheel changed selection");
            Check(scroll.AutoScrollPosition.Y < 0, "Managed wheel did not scroll its parent");
            scroll.AutoScrollPosition = Point.Empty;
            IntPtr list = OpenList(combo);
            Wheel(list, -120, new Point(-8980, -8980)); Wheel(list, 120, new Point(-8980, -8980));
            Wheel(combo.Handle, -120, cursor);
            Check(combo.SelectedIndex == 2 && changes == 0, "Open native list wheel changed selection");
            Check(scroll.AutoScrollPosition == Point.Empty, "Open popup wheel moved its anchor page");
            combo.DroppedDown = false; Application.DoEvents();
            SendMessage(combo.Handle, 0x0100, new IntPtr(0x28), IntPtr.Zero);
            SendMessage(combo.Handle, 0x0101, new IntPtr(0x28), IntPtr.Zero); Application.DoEvents();
            Check(combo.SelectedIndex == 3 && changes > 0, "Explicit keyboard navigation stopped working");
            list = OpenList(combo);
            IntPtr rectangle = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(Rect)));
            try {
                Check(SendMessage(list, 0x0198, new IntPtr(5), rectangle).ToInt64() != -1, "List row was not readable");
                var row = (Rect)Marshal.PtrToStructure(rectangle, typeof(Rect));
                var point = new Point(row.Left + 12, (row.Top + row.Bottom) / 2);
                SendMessage(list, 0x0201, new IntPtr(1), PointParam(point));
                SendMessage(list, 0x0202, IntPtr.Zero, PointParam(point)); Application.DoEvents();
            } finally { Marshal.FreeHGlobal(rectangle); }
            Check(combo.SelectedIndex == 5, "Explicit native list click stopped working");
            combo.DroppedDown = false; changes = 0; int selected = combo.SelectedIndex;
            Wheel(combo.Handle, -120, cursor);
            Check(combo.SelectedIndex == selected && changes == 0, "Wheel protection disappeared after opening/closing");
            form.Close();
        }
        using (var form = new QuietForm { StartPosition = FormStartPosition.Manual, Location = new Point(-8000, -8000), ClientSize = new Size(400, 180), ShowInTaskbar = false }) {
            var combo = new StyledComboBox { Width = 220 }; combo.Items.AddRange(new object[] { "Main choice 0", "Main choice 1", "Main choice 2" }); combo.SelectedIndex = 1;
            form.Controls.Add(combo); form.Show(); Application.DoEvents(); int changes = 0; combo.SelectedIndexChanged += delegate { changes++; };
            Wheel(combo.Handle, -120, combo.PointToScreen(new Point(10, 10)));
            Check(combo.SelectedIndex == 1 && changes == 0, "Main-page wheel changed selection without a scroll parent"); form.Close();
        }
        Console.WriteLine("PASS " + checks + " real closed/open Win32 wheel, parent scroll, keyboard and click checks"); return 0;
    }
}
'@, [Text.UTF8Encoding]::new($false))
    $runner = Join-Path $work 'Probe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /langversion:5 /codepage:65001 /platform:x64 /reference:System.Windows.Forms.dll /reference:System.Drawing.dll "/out:$runner" $source $comboSource
    if ($LASTEXITCODE) { throw 'Combo wheel probe compilation failed.' }
    & $runner
    if ($LASTEXITCODE) { throw 'Combo wheel regression failed.' }
} finally {
    $resolved = (Resolve-Path -LiteralPath $work).ProviderPath
    if ($resolved -cne $work -or !$resolved.StartsWith((Join-Path $tempRoot 'LarpComboWheelTest-'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Unexpected combo test cleanup path.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
