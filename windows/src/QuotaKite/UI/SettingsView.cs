namespace QuotaKite;

/// Keep the header fixed while scrolling long lists of accounts.
internal sealed class SettingsView
{
    private const float Top = 108;
    public static readonly RectangleF CloseButton = new(Canvas.Width - 42, 10, 28, 28);
    public static readonly SettingsTab[] Tabs = Enum.GetValues<SettingsTab>();
    public static string Title => L("QuotaKite Settings", "QuotaKite 设置");
    public SettingsTab Tab { get; private set; }
    public SettingsRow[] Rows { get; private set; } = [];
    public int Focused = -1, Hovered = -1;
    public int Height => (int)Top + Rows.Sum(RowHeight) + 8;
    private static int RowHeight(SettingsRow row) => row.Compact ? 36 : row.Detail == "" ? 48 : 56;
    private float offset;
    private float limit;
    public static RectangleF TabFrame(SettingsTab tab) => new(Canvas.Margin + (int)tab * 85, 48, 85, 50);

    public void Display(SettingsTab tab, SettingsRow[] rows)
    {
        if (tab != Tab) { offset = 0; Focused = Hovered = -1; }
        if (Focused >= 0)
        {
            var old = Rows[Focused];
            Focused = Array.FindIndex(rows, row => row.Action == old.Action && row.Account == old.Account && row.Provider == old.Provider);
        }
        (Tab, Rows) = (tab, rows);
    }

    public void SetViewport(float height)
    {
        limit = Math.Max(0, Height - height);
        offset = Math.Min(offset, limit);
    }

    public void Scroll(float delta) { offset = Math.Clamp(offset + delta, 0, limit); Hovered = -1; }
    public void Focus(int index)
    {
        Focused = index;
        var frame = Frame(index);
        Scroll(Math.Min(0, frame.Top - Top) + Math.Max(0, frame.Bottom - Height + limit));
    }

    public RectangleF Frame(int index)
    {
        var y = Top - offset;
        for (var i = 0; i < index; i++) y += RowHeight(Rows[i]);
        return new(Canvas.Margin, y, Canvas.Width - Canvas.Margin * 2, RowHeight(Rows[index]));
    }

    public int RowAt(PointF point)
    {
        if (point.Y < Top || point.X < Canvas.Margin || point.X >= Canvas.Width - Canvas.Margin) return -1;
        var y = Top - offset;
        for (var i = 0; i < Rows.Length; i++)
            if (point.Y < (y += RowHeight(Rows[i]))) return i;
        return -1;
    }

    public static RectangleF MoveFrame(RectangleF frame, bool up) =>
        new(frame.Right - (up ? 84 : 56), frame.Top, 28, frame.Height);

    public void Draw(Graphics g, Theme theme, float scale) => new Painter(this, g, theme, scale).Draw();

    private sealed class Painter(SettingsView view, Graphics graphics, Theme theme, float scale) : Canvas(graphics, theme, scale, showMenu: false)
    {
        private static readonly Font Symbols = new("Segoe MDL2 Assets", 15, FontStyle.Regular, GraphicsUnit.Pixel);
        private void Glyph(string glyph, RectangleF rect, Color color)
        {
            using var brush = new SolidBrush(color);
            using var format = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center };
            Graphics.DrawString(glyph, Symbols, brush, rect, format);
        }

        public void Draw()
        {
            if (BrandIcon != null) Graphics.DrawImage(BrandIcon, new RectangleF(14, 13, 22, 22));
            String(Title, 40, 14, 14, true, Theme.Primary);
            Glyph("\uE711", CloseButton, Theme.Secondary);
            string[] symbols = ["\uE713", "\uE716", "\uE895", "\uE71B"];
            foreach (var tab in Tabs)
            {
                var rect = TabFrame(tab);
                var color = tab == view.Tab ? Theme.Readable(Theme.Blue) : Theme.Secondary;
                if (tab == view.Tab) Fill(Theme.Mix(Theme.Background, Theme.Blue, 0.12), rect, 9);
                Glyph(symbols[(int)tab], new RectangleF(rect.X, rect.Y + 3, rect.Width, 24), color);
                var label = SettingsPage.Title(tab);
                String(label, rect.X + (rect.Width - Measure(label, 11, true)) / 2, rect.Y + 28, 11, true, color);
            }

            var viewport = view.Height - view.limit;
            Graphics.SetClip(new RectangleF(0, Top, Width, viewport - Top));
            var y = Top - view.offset;
            foreach (var (index, row) in view.Rows.Index())
            {
                var h = RowHeight(row);
                if (y > viewport) break;
                if (y + h > Top)
                {
                    if (index == view.Focused || index == view.Hovered)
                        Fill(index == view.Focused ? Theme.Mix(Theme.Background, Theme.Blue, 0.13) : Theme.Hover, new RectangleF(10, y + 2, Width - 20, h - 4), 7);
                    if (!row.Compact) Line(y);
                    DrawRow(row, new RectangleF(Left, y, Right - Left, h));
                }
                y += h;
            }
            if (view.limit > 0)
            {
                var track = viewport - Top - 12;
                var length = Math.Max(24, track * track / (track + view.limit));
                Fill(Theme.Track, new RectangleF(Width - 6, Top + 4 + view.offset / view.limit * (track - length), 3, length), 1.5f);
            }
            Graphics.ResetClip();
        }

