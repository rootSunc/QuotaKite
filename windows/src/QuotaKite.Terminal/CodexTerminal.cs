using System.Diagnostics;
using System.Net.WebSockets;
using System.Text.Json;
using System.Text.Json.Nodes;
using static QuotaKite.Json;

namespace QuotaKite;

/// The official TUI answers approvals. Our connection only observes the root thread.
internal sealed class CodexTerminal : IDisposable
{
    private readonly Process server = new();
    private readonly ClientWebSocket socket = new();
    private readonly CancellationTokenSource stop = new();
    private readonly TaskCompletionSource<string?> ready = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly string cwd = Environment.CurrentDirectory;
    private volatile Handoff.Checkpoint? failure;
    public Handoff.Checkpoint? Checkpoint => failure;
    private bool running;

    public void Dispose()
    {
        stop.Cancel();
        socket.Dispose();
        if (running && !server.HasExited) server.Kill(true);
        server.Dispose();
        stop.Dispose();
    }

    public async Task<string[]> Start(ProcessStartInfo cli, string directory, Handoff.Checkpoint? from)
    {
        var key = Path.Combine(directory, "key");
        var secret = Guid.NewGuid().ToString() + Guid.NewGuid();
        await File.WriteAllTextAsync(key, secret);
        var address = new TaskCompletionSource<Uri>(TaskCreationOptions.RunContinuationsAsynchronously);
        var info = server.StartInfo;
        info.FileName = cli.FileName;
        info.UseShellExecute = false;
        info.CreateNoWindow = true;
        info.RedirectStandardError = info.RedirectStandardInput = info.RedirectStandardOutput = true;
        foreach (var pair in cli.Environment) info.Environment[pair.Key] = pair.Value;
        foreach (var arg in new[] { "app-server", "--listen", "ws://127.0.0.1:0", "--ws-auth", "capability-token", "--ws-token-file", key })
            info.ArgumentList.Add(arg);
        server.ErrorDataReceived += (_, e) =>
        {
            const string prefix = "listening on: ";
            if (e.Data == null) address.TrySetException(new IOException());
            else if (e.Data.Trim() is var line && line.StartsWith(prefix + "ws://127.0.0.1:", StringComparison.Ordinal)
                && Uri.TryCreate(line[prefix.Length..], UriKind.Absolute, out var uri) && uri.Host == "127.0.0.1" && uri.Port > 0) address.TrySetResult(uri);
        };
        running = server.Start();
        server.BeginErrorReadLine();
        server.BeginOutputReadLine();
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var endpoint = await address.Task.WaitAsync(timeout.Token);
        socket.Options.Proxy = null;
        socket.Options.SetRequestHeader("Authorization", "Bearer " + secret);
        await socket.ConnectAsync(endpoint, timeout.Token);
        _ = Observe(from, stop.Token);
        var fork = await ready.Task.WaitAsync(timeout.Token);
        File.Delete(key);
        cli.Environment["QUOTAKITE_SERVER_TOKEN"] = secret;
        string[] args = ["--remote", endpoint.ToString(), "--remote-auth-token-env", "QUOTAKITE_SERVER_TOKEN"];
        return fork == null ? [.. args, "-C", cwd] : [.. args, "resume", fork, Handoff.Prompt];
    }

    private async Task Observe(Handoff.Checkpoint? from, CancellationToken token)
    {
        Task Send(object message) => socket.SendAsync(new ArraySegment<byte>(JsonSerializer.SerializeToUtf8Bytes(message)), WebSocketMessageType.Text, true, token);
        try
        {
            await Send(new { method = "initialize", id = 1, @params = new { clientInfo = new { name = "quotakite", version = "1" }, capabilities = new { experimentalApi = true } } });
            Handoff.Checkpoint? root = null;
            bool attached = false;
            var buffer = new byte[16384];
            while (!token.IsCancellationRequested)
            {
                using var message = new MemoryStream();
                WebSocketReceiveResult chunk;
                do
                {
                    chunk = await socket.ReceiveAsync(new ArraySegment<byte>(buffer), token);
                    if (chunk.MessageType == WebSocketMessageType.Close || message.Length + chunk.Count > 32 * 1024 * 1024) throw new IOException();
                    message.Write(buffer, 0, chunk.Count);
                } while (!chunk.EndOfMessage);
                if (Parse(message.GetBuffer().AsSpan(0, (int)message.Length)) is not { } evt) continue;
                var method = Str(evt["method"]);
                var id = Num(evt["id"]);
                var result = Obj(evt["result"]);
                var parameters = Obj(evt["params"]);
                if (method == null && id == 1)
                {
                    if (result == null) throw new IOException();
                    await Send(new { method = "initialized" });
                    if (from != null)
                        await Send(new { method = "thread/fork", id = 2, @params = new { threadId = from.Id, path = from.Path, cwd, excludeTurns = true } });
                    else ready.TrySetResult(null);
                }
                if (method == "thread/started" || method == null && id == 2)
                {
                    var thread = Obj((result ?? parameters)?["thread"]);
                    if (thread?["parentThreadId"] == null && Str(thread?["id"]) is { } tid && Str(thread?["path"]) is { } path &&
                        Str(thread?["cwd"]) is { } dir && Handoff.SameDirectory(dir, cwd))
                    {
                        if (id == 2)
                        {
                            if (tid == from?.Id || Str(thread?["forkedFromId"]) != from?.Id) throw new IOException();
                            attached = true;
                            ready.TrySetResult(tid);
                        }
                        if (root == null || id == 2) root = new(tid, path, true);
                    }
                    else if (id == 2) throw new IOException();
                }
                if (root == null) continue;
                if (method == "thread/status/changed" && Str(parameters?["threadId"]) == root.Id && Str(Obj(parameters?["status"])?["type"]) == "active")
                {
                    failure = null;
                    // A new rollout doesn't exist on disk until the first turn starts.
                    if (!attached)
                    {
                        await Send(new { method = "thread/resume", id = 3, @params = new { threadId = root.Id, excludeTurns = true } });
                        attached = true;
                    }
                }
                if (id == 3 && evt["error"] != null) attached = false;
                if (Handoff.CodexFailure(evt, root.Id)) failure = root;
            }
        }
        catch (Exception e) when (e is IOException or WebSocketException or OperationCanceledException or InvalidOperationException)
        {
            ready.TrySetException(e);
        }
    }
}
