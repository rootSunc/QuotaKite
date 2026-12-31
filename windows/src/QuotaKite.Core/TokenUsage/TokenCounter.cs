using System.Diagnostics;

namespace QuotaKite;

/// Reads new log entries every 5 minutes and, when signed in to Cursor, its official records once an hour. Independent of quota queries; use public members only on the UI thread
public sealed class TokenCounter(Action<Action> post) : IDisposable
{
    public TokenStats Stats { get; private set; } = new();
    public bool IsEnabled { get; private set; }
    public bool IsScanning { get; private set; }
    public event Action? Changed;

    private static string File => Path.Combine(Paths.Support, "tokens.json");
    private Task last = Task.CompletedTask;
    private TokenStats saved = new();   // Access only in the background task.
    private DateTimeOffset asked;       // Last official query, including failed ones. Used only in the background task
    private CancellationTokenSource stop = new();
    private Timer? timer;
    private bool again;                 // Run another scan if a request arrives during this one.

    /// Run tasks in order on a low-priority background thread.
    private void Run(Action action) => last = last.ContinueWith(_ =>
    {
        var thread = Thread.CurrentThread;
        thread.Priority = ThreadPriority.BelowNormal;
        try { action(); } finally { thread.Priority = ThreadPriority.Normal; }
    }, CancellationToken.None, TaskContinuationOptions.None, TaskScheduler.Default);

    public void Start()
    {
        if (IsEnabled) return;
        IsEnabled = true;
        stop = new();
        Run(() => { saved = Files.Load<TokenStats>(File) ?? new(); Publish(saved); });
        timer = new Timer(_ => post(Refresh), null, TimeSpan.FromMinutes(5), TimeSpan.FromMinutes(5));
        Refresh();
    }

    /// Stop counting and delete saved totals.
    public void Stop()
    {
        Dispose();
        Run(() =>
        {
            saved = new();
            try { System.IO.File.Delete(File); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            Publish(saved);
        });
    }

    /// Stop counting and keep saved totals.
    public void Dispose()
    {
        IsEnabled = false;
        stop.Cancel();
        timer?.Dispose();
        timer = null;
    }

    public void Refresh()
    {
        if (!IsEnabled) return;
        if (IsScanning) { again = true; return; }
        IsScanning = true;
        var cancel = stop.Token;
        Run(() =>
        {
            Stopwatch shown = Stopwatch.StartNew(), stored = Stopwatch.StartNew(), total = Stopwatch.StartNew();
            var changed = false;
            try
            {
                // Save progress during large initial scans so they can resume after a restart.
                changed = saved.Scan(TokenLogs.All, DateTimeOffset.UtcNow, cancel, () =>
                {
                    if (shown.Elapsed.TotalSeconds > 1) { Publish(saved); shown.Restart(); }
                    if (stored.Elapsed.TotalSeconds > 15 && !cancel.IsCancellationRequested) { Files.Save(File, saved); stored.Restart(); }
                });
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            // An incompatible desktop response must not stall the other token sources.
            try { changed |= GeminiTokens.Scan(saved, cancel); }
            catch (Exception e) when (e is System.Text.Json.JsonException or ArgumentException or FormatException) { }
            if (changed && !cancel.IsCancellationRequested) Files.Save(File, saved);
            var now = DateTimeOffset.UtcNow;
            if (!cancel.IsCancellationRequested && (now - asked).TotalHours >= 1 && (now - saved.OfficialAt).TotalHours >= 1)
            {
                asked = now;
                if (saved.UpdateOfficial(now, CursorSource.Usage) && !cancel.IsCancellationRequested) Files.Save(File, saved);
            }
            if (total.Elapsed.TotalSeconds > 2) GC.Collect(2, GCCollectionMode.Aggressive, true, true);   // Return memory after large scans.
            var result = saved.Snapshot();
            post(() =>
            {
                IsScanning = false;
                if (IsEnabled) Stats = result;
                Changed?.Invoke();
                if (again) { again = false; Refresh(); }
            });
        });
    }

    private void Publish(TokenStats stats)
    {
        var copy = stats.Snapshot();
        post(() => { Stats = copy; Changed?.Invoke(); });
    }
}
