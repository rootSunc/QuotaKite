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
            if (args is ["--quota-hook"]) { Hook(); return 0; }
            if (args.Length < 2 || args[0] is not ("claude" or "codex") || !Path.IsPathFullyQualified(args[1]) || !File.Exists(args[1])) return 127;
            Text.Current = Settings.Load().Language;
            Console.CancelKeyPress += (_, e) => e.Cancel = true;
            return await Run(args[0] == "claude" ? Provider.Claude : Provider.Codex, args[1], args[2..]);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or Win32Exception or InvalidOperationException)
        {
            Console.Error.WriteLine(L("QuotaKite could not start the session.", "QuotaKite 无法启动会话。"));
            return 1;
        }
    }

    private static void Hook()
    {
        if (Environment.GetEnvironmentVariable("QUOTAKITE_SESSION") is not { } directory ||
            Environment.GetEnvironmentVariable("QUOTAKITE_CWD") is not { } cwd) return;
        var path = Path.Combine(directory, "failure");
        using var input = new StreamReader(Console.OpenStandardInput(), Encoding.UTF8);
        var evt = Json.Parse(input.ReadToEnd());
        if (Json.Str(evt?["hook_event_name"]) == "UserPromptSubmit") File.Delete(path);
        else if (Handoff.ClaudeFailure(evt, cwd) is { } point) Files.Save(path, point);
    }

    private static string[] ClaudeArguments(string directory, Handoff.Checkpoint? from)
    {
        var path = Path.Combine(directory, "hooks.json");
        var binary = Environment.ProcessPath!.Replace('\\', '/').Replace("'", "'\\''");
        var hook = new { hooks = new[] { new { type = "command", command = $"'{binary}' --quota-hook" } } };
        File.WriteAllText(path, JsonSerializer.Serialize(new { hooks = new { StopFailure = new[] { hook }, UserPromptSubmit = new[] { hook } } }));
        return from == null ? ["--settings", path] : ["--settings", path, "--resume", from.Path, "--fork-session", Handoff.Prompt];
    }

    private static async Task<int> Run(Provider provider, string tool, string[] args)
    {
        async Task<int> Original()
        {
            var info = new ProcessStartInfo(tool) { UseShellExecute = false };
            foreach (var arg in args) info.ArgumentList.Add(arg);
            using var child = Process.Start(info)!;
            await child.WaitForExitAsync();
            return child.ExitCode;
        }

        if (Console.IsInputRedirected || Console.IsOutputRedirected || !Handoff.Eligible(provider, args, Environment.GetEnvironmentVariable)) return await Original();
        var accounts = Handoff.Accounts(provider, Settings.Load());
        if (accounts.FirstOrDefault(a => a.IsCurrent) is not { } current || accounts.Length < 2) return await Original();
        var session = await Session.Prepare(tool, current, args);
        if (session == null)
        {
            Console.Error.WriteLine(L("QuotaKite could not prepare automatic session recovery.", "QuotaKite 无法准备自动恢复会话。"));
            return await Original();
        }
        HashSet<string> visited = [];
        while (true)
        {
            using var running = session;
            var modes = CaptureModes();
            using var child = Process.Start(running.Cli)!;
            visited.Add(current.Key);
            Handoff.Checkpoint? handled = null;
            while (true)
            {
                if (child.WaitForExit(300)) return child.ExitCode;
                var point = running.Checkpoint;
                if (point == handled) continue;
                handled = point;
                if (point == null || Handoff.Destination(current, point, visited) is not { } next) continue;
                // A prompt, sign-in or consent can change while checking a backup account.
                bool StillWaiting()
                {
                    var approved = Handoff.Accounts(provider, Settings.Load());
                    return approved.Contains(current) && approved.Contains(next) && running.Checkpoint == point && point.Valid(current) && !child.HasExited;
                }
                if (!StillWaiting() || await Session.Prepare(tool, next, [], point) is not { } prepared) continue;
                try
                {
                    if (!StillWaiting()) continue;
                    child.Kill(entireProcessTree: true);
                    await child.WaitForExitAsync();
                    foreach (var (handle, mode) in modes) SetConsoleMode(handle, mode);
                    Console.Error.WriteLine("\u001b[?1049l\u001b[?25h\r\n" + L("QuotaKite · Quota reached. Continuing with another account…",
                        "QuotaKite · 额度已用完，正在切换账户继续任务…"));
                    session = prepared;
                    current = next;
                    break;
                }
                finally { if (session != prepared) prepared.Dispose(); }
            }
        }
    }

    private sealed class Session(string tool) : IDisposable
    {
        private readonly DirectoryInfo directory = Directory.CreateTempSubdirectory("QuotaKite-");
        private CodexTerminal? bridge;
        public ProcessStartInfo Cli { get; } = new(tool) { UseShellExecute = false };

        public static async Task<Session?> Prepare(string tool, Account account, string[] arguments, Handoff.Checkpoint? from = null)
        {
            var session = new Session(tool);
            var cli = session.Cli;
            var folder = session.directory.FullName;
            cli.Environment["QUOTAKITE_SESSION"] = folder;
            cli.Environment["QUOTAKITE_CWD"] = Environment.CurrentDirectory;
            if (account.Home != null) cli.Environment[account.Provider == Provider.Claude ? "CLAUDE_CONFIG_DIR" : "CODEX_HOME"] = account.Home;
            try
            {
                string[] launch;
                if (account.Provider == Provider.Claude) launch = ClaudeArguments(folder, from);
                else
                {
                    session.bridge = new CodexTerminal();
                    launch = await session.bridge.Start(cli, folder, from);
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

        public Handoff.Checkpoint? Checkpoint
        {
            get
            {
                if (bridge != null) return bridge.Checkpoint;
                var marker = Path.Combine(directory.FullName, "failure");
                return File.Exists(marker) ? Files.Load<Handoff.Checkpoint>(marker) : null;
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
