using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace QuotaKite;

internal static class Program
{
    private static async Task<int> Main(string[] args)
    {
        try
        {
            if (args is ["--quota-hook", ..]) { Hook(args.ElementAtOrDefault(1)); return 0; }
            if (args.Length < 2 || !TerminalAgent.Commands.Contains(args[0]) || !Path.IsPathFullyQualified(args[1]) || !File.Exists(args[1])) return 127;
            Text.Current = Settings.Load().Language;
            Console.CancelKeyPress += (_, e) => e.Cancel = true;
            return await Run(args[0], args[1], args[2..]);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or Win32Exception or InvalidOperationException)
        {
            Console.Error.WriteLine(L("QuotaKite could not start the session.", "QuotaKite 无法启动会话。"));
            return 1;
        }
    }

    private static void Hook(string? name)
    {
        if (Environment.GetEnvironmentVariable("QUOTAKITE_SESSION") is not { } directory ||
            Environment.GetEnvironmentVariable("QUOTAKITE_CWD") is not { } cwd) return;
        if (name?.StartsWith("cursor-", StringComparison.Ordinal) == true)
        {
            if (Environment.GetEnvironmentVariable("QUOTAKITE_CURSOR_SESSION") != directory) return;
            name = name["cursor-".Length..];
        }
        var path = Path.Combine(directory, "turn");
        using var input = new StreamReader(Console.OpenStandardInput(), Encoding.UTF8);
        var evt = Json.Parse(input.ReadToEnd());
        var previous = Files.Load<SessionTurn>(path);
        // Copilot may issue sessionStart concurrently with the first prompt.
        if (name == "sessionStart" && Json.Str(evt?["sessionId"]) is { } id && (previous == null || previous.Point.Id == id)) return;
        var turn = name == null ? SessionTurn.Claude(evt, cwd, previous) : AgentTurn.Read(name, evt, cwd, previous);
        if (turn != null) Files.Save(path, turn);
        else File.Delete(path);
    }

    private static string[] ClaudeArguments(string directory, Handoff.Checkpoint? from)
    {
        var path = Path.Combine(directory, "hooks.json");
        var binary = Environment.ProcessPath!.Replace('\\', '/').Replace("'", "'\\''");
        var hook = new { hooks = new[] { new { type = "command", command = $"'{binary}' --quota-hook" } } };
        string[] events = ["SessionStart", "UserPromptSubmit", "Stop", "StopFailure", "Interrupt"];
        File.WriteAllText(path, JsonSerializer.Serialize(new { hooks = events.ToDictionary(name => name, _ => new[] { hook }) }));
        return from == null ? ["--settings", path] : ["--settings", path, "--resume", from.Path, "--fork-session", Handoff.Prompt];
    }

    private static bool IsCursorAlias(string tool)
    {
        if (Tool.Find("cursor-agent") is not { } cursor) return false;
        static string Resolve(string path) => File.ResolveLinkTarget(path, true)?.FullName ?? path;
        return Handoff.SameDirectory(Resolve(cursor), Resolve(tool));
    }

    private static async Task<int> Run(string command, string tool, string[] args)
    {
        async Task<int> Original(Account? account = null)
        {
            var info = new ProcessStartInfo(tool) { UseShellExecute = false };
            if (account != null)
            {
                if (AgentLaunch.Variables(account, args, false) is not { } extra)
                {
                    Console.Error.WriteLine(L("QuotaKite · Selected sign-in unavailable.", "QuotaKite · 无法使用所选账户登录。"));
                    return 1;
                }
                foreach (var (key, value) in extra) info.Environment[key] = value;
            }
            foreach (var arg in args) info.ArgumentList.Add(arg);
            using var child = Process.Start(info)!;
            await child.WaitForExitAsync();
            return child.ExitCode;
        }

        if (Console.IsInputRedirected || Console.IsOutputRedirected ||
            TerminalAgent.Resolve(command, args) is not { } provider ||
            command == "agent" && !IsCursorAlias(tool) ||
            !Handoff.Eligible(provider, args, Environment.GetEnvironmentVariable)) return await Original();
        var launch = Handoff.Plan(provider, Settings.Load(), Source.All[provider].Discover);
        if (launch == null)
        {
            Console.Error.WriteLine(L("QuotaKite · Selected account unavailable. Choose another account in the quota panel.",
                "QuotaKite · 所选账户不可用，请在额度面板中切换账户。"));
            return 1;
        }
        if (launch.Account != null && TerminalAgent.Service(args) is { } service && !launch.Account.Matches(service)) return await Original();
        if (!launch.Managed || launch.Account is not { } current) return await Original(launch.Account);
        var session = await Session.Prepare(tool, current, args);
        if (session == null)
        {
            Console.Error.WriteLine(L("QuotaKite could not prepare session switching.", "QuotaKite 无法准备会话切换。"));
            return await Original(current);
        }
        HashSet<string> visited = [];
        while (true)
        {
            using var running = session;
            var modes = CaptureModes();
            using var child = Process.Start(running.Cli)!;
            visited.Add(current.Key);
            using var live = new LiveSession.Publisher();
            SessionTurn? handled = null;
            while (true)
            {
                if (child.WaitForExit(300)) return child.ExitCode;
                var turn = running.Turn;
                live.Update(turn, current);
                if (turn == null || turn.Phase == TurnPhase.Working) continue;
                var point = turn.Point;
                var request = live.Directory.Requested(turn.Token);
                // Manual requests remain queued during the client's retry backoff.
                if (turn.Busy && request != null) continue;
                Account[] Approved() => request == null ? Handoff.Accounts(provider, Settings.Load())
                    : Handoff.Shared(Settings.Load(), Source.All[provider].Discover);
                Session? prepared = null;
                try
                {
                    Account? next;
                    if (request != null) next = Handoff.ManualTarget(request, current, Approved());
                    else
                    {
                        if (turn.Phase is not (TurnPhase.Limited or TurnPhase.Retrying) || handled == turn) continue;
                        handled = turn;
                        next = Handoff.Destination(current, point, visited);
                    }
                    if (next == null) continue;
                    // Recheck the turn, sign-ins, request and consent around fork preparation.
                    bool StillWaiting()
                    {
                        var approved = Approved();
                        if (running.Turn != turn)
                        {
                            // The live quota query outlasted the backoff. Try again on the next pause.
                            if (turn.Phase == TurnPhase.Retrying) handled = null;
                            return false;
                        }
                        return approved.Contains(current) && approved.Contains(next) &&
                            live.Directory.Requested(turn.Token) == request && point.Valid(current) && !child.HasExited;
                    }
                    if (!StillWaiting()) continue;
                    prepared = await Session.Prepare(tool, next, provider.UsesOpenCode() ? args : [], point);
                    if (prepared == null)
                    {
                        // A cached quota can outlive a sign-in. Only automatic switches may try the next account.
                        if (request == null) { visited.Add(next.Key); handled = null; }
                        continue;
                    }
                    if (!StillWaiting()) continue;
                    child.Kill(entireProcessTree: true);
                    await child.WaitForExitAsync();
                    foreach (var (handle, mode) in modes) SetConsoleMode(handle, mode);
                    var message = request == null
                        ? L("QuotaKite · Quota reached. Continuing with another account…", "QuotaKite · 额度已用完，正在切换账户继续任务…")
                        : L("QuotaKite · Continuing with the selected account…", "QuotaKite · 正在用所选账户继续任务…");
                    Console.Error.WriteLine("\u001b[?1049l\u001b[?25h\r\n" + message);
                    session = prepared;
                    current = next;
                    break;
                }
                finally
                {
                    if (session != prepared)
                    {
                        prepared?.Dispose();
                        if (request != null && live.Directory.Requested(turn.Token) == request)
                        {
                            live.Directory.Cancel(turn.Token);
                            Console.Error.WriteLine(L("QuotaKite · Could not switch. Check the session and approved accounts.",
                                "QuotaKite · 未能切换，请检查会话和已授权的账户。"));
                        }
                    }
                }
            }
        }
    }

