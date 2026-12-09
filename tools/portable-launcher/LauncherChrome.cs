using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal class NavyWindow : Form
{
    private const int CaptionHeight = 42;
    private const int ResizeEdge = 6;
    private const int DialogBorderWidth = 2;
    private const int WmActivate = 0x0006;
    private const int WmShowWindow = 0x0018;
    private const int WmNcCalcSize = 0x0083;
    private const int WmNcHitTest = 0x0084;
    private const int WmNcPaint = 0x0085;
    private const int WmNcActivate = 0x0086;
    private const int WmGetMinMaxInfo = 0x0024;
    private const int WmSysCommand = 0x0112;
    private const int WmThemeChanged = 0x031a;
    private const int WmDwmCompositionChanged = 0x031e;
    private const int WmDwmColorizationChanged = 0x0320;
    private const int ScMinimize = 0xf020;
    private const int ScMaximize = 0xf030;
    private const int ScRestore = 0xf120;
    private static readonly Color ChromeColor = Color.FromArgb(23, 35, 57);
    private static readonly Color DialogCaptionColor = Color.FromArgb(44, 65, 100);
    private static readonly Color DialogBorderColor = Color.FromArgb(77, 102, 145);
    private readonly bool resizable;
    private readonly bool windowButtons;
    protected TitleBar caption;
    private CaptionButton maximize;
    private ToolTip chromeTips;

    internal NavyWindow(bool resizable, bool windowButtons)
    {
        this.resizable = resizable;
        this.windowButtons = windowButtons;
        FormBorderStyle = FormBorderStyle.None;
        BackColor = windowButtons ? ChromeColor : DialogBorderColor;
        if (!windowButtons)
        {
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
        }
    }

    internal void SetContentSize(Size size, Size minimum)
    {
        int border = FrameInset * 2;
        var chrome = new Size(border, CaptionHeight + border);
        Size = size + chrome;
        if (!minimum.IsEmpty)
            MinimumSize = minimum + chrome;
    }

    private int FrameInset { get { return windowButtons ? 0 : DialogBorderWidth; } }

    protected override CreateParams CreateParams
    {
        get
        {
            const int resizeStyle = 0x00040000;
            const int systemMenu = 0x00080000;
            const int minMaxBoxes = 0x00030000;
            CreateParams native = base.CreateParams;
            native.Style |= systemMenu;
            if (resizable) native.Style |= resizeStyle;
            if (windowButtons) native.Style |= minMaxBoxes;
            return native;
        }
    }

    internal void BuildChrome(ToolTip tips = null)
    {
        chromeTips = tips;
        Color barColor = windowButtons ? ChromeColor : DialogCaptionColor;
        caption = new TitleBar(barColor, Text) { TabIndex = 100 };
        if (windowButtons)
        {
            var minimize = new CaptionButton(CaptionAction.Minimize, barColor);
            maximize = new CaptionButton(CaptionAction.Maximize, barColor);
            minimize.Click += delegate { SendWindowCommand(ScMinimize); };
            maximize.Click += delegate {
                SendWindowCommand(WindowState == FormWindowState.Maximized ? ScRestore : ScMaximize);
            };
            caption.Controls.Add(minimize);
            caption.Controls.Add(maximize);
            if (tips != null) tips.SetToolTip(minimize, minimize.AccessibleName);
        }
        var close = new CaptionButton(CaptionAction.Close, barColor);
        close.Click += delegate {
            if (Modal) DialogResult = DialogResult.Cancel;
            else Close();
        };
        caption.Controls.Add(close);
        if (tips != null) tips.SetToolTip(close, close.AccessibleName);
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
        // Dialog padding exposes the client-painted outline on each edge.
        int edge = FrameInset;
        var insets = new Padding(edge, CaptionHeight + edge, edge, edge);
        if (Padding != insets) Padding = insets;
        if (maximize != null)
        {
            maximize.Restore = expanded;
            if (chromeTips != null) chromeTips.SetToolTip(maximize, maximize.AccessibleName);
        }
        caption.ResizeInset = resizable && !expanded ? ResizeEdge - edge : 0;
        PositionCaption();
    }

    private void PositionCaption()
    {
        if (caption == null) return;
        var bounds = new Rectangle(Padding.Left, FrameInset,
            Math.Max(0, ClientSize.Width - Padding.Horizontal), CaptionHeight);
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
        ApplyDwmFrame(Handle);
    }

    private void ApplyDwmFrame(IntPtr window)
    {
        const int immersiveDarkMode = 20;
        const int cornerPreference = 33;
        const int borderColor = 34;
        int dark = 1;
        int rounded = windowButtons ? 2 : 3; // DWMWCP_ROUND / DWMWCP_ROUNDSMALL
        int colorNone = unchecked((int)0xfffffffeU); // DWMWA_COLOR_NONE
        // Older Windows versions can ignore these attributes. The custom client
        // frame still fills the window and keeps the same resize hit targets.
        DwmSetWindowAttribute(window, immersiveDarkMode, ref dark, sizeof(int));
        DwmSetWindowAttribute(window, borderColor, ref colorNone, sizeof(int));
        DwmSetWindowAttribute(window, cornerPreference, ref rounded, sizeof(int));
    }

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == WmShowWindow && message.WParam != IntPtr.Zero)
            ApplyDwmFrame(message.HWnd);
        if (message.Msg == WmNcPaint)
        {
            // The whole frame is painted in the client area, including during
            // the native move/resize loop.
            message.Result = IntPtr.Zero;
            return;
        }
        if (message.Msg == WmNcActivate)
        {
            ApplyDwmFrame(message.HWnd);
            // Keep native activation, but avoid the default frame repaint.
            Message activation = message;
            activation.LParam = new IntPtr(-1);
            base.WndProc(ref activation);
            message.Result = activation.Result;
            return;
        }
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
        else if (message.Msg == WmActivate || message.Msg == WmThemeChanged || message.Msg == WmDwmCompositionChanged
            || message.Msg == WmDwmColorizationChanged)
            ApplyDwmFrame(message.HWnd);
    }

    private int ChromeHit(IntPtr position)
    {
        Point local = PointToClient(UnpackPoint(position));
        if (!ClientRectangle.Contains(local)) return 0;
        if (resizable && WindowState == FormWindowState.Normal)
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
            if (!caption.HasButtonAt(local)) return 2;
        }
        return 1;
    }

    internal static Point UnpackPoint(IntPtr value)
    {
        int packed = unchecked((int)value.ToInt64());
        return new Point(unchecked((short)packed), unchecked((short)(packed >> 16)));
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
    private readonly string title;
    private int inset;

    internal TitleBar(Color background, string title)
    {
        this.title = title;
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
        int start = ClientSize.Width - inset - ButtonWidth * Controls.Count;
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
        var titleBounds = new Rectangle(16, 0, Math.Max(0, ClientSize.Width - inset - ButtonWidth * Controls.Count - 24), Height);
        TextRenderer.DrawText(args.Graphics, title, Font, titleBounds, Color.FromArgb(228, 239, 251),
            TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
            | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding);
        using (var rule = new Pen(Color.FromArgb(44, 59, 83)))
            args.Graphics.DrawLine(rule, 0, Height - 1, ClientSize.Width, Height - 1);
    }

    internal bool HasButtonAt(Point local)
    {
        return GetChildAtPoint(local, GetChildAtPointSkip.Invisible | GetChildAtPointSkip.Disabled) is CaptionButton;
    }

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == 0x0084)
        {
            // Keep the button strip in the client input path. Only the passive
            // title surface falls back to the form's native caption hit.
            Point local = PointToClient(NavyWindow.UnpackPoint(message.LParam));
            message.Result = new IntPtr(HasButtonAt(local) ? 1 : -1);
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
    private bool pointerDown;
    private bool spaceDown;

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
        CausesValidation = false;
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

    protected override void WndProc(ref Message message)
    {
        const int leftDown = 0x0201;
        const int leftUp = 0x0202;
        const int leftDoubleClick = 0x0203;
        if (message.Msg == leftDown || message.Msg == leftDoubleClick)
        {
            if (Enabled && ClientRectangle.Contains(NavyWindow.UnpackPoint(message.LParam)))
            {
                Focus();
                Capture = true;
                pointerDown = true;
                hover = true;
                Invalidate();
                Update();
            }
            message.Result = IntPtr.Zero;
            return;
        }
        if (message.Msg == leftUp)
        {
            bool inside = ClientRectangle.Contains(NavyWindow.UnpackPoint(message.LParam));
            bool click = pointerDown && inside && Enabled;
            pointerDown = false;
            hover = inside;
            if (Capture) Capture = false;
            Invalidate();
            message.Result = IntPtr.Zero;
            if (click) OnClick(EventArgs.Empty);
            return;
        }
        base.WndProc(ref message);
    }

    protected override void OnMouseEnter(EventArgs args) { base.OnMouseEnter(args); hover = true; Invalidate(); }
    protected override void OnMouseLeave(EventArgs args) { base.OnMouseLeave(args); hover = false; Invalidate(); }
    protected override void OnMouseMove(MouseEventArgs args)
    {
        base.OnMouseMove(args);
        bool inside = ClientRectangle.Contains(args.Location);
        if (hover != inside) { hover = inside; Invalidate(); }
    }

    protected override void OnMouseCaptureChanged(EventArgs args)
    {
        base.OnMouseCaptureChanged(args);
        if (!Capture && pointerDown) { pointerDown = false; Invalidate(); }
    }

    protected override void OnKeyDown(KeyEventArgs args)
    {
        base.OnKeyDown(args);
        if (args.KeyCode == Keys.Space) { spaceDown = true; Invalidate(); Update(); }
    }

    protected override void OnKeyUp(KeyEventArgs args)
    {
        if (args.KeyCode == Keys.Space) { spaceDown = false; Invalidate(); }
        base.OnKeyUp(args);
    }
    protected override void OnGotFocus(EventArgs args) { base.OnGotFocus(args); Invalidate(); }
    protected override void OnLostFocus(EventArgs args) { base.OnLostFocus(args); spaceDown = false; Invalidate(); }

    protected override void OnPaint(PaintEventArgs args)
    {
        bool pressed = (pointerDown && hover) || spaceDown;
        Color highlighted = action == CaptionAction.Close
            ? (pressed ? Color.FromArgb(157, 32, 35) : Color.FromArgb(198, 45, 54))
            : (pressed ? Color.FromArgb(62, 104, 170) : Color.FromArgb(50, 72, 105));
        Graphics graphics = args.Graphics;
        graphics.Clear(hover || pressed ? highlighted : BackColor);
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
