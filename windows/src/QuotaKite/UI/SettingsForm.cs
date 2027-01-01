namespace QuotaKite;

/// A settings window outlives the tray popup, including while dialogs or menus have focus.
internal sealed class SettingsForm : Form
{
    private readonly SettingsView view = new();
    private readonly Action<SettingsTab> select;
    private readonly Action<SettingsRow, Point> perform;
    public SettingsTab CurrentTab => view.Tab;
    private float Zoom => DeviceDpi / 96f;

    public SettingsForm(Action<SettingsTab> select, Action<SettingsRow, Point> perform)
    {
        (this.select, this.perform) = (select, perform);
        AutoScaleMode = AutoScaleMode.None;
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        KeyPreview = true;
        DoubleBuffered = true;
        ResizeRedraw = true;
        AccessibleRole = AccessibleRole.Dialog;
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        var round = 2;
        Native.DwmSetWindowAttribute(Handle, 33, ref round, sizeof(int));
    }

    public void Display(SettingsTab tab, SettingsRow[] rows)
    {
        view.Display(tab, rows);
        Text = AccessibleName = SettingsView.Title;
        var area = Screen.FromControl(this).WorkingArea;
        int height = Math.Min((int)Math.Ceiling(Math.Min(610, view.Height) * Zoom), area.Height - 24);
        ClientSize = new Size((int)Math.Ceiling(Canvas.Width * Zoom), height);
        if (Visible && Bottom > area.Bottom - 12) Top = area.Bottom - 12 - height;
        view.SetViewport(height / Zoom);
        Describe();
        Invalidate();
    }

    private void Describe()
    {
        var message = SettingsPage.Title(view.Tab);
        if (view.Focused >= 0)
        {
            var row = view.Rows[view.Focused];
            var value = row.Control is SettingsControl.Toggle or SettingsControl.Check
                ? row.Selected ? L("On", "开启") : L("Off", "关闭") : row.Value;
            if (row.Provider is { } provider) message += "  " + provider.Name();
            message += $"  {row.Title}  {row.Detail}  {value}";
            if (row.Rank is { } rank) message += L($"  Priority {rank}. Alt+Up or Alt+Down to move.", $"  第 {rank} 位，按 Alt 加上下方向键调整。");
        }
        AccessibleDescription = message;
        AccessibilityNotifyClients(AccessibleEvents.DescriptionChange, -1);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var theme = Theme.Apps;
        view.Draw(e.Graphics, theme, Zoom);
        e.Graphics.ResetTransform();
        using var pen = new Pen(theme.Border);
        e.Graphics.DrawRectangle(pen, 0, 0, Width - 1, Height - 1);
    }

    private PointF Local(Point point) => new(point.X / Zoom, point.Y / Zoom);

    // Allow dragging by the title without interfering with the close button.
    protected override void WndProc(ref Message m)
    {
        base.WndProc(ref m);
        if (m.Msg == 0x84 && m.Result == 1) // WM_NCHITTEST, HTCLIENT
        {
            var point = Local(PointToClient(new Point(unchecked((int)m.LParam))));
            if (point.Y < Canvas.Header && !SettingsView.CloseButton.Contains(point)) m.Result = 2; // HTCAPTION
        }
    }

    private void Run(int index)
    {
        if (index < 0 || view.Rows[index].Control == SettingsControl.Busy) return;
        var rect = view.Frame(index);
        perform(view.Rows[index], new Point((int)((rect.Left + 36) * Zoom), Math.Min(Height, (int)((rect.Bottom - 5) * Zoom))));
    }

    private void MoveAccount(int index, bool up)
    {
        if (index < 0 || view.Rows[index] is not { Rank: { } rank } row || (up ? rank <= 1 : !row.CanMoveDown)) return;
        perform(row with { Action = up ? SettingsAction.MoveUp : SettingsAction.MoveDown }, Point.Empty);
        var target = Array.FindIndex(view.Rows, item => item.Action == SettingsAction.Share && item.Account == row.Account);
        if (target >= 0) { view.Focus(target); Describe(); Invalidate(); }
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);
        if (e.Button != MouseButtons.Left) return;
        var point = Local(e.Location);
        view.Focused = -1;
        if (SettingsView.CloseButton.Contains(point)) { Close(); return; }
        foreach (var tab in SettingsView.Tabs)
            if (SettingsView.TabFrame(tab).Contains(point)) { select(tab); return; }
        var index = view.RowAt(point);
        if (index >= 0 && view.Rows[index].Rank != null)
        {
            var frame = view.Frame(index);
            if (SettingsView.MoveFrame(frame, true).Contains(point)) { MoveAccount(index, true); return; }
            if (SettingsView.MoveFrame(frame, false).Contains(point)) { MoveAccount(index, false); return; }
        }
        Run(index);
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        var point = Local(e.Location);
        var index = view.RowAt(point);
        Cursor = index >= 0 || SettingsView.CloseButton.Contains(point) || SettingsView.Tabs.Any(t => SettingsView.TabFrame(t).Contains(point)) ? Cursors.Hand : Cursors.Default;
        if (view.Hovered != index) { view.Hovered = index; Invalidate(); }
    }

    protected override void OnMouseLeave(EventArgs e) { base.OnMouseLeave(e); view.Hovered = -1; Invalidate(); }
    protected override void OnMouseWheel(MouseEventArgs e) { base.OnMouseWheel(e); view.Scroll(-e.Delta / 2f); Invalidate(); }
    protected override void OnDpiChanged(DpiChangedEventArgs e) { base.OnDpiChanged(e); BeginInvoke(() => select(view.Tab)); }

    protected override bool ProcessCmdKey(ref Message message, Keys keys)
    {
        switch (keys)
        {
            case Keys.Escape or (Keys.Control | Keys.W): Close(); return true;
            case Keys.Left or Keys.Right:
                var count = SettingsView.Tabs.Length;
                select(SettingsView.Tabs[((int)view.Tab + (keys == Keys.Left ? count - 1 : 1)) % count]);
                return true;
            case (Keys.Alt | Keys.Up) or (Keys.Alt | Keys.Down):
                MoveAccount(view.Focused, keys == (Keys.Alt | Keys.Up));
                return true;
            case Keys.Down or Keys.Tab or Keys.Up or (Keys.Shift | Keys.Tab) when view.Rows.Length > 0:
                var up = keys is Keys.Up or (Keys.Shift | Keys.Tab);
                var index = view.Focused;
                view.Focus(up ? (index <= 0 ? view.Rows.Length - 1 : index - 1) : (index + 1) % view.Rows.Length);
                Describe();
                Invalidate();
                return true;
            case Keys.Enter or Keys.Space: Run(view.Focused); return true;
        }
        return base.ProcessCmdKey(ref message, keys);
    }
}