        private void DrawRow(SettingsRow row, RectangleF frame)
        {
            var y = frame.Y + frame.Height / 2;
            var box = new RectangleF(Left, y - 12, 24, 24);
            void Tile(string symbol, Color color)
            {
                Fill(Theme.Mix(Theme.Background, color, 0.14), box, 6);
                Glyph(symbol, box, Theme.Readable(color));
            }
            switch (row.Action)
            {
                case SettingsAction.Language: Tile("\uE774", Theme.Blue); break;
                case SettingsAction.Login: Tile("\uE7E8", Theme.Green); break;
                case SettingsAction.Tokens: Tile("\uE9D2", Theme.Purple); break;
                case SettingsAction.Updates: Tile("\uE896", Theme.Orange); break;
                case SettingsAction.Add: Tile("\uE710", Theme.Blue); break;
                case SettingsAction.Account: Icon(row.Account!.Provider, box); break;
                case SettingsAction.Integrations or SettingsAction.Shell: Tile("\uE756", Theme.Secondary); break;
                case SettingsAction.AddAccount or SettingsAction.ResetTerminal: Icon(row.Provider!.Value, box); break;
                case SettingsAction.Plugin: Icon(Provider.Claude, box); break;
                case SettingsAction.CursorHooks: Icon(Provider.Cursor, box); break;
            }

            var end = Right;
            switch (row.Control)
            {
                case SettingsControl.Toggle:
                    Fill(row.Selected ? Theme.Blue : Theme.Mix(Theme.Background, Theme.Primary, 0.26), new RectangleF(Right - 32, y - 10, 32, 20), 10);
                    Fill(Color.White, new RectangleF(Right - (row.Selected ? 18 : 30), y - 8, 16, 16), 8);
                    end -= 32;
                    break;
                case SettingsControl.Menu:
                    using (var pen = Round(Theme.Secondary, 1.5f))
                        Graphics.DrawLines(pen, new PointF[] { new(Right - 7, y - 4), new(Right - 3, y), new(Right - 7, y + 4) });
                    end -= 16 + String(row.Value, Right - 16, y - 8, 11.5f, false, Theme.Secondary, alignRight: true, limit: 150);
                    break;
                case SettingsControl.Command:
                    var width = Measure(row.Value, 12, true);
                    var w = Math.Max(54, width + 18);
                    Fill(Theme.Mix(Theme.Background, Theme.Blue, 0.12), new RectangleF(Right - w, y - 12, w, 24), 7);
                    String(row.Value, Right - (w + width) / 2, y - 8, 12, true, Theme.Readable(Theme.Blue));
                    end -= w;
                    break;
                case SettingsControl.Busy:
                    end -= String(row.Value, Right, y - 8, 11, false, Theme.Secondary, alignRight: true);
                    break;
                case SettingsControl.Check:
                    var check = new RectangleF(Right - 18, y - 9, 18, 18);
                    Fill(row.Selected ? Theme.Blue : Theme.Tertiary, check, 5);
                    if (row.Selected) Glyph("\uE73E", check, Color.White);
                    else Fill(Theme.Background, RectangleF.Inflate(check, -1.5f, -1.5f), 3.5f);
                    if (row.Rank is { } rank)
                    {
                        String(rank.ToString(), Left + 20, y - 8, 11, true, Theme.Secondary, alignRight: true);
                        Glyph("\uE70E", MoveFrame(frame, true), rank > 1 ? Theme.Readable(Theme.Blue) : Theme.Tertiary);
                        Glyph("\uE70D", MoveFrame(frame, false), row.CanMoveDown ? Theme.Readable(Theme.Blue) : Theme.Tertiary);
                    }
                    var available = Right - Left - (row.Detail == "" ? 65 : 118) - (row.Rank == null ? 0 : 56);
                    var nameWidth = String(row.Title, Left + 36, y - 9, 12.5f, false, Theme.Primary, limit: available);
                    if (row.Detail != "") String(row.Detail, Left + 44 + nameWidth, y - 8, 11, false, Theme.Secondary);
                    return;
            }
            if (row.Compact)
            {
                String(row.Title, Left + 36, y - 9, 12.5f, false, Theme.Primary, limit: end - Left - 44);
                return;
            }
            String(row.Title, Left + 36, y - (row.Detail == "" ? 9 : 18), 13, true, Theme.Primary, limit: end - Left - 44);
            if (row.Detail != "") String(row.Detail, Left + 36, y + 1, 11.5f, false, Theme.Secondary, limit: end - Left - 44);
        }
    }
}
