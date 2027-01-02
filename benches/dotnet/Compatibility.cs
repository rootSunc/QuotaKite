using System.Text.Json;
using QuotaKite;

static class Compatibility
{
    public static void Run(string stage, string root, TokenLog[] logs, DateTimeOffset now, QuotaCase[] cases)
    {
        Paths.Local = root;
        const string key = "Claude:work:1";
        var dir = Path.Combine(root, "QuotaBar");
        var path = Path.Combine(dir, "tokens.json");
        var day = TokenStats.Day(0, now);
        var stamp = now.AddTicks(1234567);
        if (stage == "seed")
        {
            var settings = new Settings
            {
                Names = { [key] = "工作" }, Hidden = ["Codex:old"], Tray = { [key] = true },
                Cursor = [new("saved", "Cursor")], Seen = { ["Folder"] = new("old", stamp) },
                Language = Language.Zh, LastUpdateCheck = stamp, LatestRelease = new("v0.7.0", null),
                Keys = [new(Provider.GLM, "key-test@api.z.ai", "Test")],
                TerminalAutoSwitch = true, TerminalAccounts = [key]
            };
            Files.Save(Path.Combine(dir, "settings.json"), settings);
            var weekly = new Window(Kind.Weekly, 80, stamp);
            Cache.Save(new() { [key] = new([weekly], stamp, "Pro"),
                ["Cursor:saved"] = new([weekly, new(Kind.Monthly, 10)], now) });
            var stats = new TokenStats
            {
                Days = { [day] = new() { [Provider.WorkBuddy] = new(7,3), [Provider.Cursor] = new(3,0) } },
                Official = { [day] = new(11,9) }, OfficialAt = stamp,
                Gemini = { ["session"] = new(day, "r1", ["a","b"]) }
            };
            if (!stats.Scan(logs, now)) throw new InvalidDataException("Empty log fixture");
            Files.Save(path, stats);
        }
        else
        {
            var settings = Settings.Load();
            if (Paths.StorageName != "QuotaBar" || settings.Names[key] != "Edited" ||
                settings.Language != Language.Zh || settings.Seen["Folder"].Since != stamp ||
                settings.LastUpdateCheck != stamp || settings.LatestRelease?.Tag != "v0.7.0" ||
                settings.Keys.Single().Provider != Provider.GLM || !settings.Switching(Provider.Claude).Enabled ||
                settings.Switching(Provider.Codex).Enabled || !settings.TerminalAccounts.SetEquals([key]) ||
                !settings.Tray[key] || !settings.Hidden.SetEquals(["Codex:old"])) throw new InvalidDataException("Settings");
            var cache = Cache.Load();
            if (cache[key].Plan != "Updated" || cache[key].Windows.Single().ResetsAt != stamp ||
                cache["Cursor:saved"].Windows.Length != 1) throw new InvalidDataException("Cache");
            var stats = Files.Load<TokenStats>(path)!;
            if (stats.Files.Count != 2 || stats.OfficialAt != stamp || !stats.Gemini["session"].Replies.SetEquals(["a","b"]) ||
                stats.Snapshot().Days[day][Provider.Cursor].All != 20 || stats.Days[day][Provider.WorkBuddy].All != 10 ||
                !stats.Scan(logs, now) || stats.Days[day][Provider.Claude].All != 36 ||
                stats.Days[day][Provider.Codex].All != 321) throw new InvalidDataException("History");
            Files.Save(path, stats);
            return;
        }

        List<int> delays = [];
        List<double[]> windows = [];
        List<string> keys = [KeyStore.Id("sample-identity", "api.z.ai")];
        foreach (var p in ProviderInfo.All)
        {
            var source = Source.All[p];
            keys.Add(new Account(p, "a:b", "", null, true).Key);
            foreach (var age in new[] {0,9,10,59,60,119,120,299,300,899,900,1799,1800,21599,21600,86400})
            foreach (var current in new[] {false,true})
            foreach (var expired in new[] {false,true})
            foreach (var trigger in Enum.GetValues<Trigger>())
                delays.Add((int)(Scheduler.DelayUntilQuery(TimeSpan.FromSeconds(age), expired, current,
                    source.EventGap, source.MaxAge, trigger)?.TotalSeconds ?? -1));
        }
        foreach (var kind in Enum.GetValues<Kind>())
        foreach (var sample in cases)
        {
            var w = new Window(kind, sample.used, now.AddSeconds(sample.reset));
            var r = new Reading([w], now.AddSeconds(-sample.age));
            windows.Add([w.Current(now) ?? -1, Handoff.Usage(r, now) ?? -1,
                w.IsIdle(now) ? 1 : 0, w.IsHigh(now) ? 1 : 0, w.IsEnding(now) ? 1 : 0, w.IsNotStarted(now) ? 1 : 0]);
        }
        var accounts = new[] { "a", "b", "c" }.Select(id => new Account(Provider.Claude, id, id, id, id == "a")).ToArray();
        List<string> choices = [];
        for (int mask = 0; mask < 32; mask++)
        {
            var settings = new Settings { TerminalAutoSwitch = true };
            foreach (var a in accounts) if (a.Id != "a" || (mask & 1) != 0) settings.AllowSharing(a);
            settings.SetCustomOrder((mask & 2) != 0, Provider.Claude, accounts);
            HashSet<string> visited = (mask & 4) == 0 ? [] : [accounts[1].Key];
            var target = Handoff.Next(accounts[0], settings.Approved(Provider.Claude, accounts), visited, (mask & 8) != 0,
                a => a.Id == "a" ? ((mask & 16) == 0 ? 99 : 100) : a.Id == "b" ? 60 : 10, settings.Switching(Provider.Claude));
            choices.Add(target?.Id ?? "-");
        }
        Console.WriteLine(JsonSerializer.Serialize(new { keys, delays, windows, choices }));
    }
}
