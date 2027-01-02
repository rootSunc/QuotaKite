using System.Text.Json;
using System.Text.Json.Nodes;
using QuotaKite;

static class TerminalReplay
{
    public static void Run(string root)
    {
        var source = JsonNode.Parse(File.ReadAllBytes("benches/fixtures/terminal.json"))!;
        var commands = source["commands"]!.AsArray().Select(item =>
        {
            var args = item!["args"]!.Deserialize<string[]>()!;
            var provider = TerminalAgent.Resolve(item["name"]!.ToString(), args);
            var env = item["env"] as JsonObject;
            return new object[] { provider?.ToString().ToLowerInvariant() ?? "",
                provider is { } p && Handoff.Eligible(p, args, key => env?[key]?.ToString()) };
        }).ToArray();
        List<JsonObject?> output = [];
        var point = new Handoff.Checkpoint("main", "log", true);
        SessionTurn? turn = null;
        foreach (var item in source["steps"]!.AsArray())
        {
            var v = item!["data"] as JsonObject ?? [];
            var last = turn?.Token;
            turn = item["name"]!.ToString() switch
            {
                "clear" => null,
                "claude" => SessionTurn.Claude(v, "/project", turn),
                "codex" => SessionTurn.Codex(v, point, turn),
                "tail" => CopilotFailure.Completion(turn!, item["data"]!.ToString()),
                var name => AgentTurn.Read(name, v, "/project", turn)
            };
            var value = JsonSerializer.SerializeToNode(turn) as JsonObject;
            if (value != null) value["Token"] = last == turn!.Token;
            output.Add(value);
        }
        var folder = new LiveSession.Directory(root);
        var accounts = new[] { "a", "b" }.Select(id => new Account(Provider.Claude, id, "", id, id == "a")).ToArray();
        var settings = new Settings { TerminalAccounts = accounts.Select(a => a.Key).ToHashSet() };
        var option = folder.Options(settings, accounts).Single();
        if (!folder.Perform(option)) throw new InvalidDataException();
        folder.Publish(option.Session with { Project = "native", Busy = false });
        var marker = Files.Load<SessionTurn>(Path.Combine(root, "marker")) ?? throw new InvalidDataException();
        Console.Write(JsonSerializer.Serialize(new { commands, steps = output, marker, wrapper = ShellIntegration.Block("/app/it's here") }));
    }
}
