using System.Diagnostics;

namespace QuotaKite;

/// Only the launcher has the transcript path and can restart its own child.
/// The panel addresses a turn by a random token and sends only the destination key.
public sealed record LiveSession(Guid Token, Provider Provider, string Source, string Project, int Pid, bool Busy)
{
    public sealed record Option(LiveSession Session, string Destination, bool Cancel)
    {
        public string Title => Cancel ? L("Cancel", "取消接续") : Session.Busy ? L("After turn", "本轮后接续") : L("Continue", "接续");
        public string Label => $"{Session.Project} · PID {Session.Pid} · {Title}";
    }

    public sealed class Directory(string? root = null)
    {
        private readonly string folder = root ?? Path.Combine(Paths.Support, "terminal-sessions");
        private string FileName(Guid token) => Path.Combine(folder, token.ToString("D"));
        public void Publish(LiveSession session) => Files.Save(FileName(session.Token) + ".json", session);
        public string? Requested(Guid token)
        {
            var file = FileName(token) + ".request";
            return File.Exists(file) ? Files.Load<string>(file) : null;
        }

        private static void Delete(string path)
        {
            try { File.Delete(path); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }

        public void Cancel(Guid token) => Delete(FileName(token) + ".request");

        public void Remove(Guid token)
        {
            Delete(FileName(token) + ".json");
            Cancel(token);
        }

        private static bool Exited(int pid)
        {
            try { using var process = Process.GetProcessById(pid); return process.HasExited; }
            catch (ArgumentException) { return true; }
            catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException) { return false; }
        }

        private List<LiveSession> Sessions()
        {
            string[] names;
            try { names = System.IO.Directory.GetFiles(folder, "*.json"); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return []; }
            List<LiveSession> result = [];
            foreach (var name in names.Order(StringComparer.Ordinal))
            {
                if (Files.Load<LiveSession>(name) is not { } session || name != FileName(session.Token) + ".json" || session.Pid <= 0) continue;
                if (Exited(session.Pid)) { Remove(session.Token); continue; }
                result.Add(session);
            }
            return result;
        }

        public void CancelRequests(string key)
        {
            foreach (var session in Sessions())
                if (session.Source == key || Requested(session.Token) == key) Cancel(session.Token);
        }

        public List<Option> Options(Settings settings, IEnumerable<Account> accounts)
        {
            var allowed = Handoff.Shared(settings, _ => accounts);
            if (allowed.Length < 2) return [];
            List<Option> options = [];
            foreach (var session in Sessions())
            {
                if (allowed.FirstOrDefault(a => a.Key == session.Source && a.Provider == session.Provider) is not { } source) continue;
                var pending = Requested(session.Token);
                foreach (var target in allowed.Where(a => pending == null || pending == a.Key))
                    if (Handoff.ManualTarget(target.Key, source, allowed) != null)
                        options.Add(new(session, target.Key, pending != null));
            }
            return options;
        }

        public bool Perform(Option option)
        {
            var session = option.Session;
            var token = session.Token;
            if (Files.Load<LiveSession>(FileName(token) + ".json") is not { } live || live.Token != token || live.Source != session.Source ||
                live.Provider != session.Provider || live.Pid != session.Pid) return false;
            if (option.Cancel)
            {
                if (Requested(token) != option.Destination) return false;
                Cancel(token);
                return Requested(token) == null;
            }
            if (Requested(token) != null) return false;
            Files.Save(FileName(token) + ".request", option.Destination);
            return Requested(token) == option.Destination;
        }
    }

    /// Retire the previous address, including any queued request, on a new prompt or exit.
    public sealed class Publisher : IDisposable
    {
        public Directory Directory { get; } = new();
        private LiveSession? published;
        private readonly string project = Path.GetFileName(Environment.CurrentDirectory);

        public void Update(SessionTurn? turn, Account account)
        {
            if (published != null && published.Token != turn?.Token)
            {
                Directory.Remove(published.Token);
                published = null;
            }
            if (turn == null) return;
            var session = new LiveSession(turn.Token, account.Provider, account.Key, project, Environment.ProcessId, turn.Busy);
            if (session != published)
            {
                Directory.Publish(session);
                published = session;
            }
        }

        public void Dispose() { if (published != null) Directory.Remove(published.Token); }
    }
}
