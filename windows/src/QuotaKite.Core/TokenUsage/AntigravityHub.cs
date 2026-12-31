using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace QuotaKite;

/// One local, read-only connection per scan. Never start the desktop app.
internal sealed class AntigravityHub : IDisposable
{
    private readonly HttpClient client;

    private AntigravityHub(int port, string csrf)
    {
        client = new(new SocketsHttpHandler { AllowAutoRedirect = false, UseCookies = false, UseProxy = false })
        {
            BaseAddress = new Uri($"http://127.0.0.1:{port}/exa.language_server_pb.LanguageServerService/"),
            Timeout = TimeSpan.FromSeconds(2),
            MaxResponseContentBufferSize = 8 << 20,
        };
        client.DefaultRequestHeaders.Add("Connect-Protocol-Version", "1");
        client.DefaultRequestHeaders.Add("X-Codeium-Csrf-Token", csrf);
    }

    public static AntigravityHub? Connect()
    {
        if (!OperatingSystem.IsWindows()) return null;
        var folder = Paths.InHome(".gemini", "antigravity", "daemon");
        if (!Directory.Exists(folder)) return null;
        try
        {
            foreach (var file in new DirectoryInfo(folder).EnumerateFiles("hub_*.json"))
            {
                if (file.Length >= 4096 || file.Attributes.HasFlag(FileAttributes.ReparsePoint)) continue;
                var record = Files.ReadJson(file.FullName);
                if (Str(record?["subclientType"]) != "hub" || Num(record!["httpPort"]) is not (>= 1 and <= 65535 and var port)
                    || file.Name != $"hub_{port}.json" || Num(record["pid"]) is not (> 0 and <= int.MaxValue and var pid)
                    || Str(record["csrfToken"]) is not { Length: > 0 } csrf || csrf.Any(c => c is < '!' or > '~')
                    || !OwnsListener((int)pid, (int)port)) continue;
                return new((int)port, csrf);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException) { }
        return null;
    }

    [DllImport("iphlpapi.dll")]
    private static extern int GetExtendedTcpTable([Out] byte[]? table, ref int size, bool sort, int family, int tableClass, int reserved);

    // Check both the binary and the loopback listener. A stale record can point at a reused port.
    private static bool OwnsListener(int pid, int port)
    {
        try
        {
            using var process = Process.GetProcessById(pid);
            var path = process.MainModule?.FileName;
            if (path?.EndsWith(@"\Antigravity\resources\bin\language_server.exe", StringComparison.OrdinalIgnoreCase) != true) return false;
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException or ArgumentException or NotSupportedException) { return false; }

        const int ipv4 = 2, listenersWithPid = 3;
        var size = 0;
        GetExtendedTcpTable(null, ref size, false, ipv4, listenersWithPid, 0);
        if (size is < 4 or > 4_194_304) return false;
        var table = new byte[size];
        if (GetExtendedTcpTable(table, ref size, false, ipv4, listenersWithPid, 0) != 0) return false;
        // MIB_TCPROW_OWNER_PID has six DWORDs. Local address and port are in network byte order.
        var count = BitConverter.ToInt32(table);
        for (int i = 0, pos = 4; i < count && pos + 24 <= size; i++, pos += 24)
            if (BitConverter.ToInt32(table, pos + 20) == pid && BitConverter.ToUInt32(table, pos + 4) == 0x0100007f
                && (table[pos + 8] << 8 | table[pos + 9]) == port) return true;
        return false;
    }

    public JsonObject? Summaries(CancellationToken cancel) => Obj(Request("GetAllCascadeTrajectories", "{}", cancel)?["trajectorySummaries"]);
    public JsonArray? Generations(string id, CancellationToken cancel) =>
        Request("GetCascadeTrajectoryGeneratorMetadata", JsonSerializer.Serialize(new { cascadeId = id }), cancel)?["generatorMetadata"] as JsonArray;

    private JsonObject? Request(string method, string body, CancellationToken cancel)
    {
        try
        {
            using var content = new StringContent(body, Encoding.UTF8, "application/json");
            using var response = client.PostAsync(method, content, cancel).GetAwaiter().GetResult();
            return response.IsSuccessStatusCode ? Parse(response.Content.ReadAsByteArrayAsync(cancel).GetAwaiter().GetResult()) : null;
        }
        catch (Exception e) when (e is HttpRequestException or OperationCanceledException or IOException) { return null; }
    }

    public void Dispose() => client.Dispose();
}