    private sealed class Session(string tool) : IDisposable
    {
        private readonly DirectoryInfo directory = Directory.CreateTempSubdirectory("QuotaKite-");
        private CodexTerminal? bridge;
        private CopilotFailure? copilot;
        public ProcessStartInfo Cli { get; } = new(tool) { UseShellExecute = false };

        public static async Task<Session?> Prepare(string tool, Account account, string[] arguments, Handoff.Checkpoint? from = null)
        {
            var session = new Session(tool);
            var cli = session.Cli;
            var folder = session.directory.FullName;
            cli.Environment["QUOTAKITE_SESSION"] = folder;
            cli.Environment["QUOTAKITE_CWD"] = Environment.CurrentDirectory;
            try
            {
                if (AgentLaunch.Variables(account, arguments, true) is not { } extra) throw new IOException();
                foreach (var (key, value) in extra) cli.Environment[key] = value;
                string[] launch;
                if (account.Provider == Provider.Claude) launch = ClaudeArguments(folder, from);
                else if (account.Provider == Provider.Codex)
                {
                    session.bridge = new CodexTerminal();
                    launch = await session.bridge.Start(cli, folder, from);
                }
                else
                {
                    if (account.Provider == Provider.Copilot) session.copilot = new CopilotFailure();
                    if (account.Provider.UsesOpenCode() && from != null)
                    {
                        cli.Environment["QUOTAKITE_RESUME"] = from.Id;
                        cli.Environment["QUOTAKITE_PROMPT"] = Handoff.Prompt;
                    }
                    var connected = account.Provider == Provider.Cursor && CursorHooks.Current.Installed;
                    if (connected) cli.Environment["QUOTAKITE_CURSOR_SESSION"] = folder;
                    launch = AgentLaunch.Arguments(account.Provider, folder, from, connected);
                }
                foreach (var arg in launch.Concat(arguments)) cli.ArgumentList.Add(arg);
                return session;
            }
            catch (Exception e) when (e is IOException or OperationCanceledException or System.Net.WebSockets.WebSocketException
                or InvalidOperationException or Win32Exception or UnauthorizedAccessException)
            {
                session.Dispose();
                return null;
            }
        }

        public SessionTurn? Turn
        {
            get
            {
                if (bridge != null) return bridge.Turn;
                var marker = Path.Combine(directory.FullName, "turn");
                var state = File.Exists(marker) ? Files.Load<SessionTurn>(marker) : null;
                return state != null && copilot != null ? copilot.Check(state) : state;
            }
        }

        public void Dispose()
        {
            bridge?.Dispose();
            try { directory.Delete(recursive: true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
    }

    private static List<(nint, uint)> CaptureModes()
    {
        List<(nint, uint)> modes = [];
        if (OperatingSystem.IsWindows())
            foreach (var id in new[] { -10, -11, -12 })
            {
                var handle = GetStdHandle(id);
                if (GetConsoleMode(handle, out var mode)) modes.Add((handle, mode));
            }
        return modes;
    }

    [DllImport("kernel32")] private static extern nint GetStdHandle(int id);
    [DllImport("kernel32")] private static extern bool GetConsoleMode(nint handle, out uint mode);
    [DllImport("kernel32")] private static extern bool SetConsoleMode(nint handle, uint mode);
}
