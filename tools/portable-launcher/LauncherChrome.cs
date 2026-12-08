using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal sealed partial class Launcher
{
    private const int CaptionHeight = 42;
    private const int ResizeEdge = 6;
    private const int WmNcCalcSize = 0x0083;
    private const int WmNcHitTest = 0x0084;
    private const int WmGetMinMaxInfo = 0x0024;
    private const int WmSysCommand = 0x0112;
    private const int ScMinimize = 0xf020;
    private const int ScMaximize = 0xf030;
    private const int ScRestore = 0xf120;
    private TitleBar caption;
    private CaptionButton maximize;

    protected override CreateParams CreateParams
    {
        get
        {
            const int resizeStyle = 0x00040000;
            const int systemMenu = 0x00080000;
            const int minMaxBoxes = 0x00030000;
            CreateParams native = base.CreateParams;
            native.Style |= resizeStyle | systemMenu | minMaxBoxes;
            return native;
        }
    }

    private void BuildChrome()
    {
        caption = new TitleBar(Sidebar) { TabIndex = 100 };
        var minimize = new CaptionButton(CaptionAction.Minimize, Sidebar);
        maximize = new CaptionButton(CaptionAction.Maximize, Sidebar);
        var close = new CaptionButton(CaptionAction.Close, Sidebar);
        minimize.Click += delegate { SendWindowCommand(ScMinimize); };
        maximize.Click += delegate {
            SendWindowCommand(WindowState == FormWindowState.Maximized ? ScRestore : ScMaximize);
        };
        close.Click += delegate { Close(); };
        caption.Controls.Add(minimize);
        caption.Controls.Add(maximize);
        caption.Controls.Add(close);
        tips.SetToolTip(minimize, minimize.AccessibleName);
        tips.SetToolTip(close, close.AccessibleName);
        Controls.Add(caption);
        caption.BringToFront();
        RefreshChrome();
    }

    private void SendWindowCommand(int command)
    {
        SendMessage(Handle, WmSysCommand, new IntPtr(command), IntPtr.Zero);
    }

    private void RefreshChrome()
    {
        if (caption == null) return;
        bool expanded = WindowState == FormWindowState.Maximized;
        int edge = expanded ? 0 : ResizeEdge;
        var insets = new Padding(edge, CaptionHeight, edge, edge);
        if (Padding != insets) Padding = insets;
        maximize.Restore = expanded;
        tips.SetToolTip(maximize, maximize.AccessibleName);
        caption.ResizeInset = edge;
        PositionCaption();
    }

    private void PositionCaption()
    {
        if (caption == null) return;
        var bounds = new Rectangle(Padding.Left, 0, Math.Max(0, ClientSize.Width - Padding.Horizontal), CaptionHeight);
        if (caption.Bounds != bounds) caption.Bounds = bounds;
    }

    protected override void OnLayout(LayoutEventArgs args)
    {
        base.OnLayout(args);
        PositionCaption();
    }

    protected override void OnResize(EventArgs args)
    {
        base.OnResize(args);
        RefreshChrome();
    }

    protected override void OnHandleCreated(EventArgs args)
    {
        base.OnHandleCreated(args);
        const int borderColor = 34;
        int colorNone = unchecked((int)0xfffffffeU);
        // Windows versions without this DWM attribute keep their default shadow.
        DwmSetWindowAttribute(Handle, borderColor, ref colorNone, sizeof(int));
    }

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == WmNcCalcSize)
        {
            // Retain the native move and size styles with a full client frame.
            if (message.LParam != IntPtr.Zero && IsZoomed(message.HWnd))
                FitMaximizedClient(message.LParam);
            message.Result = IntPtr.Zero;
            return;
        }
        if (message.Msg == WmNcHitTest && caption != null)
        {
            message.Result = new IntPtr(ChromeHit(message.LParam));
            return;
        }
        base.WndProc(ref message);
        if (message.Msg == WmGetMinMaxInfo && message.LParam != IntPtr.Zero)
            ConstrainMaximizedFrame(message.HWnd, message.LParam);
    }

    private int ChromeHit(IntPtr position)
    {
        int packed = unchecked((int)position.ToInt64());
        Point local = PointToClient(new Point(unchecked((short)packed), unchecked((short)(packed >> 16))));
        if (!ClientRectangle.Contains(local)) return 0;
        if (WindowState == FormWindowState.Normal)
        {
            bool left = local.X < ResizeEdge;
            bool right = local.X >= ClientSize.Width - ResizeEdge;
            bool top = local.Y < ResizeEdge;
            bool bottom = local.Y >= ClientSize.Height - ResizeEdge;
            if (top) return left ? 13 : right ? 14 : 12;
            if (bottom) return left ? 16 : right ? 17 : 15;
            if (left) return 10;
            if (right) return 11;
        }
        if (caption.Bounds.Contains(local))
        {
            local.Offset(-caption.Left, -caption.Top);
            if (caption.GetChildAtPoint(local) == null) return 2;
        }
        return 1;
    }

    private static void FitMaximizedClient(IntPtr buffer)
    {
        // Windows can add an invisible sizing frame outside its maximized work
        // area. The leading RECT is the client result for either NCCALCSIZE form.
        var bounds = (NativeRect)Marshal.PtrToStructure(buffer, typeof(NativeRect));
        MonitorInfo info;
        if (!ReadMonitor(MonitorFromRect(ref bounds, 2), out info)) return;
        bounds.Left = Math.Max(bounds.Left, info.Work.Left);
        bounds.Top = Math.Max(bounds.Top, info.Work.Top);
        bounds.Right = Math.Min(bounds.Right, info.Work.Right);
        bounds.Bottom = Math.Min(bounds.Bottom, info.Work.Bottom);
        Marshal.StructureToPtr(bounds, buffer, false);
    }

    private static void ConstrainMaximizedFrame(IntPtr window, IntPtr buffer)
    {
        MonitorInfo info;
        if (!ReadMonitor(MonitorFromWindow(window, 2), out info)) return;
        var limits = (MinMaxInfo)Marshal.PtrToStructure(buffer, typeof(MinMaxInfo));
        limits.MaxPosition = new NativePoint(info.Work.Left - info.Monitor.Left, info.Work.Top - info.Monitor.Top);
        limits.MaxSize = new NativePoint(info.Work.Right - info.Work.Left, info.Work.Bottom - info.Work.Top);
        Marshal.StructureToPtr(limits, buffer, false);
    }

    private static bool ReadMonitor(IntPtr monitor, out MonitorInfo info)
    {
        info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
        return monitor != IntPtr.Zero && GetMonitorInfo(monitor, ref info);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePoint
    {
        internal int X;
        internal int Y;
        internal NativePoint(int x, int y) { X = x; Y = y; }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRect
    {
        internal int Left;
        internal int Top;
        internal int Right;
        internal int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MinMaxInfo
    {
        internal NativePoint Reserved;
        internal NativePoint MaxSize;
        internal NativePoint MaxPosition;
        internal NativePoint MinTrackSize;
        internal NativePoint MaxTrackSize;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo
    {
        internal int Size;
        internal NativeRect Monitor;
        internal NativeRect Work;
        internal uint Flags;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromRect(ref NativeRect rect, uint flags);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsZoomed(IntPtr window);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int valueSize);
}

internal sealed class TitleBar : Panel
{
    private const int ButtonWidth = 47;
    private int inset;

    internal TitleBar(Color background)
    {
        BackColor = background;
        DoubleBuffered = true;
        TabStop = false;
    }

    internal int ResizeInset
    {
        get { return inset; }
        set
        {
            if (inset == value) return;
            inset = value;
            PerformLayout();
        }
    }

    protected override void OnLayout(LayoutEventArgs args)
    {
        base.OnLayout(args);
        int start = ClientSize.Width - ButtonWidth * Controls.Count;
        for (int index = 0; index < Controls.Count; index++)
        {
            var button = Controls[index];
            var bounds = new Rectangle(start + ButtonWidth * index, inset, ButtonWidth, Math.Max(0, ClientSize.Height - inset));
            if (button.Bounds != bounds) button.Bounds = bounds;
        }
    }

    protected override void OnPaint(PaintEventArgs args)
    {
        base.OnPaint(args);
        var titleBounds = new Rectangle(16, 0, Math.Max(0, ClientSize.Width - ButtonWidth * Controls.Count - 24), Height);
        TextRenderer.DrawText(args.Graphics, LauncherBranding.Title, Font, titleBounds, Color.FromArgb(228, 239, 251),
            TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
            | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding);
        using (var rule = new Pen(Color.FromArgb(44, 59, 83)))
            args.Graphics.DrawLine(rule, 0, Height - 1, ClientSize.Width, Height - 1);
    }

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == 0x0084)
        {
            // Native hit testing continues through the passive title surface.
            message.Result = new IntPtr(-1);
            return;
        }
        base.WndProc(ref message);
    }
}

internal enum CaptionAction
{
    Minimize,
    Maximize,
    Close
}

internal sealed class CaptionButton : Button
{
    private readonly CaptionAction action;
    private bool isRestore;
    private bool hover;
    private bool pressed;

    internal CaptionButton(CaptionAction action, Color background)
    {
        this.action = action;
        BackColor = background;
        ForeColor = Color.FromArgb(235, 244, 255);
        UseVisualStyleBackColor = false;
        FlatStyle = FlatStyle.Flat;
        FlatAppearance.BorderSize = 0;
        AccessibleName = action == CaptionAction.Minimize ? "最小化"
            : action == CaptionAction.Maximize ? "最大化" : "关闭启动器";
        AccessibleRole = AccessibleRole.PushButton;
        TabStop = true;
        TabIndex = (int)action;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint, true);
    }

    internal bool Restore
    {
        get { return isRestore; }
        set
        {
            if (isRestore == value) return;
            isRestore = value;
            AccessibleName = value ? "还原窗口" : "最大化";
            Invalidate();
        }
    }

    protected override void OnMouseEnter(EventArgs args) { base.OnMouseEnter(args); hover = true; Invalidate(); }
    protected override void OnMouseLeave(EventArgs args) { base.OnMouseLeave(args); hover = false; pressed = false; Invalidate(); }
    protected override void OnMouseDown(MouseEventArgs args)
    {
        base.OnMouseDown(args);
        if (args.Button == MouseButtons.Left) { pressed = true; Invalidate(); }
    }
    protected override void OnMouseUp(MouseEventArgs args) { base.OnMouseUp(args); pressed = false; Invalidate(); }
    protected override void OnGotFocus(EventArgs args) { base.OnGotFocus(args); Invalidate(); }
    protected override void OnLostFocus(EventArgs args) { base.OnLostFocus(args); Invalidate(); }

    protected override void OnPaint(PaintEventArgs args)
    {
        Color highlighted = action == CaptionAction.Close
            ? (pressed ? Color.FromArgb(157, 32, 35) : Color.FromArgb(198, 45, 54))
            : (pressed ? Color.FromArgb(40, 58, 86) : Color.FromArgb(50, 72, 105));
        Graphics graphics = args.Graphics;
        graphics.Clear(hover ? highlighted : BackColor);
        if (Focused && ShowFocusCues)
            ControlPaint.DrawFocusRectangle(graphics, Rectangle.Inflate(ClientRectangle, -4, -4), ForeColor, BackColor);
        float x = Width / 2.0F;
        float y = Height / 2.0F;
        graphics.SmoothingMode = SmoothingMode.AntiAlias;
        using (var pen = new Pen(ForeColor, 1.3F))
        {
            if (action == CaptionAction.Minimize)
                graphics.DrawLine(pen, x - 5, y + 2, x + 5, y + 2);
            else if (action == CaptionAction.Close)
            {
                graphics.DrawLine(pen, x - 4, y - 4, x + 4, y + 4);
                graphics.DrawLine(pen, x + 4, y - 4, x - 4, y + 4);
            }
            else if (!isRestore)
                graphics.DrawRectangle(pen, x - 4.5F, y - 4.5F, 9, 9);
            else
            {
                graphics.DrawRectangle(pen, x - 5, y - 3, 8, 8);
                graphics.DrawLines(pen, new[] {
                    new PointF(x - 3, y - 4), new PointF(x - 3, y - 5),
                    new PointF(x + 5, y - 5), new PointF(x + 5, y + 3), new PointF(x + 4, y + 3)
                });
            }
        }
    }
}
