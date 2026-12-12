using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal sealed class StyledComboBox : ComboBox
{
    private static readonly Color Ink = Color.FromArgb(22, 33, 54);
    private static readonly Color Muted = Color.FromArgb(94, 109, 130);
    private static readonly Color Accent = Color.FromArgb(37, 83, 190);
    private static readonly Color Outline = Color.FromArgb(196, 211, 231);
    private static readonly Color DisabledFill = Color.FromArgb(241, 245, 250);
    private static readonly Color ArrowFill = Color.FromArgb(246, 249, 254);
    private static readonly Color Highlight = Color.FromArgb(231, 239, 252);
    private const TextFormatFlags TextFlags = TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
        | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix;

    private readonly int logicalItemHeight;
    private bool hovered;
    private DropDownWindow dropDownWindow;
    private const int MouseWheelMessage = 0x020A;
    private const int MouseHorizontalWheelMessage = 0x020E;

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRect { internal int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ComboBoxInfo {
        internal int Size;
        internal NativeRect Item, Button;
        internal int ButtonState;
        internal IntPtr Combo, Edit, List;
    }

    [DllImport("user32.dll")]
    private static extern bool GetComboBoxInfo(IntPtr combo, ref ComboBoxInfo info);

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

    private sealed class DropDownWindow : NativeWindow {
        protected override void WndProc(ref Message message) {
            // The popup is a separate native list window. Swallow its wheel
            // messages too, while leaving explicit clicks and keys unchanged.
            if (message.Msg == MouseWheelMessage || message.Msg == MouseHorizontalWheelMessage) {
                message.Result = IntPtr.Zero;
                return;
            }
            base.WndProc(ref message);
        }
    }

    private void AttachDropDownWindow() {
        var info = new ComboBoxInfo { Size = Marshal.SizeOf(typeof(ComboBoxInfo)) };
        if (!IsHandleCreated || !GetComboBoxInfo(Handle, ref info) || info.List == IntPtr.Zero) return;
        if (dropDownWindow == null) dropDownWindow = new DropDownWindow();
        if (dropDownWindow.Handle == info.List) return;
        if (dropDownWindow.Handle != IntPtr.Zero) dropDownWindow.ReleaseHandle();
        dropDownWindow.AssignHandle(info.List);
    }

    private void ScrollParent(int message, IntPtr wParam, IntPtr lParam) {
        for (Control parent = Parent; parent != null; parent = parent.Parent) {
            var scroll = parent as ScrollableControl;
            if (scroll != null && scroll.AutoScroll && scroll.IsHandleCreated &&
                (scroll.DisplayRectangle.Height > scroll.ClientSize.Height || scroll.DisplayRectangle.Width > scroll.ClientSize.Width)) {
                SendMessage(scroll.Handle, message, wParam, lParam);
                return;
            }
        }
    }

    protected override void WndProc(ref Message message) {
        if (message.Msg == MouseWheelMessage || message.Msg == MouseHorizontalWheelMessage) {
            if (!DroppedDown) ScrollParent(message.Msg, message.WParam, message.LParam);
            message.Result = IntPtr.Zero;
            return;
        }
        base.WndProc(ref message);
    }

    protected override void OnMouseWheel(MouseEventArgs args) {
        var handled = args as HandledMouseEventArgs;
        if (handled != null) handled.Handled = true;
        if (!DroppedDown && IsHandleCreated) {
            Point point = PointToScreen(new Point(args.X, args.Y));
            int position = (point.Y << 16) | (point.X & 0xffff);
            ScrollParent(MouseWheelMessage, new IntPtr(args.Delta << 16), new IntPtr(position));
        }
    }

    internal StyledComboBox(int itemHeight = 26)
    {
        logicalItemHeight = itemHeight;
        DropDownStyle = ComboBoxStyle.DropDownList;
        DrawMode = DrawMode.OwnerDrawFixed;
        BackColor = Color.White;
        ForeColor = Ink;
        UpdateItemHeight();
        SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
        MouseEnter += delegate { hovered = true; Invalidate(); };
        MouseLeave += delegate { hovered = false; Invalidate(); };
        GotFocus += Repaint;
        LostFocus += Repaint;
        DropDownClosed += Repaint;
        SelectedIndexChanged += Repaint;
        EnabledChanged += Repaint;
    }

    private void Repaint(object sender, EventArgs args) { Invalidate(); }

    protected override void OnHandleCreated(EventArgs args)
    {
        base.OnHandleCreated(args);
        UpdateItemHeight();
        AttachDropDownWindow();
    }

    protected override void OnHandleDestroyed(EventArgs args) {
        if (dropDownWindow != null && dropDownWindow.Handle != IntPtr.Zero) dropDownWindow.ReleaseHandle();
        base.OnHandleDestroyed(args);
    }

    protected override void OnFontChanged(EventArgs args)
    {
        base.OnFontChanged(args);
        UpdateItemHeight();
    }

    private void UpdateItemHeight()
    {
        using (Graphics graphics = IsHandleCreated ? CreateGraphics() : null)
        {
            int fontHeight = graphics == null ? Font.Height : (int)Math.Ceiling(Font.GetHeight(graphics));
            int spacing = Math.Max(4, logicalItemHeight - 18);
            ItemHeight = Math.Max(Scale(logicalItemHeight, graphics), fontHeight + Scale(spacing, graphics));
        }
    }

    protected override void OnDropDown(EventArgs args)
    {
        using (Graphics graphics = CreateGraphics())
        {
            int textWidth = 0;
            foreach (object item in Items)
                textWidth = Math.Max(textWidth, TextRenderer.MeasureText(graphics, GetItemText(item), Font,
                    Size.Empty, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width);
            int scrollbar = Items.Count > MaxDropDownItems ? SystemInformation.VerticalScrollBarWidth : 0;
            int maximum = Screen.FromControl(this).WorkingArea.Width;
            DropDownWidth = Math.Max(Width, Math.Min(maximum, textWidth + Scale(24, graphics) + scrollbar));
        }
        Invalidate();
        AttachDropDownWindow();
        base.OnDropDown(args);
    }

    protected override void OnPaint(PaintEventArgs args)
    {
        Rectangle bounds = ClientRectangle;
        if (bounds.IsEmpty) return;
        Graphics graphics = args.Graphics;
        bool contrast = SystemInformation.HighContrast;
        bool emphasized = Enabled && (Focused || DroppedDown);
        Color background = contrast ? SystemColors.Window : Enabled ? BackColor : DisabledFill;
        Color foreground = Enabled ? (contrast ? SystemColors.WindowText : ForeColor)
            : (contrast ? SystemColors.GrayText : Muted);
        Color border = contrast ? (emphasized ? SystemColors.Highlight : SystemColors.WindowText)
            : (emphasized || (Enabled && hovered) ? Accent : Outline);
        int arrowWidth = Math.Min(bounds.Width, Scale(30, graphics));
        var arrow = new Rectangle(bounds.Right - arrowWidth, bounds.Top, arrowWidth, bounds.Height);

        using (var fill = new SolidBrush(background)) graphics.FillRectangle(fill, bounds);
        if (Enabled && !contrast)
        {
            using (var fill = new SolidBrush(emphasized || hovered ? Highlight : ArrowFill))
                graphics.FillRectangle(fill, arrow);
        }
        int inset = Scale(11, graphics);
        var text = Rectangle.FromLTRB(bounds.Left + inset, bounds.Top,
            Math.Max(bounds.Left + inset, arrow.Left - Scale(4, graphics)), bounds.Bottom);
        if (text.Width > 0)
            TextRenderer.DrawText(graphics, GetItemText(SelectedItem), Font, text, foreground, TextFlags);

        using (var pen = new Pen(border, emphasized ? Scale(2, graphics) : 1))
        {
            int edge = emphasized ? Scale(1, graphics) : 0;
            graphics.DrawRectangle(pen, edge, edge, Math.Max(0, bounds.Width - 1 - 2 * edge),
                Math.Max(0, bounds.Height - 1 - 2 * edge));
        }
        DrawArrow(graphics, arrow, contrast || !Enabled ? foreground : Accent);
        base.OnPaint(args);
    }

    private void DrawArrow(Graphics graphics, Rectangle bounds, Color color)
    {
        int x = bounds.Left + bounds.Width / 2;
        int y = bounds.Top + bounds.Height / 2;
        int halfWidth = Scale(4, graphics);
        int halfHeight = Scale(2, graphics) * (DroppedDown ? -1 : 1);
        SmoothingMode previous = graphics.SmoothingMode;
        graphics.SmoothingMode = SmoothingMode.AntiAlias;
        using (var pen = new Pen(color, Scale(1, graphics) + 0.5F))
        {
            pen.StartCap = LineCap.Round;
            pen.EndCap = LineCap.Round;
            pen.LineJoin = LineJoin.Round;
            graphics.DrawLines(pen, new[] {
                new Point(x - halfWidth, y - halfHeight), new Point(x, y + halfHeight),
                new Point(x + halfWidth, y - halfHeight)
            });
        }
        graphics.SmoothingMode = previous;
    }

    protected override void OnDrawItem(DrawItemEventArgs args)
    {
        bool contrast = SystemInformation.HighContrast;
        bool selected = (args.State & DrawItemState.Selected) != 0;
        Color background = selected ? (contrast ? SystemColors.Highlight : Highlight)
            : (contrast ? SystemColors.Window : BackColor);
        Color foreground = selected ? (contrast ? SystemColors.HighlightText : Accent)
            : (contrast ? SystemColors.WindowText : ForeColor);
        using (var fill = new SolidBrush(background)) args.Graphics.FillRectangle(fill, args.Bounds);
        if (args.Index >= 0 && args.Index < Items.Count)
        {
            int inset = Scale(11, args.Graphics);
            Rectangle text = Rectangle.Inflate(args.Bounds, -inset, 0);
            if (text.Width > 0)
                TextRenderer.DrawText(args.Graphics, GetItemText(Items[args.Index]), Font, text, foreground, TextFlags);
        }
    }

    private static int Scale(int logical, Graphics graphics)
    {
        return Math.Max(1, (int)Math.Round(logical * (graphics == null ? 1F : graphics.DpiY / 96F)));
    }
}
