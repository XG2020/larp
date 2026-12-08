using System;
using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;

internal static class LauncherButtons
{
    private static readonly Color Border = Color.FromArgb(225, 232, 242);

    internal static Button Create(string text, Color background, Color foreground, string name = "")
    {
        var button = new HighlightButton {
            Name = name, Text = text, Dock = DockStyle.Fill, Margin = Padding.Empty,
            FlatStyle = FlatStyle.Flat, Cursor = Cursors.Hand, UseVisualStyleBackColor = false
        };
        button.FlatAppearance.BorderSize = 1;
        SetColors(button, background, foreground);
        return button;
    }

    internal static void SetColors(Button button, Color background, Color foreground)
    {
        button.BackColor = background;
        button.ForeColor = foreground;
        button.FlatAppearance.BorderColor = background.ToArgb() == Color.White.ToArgb() ? Border : background;
        bool dark = background.GetBrightness() < 0.5F;
        button.FlatAppearance.MouseOverBackColor = Mix(background, dark ? Color.White : foreground, 12);
        button.FlatAppearance.MouseDownBackColor = Mix(background, dark ? Color.Black : foreground, 25);
    }

    private static Color Mix(Color baseColor, Color tint, int percent)
    {
        return Color.FromArgb(
            (baseColor.R * (100 - percent) + tint.R * percent) / 100,
            (baseColor.G * (100 - percent) + tint.G * percent) / 100,
            (baseColor.B * (100 - percent) + tint.B * percent) / 100);
    }

    private sealed class HighlightButton : Button
    {
        private const int HighlightMilliseconds = 112;
        private readonly Stopwatch highlight = new Stopwatch();
        private Timer highlightTimer;

        protected override void OnClick(EventArgs args)
        {
            if (highlightTimer == null)
            {
                highlightTimer = new Timer { Interval = 15 };
                highlightTimer.Tick += AdvanceHighlight;
            }
            highlight.Restart();
            highlightTimer.Start();
            Invalidate();
            base.OnClick(args);
        }

        private void AdvanceHighlight(object sender, EventArgs args)
        {
            if (highlight.ElapsedMilliseconds >= HighlightMilliseconds)
            {
                highlightTimer.Stop();
                highlight.Reset();
            }
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs args)
        {
            base.OnPaint(args);
            if (!highlight.IsRunning || Width < 4 || Height < 4) return;
            double remaining = 1D - highlight.Elapsed.TotalMilliseconds / HighlightMilliseconds;
            if (remaining <= 0D) return;

            using (var outline = new Pen(Color.FromArgb((int)(185 * remaining), ForeColor)))
                args.Graphics.DrawRectangle(outline, 1, 1, Width - 3, Height - 3);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && highlightTimer != null) highlightTimer.Dispose();
            base.Dispose(disposing);
        }
    }
}
