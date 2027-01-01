namespace QuotaKite;

/// Query the official CLI with a separate home for each account.
public sealed class AntigravitySource : Source
{
    public static string? Group(string? model)
    {
        if (model is not { Length: > 0 and <= 128 } || !model.All(c => char.IsAsciiLetterOrDigit(c) || c is '.' or '_' or '-')) return null;
        if (model.StartsWith("gemini-", StringComparison.OrdinalIgnoreCase)) return "Gemini";
        return model.StartsWith("claude-", StringComparison.OrdinalIgnoreCase) || model.StartsWith("gpt-", StringComparison.OrdinalIgnoreCase)
            ? "Claude/GPT" : null;
    }

    public override IEnumerable<string> Watched => Homes(Provider.Antigravity).Select(home => Path.Combine(home ?? Paths.Home, ".gemini", "antigravity-cli", "conversations"));
    public override TimeSpan? EventGap => TimeSpan.FromMinutes(2);
    public override TimeSpan MaxAge => TimeSpan.FromMinutes(30);
    public override bool WritesWhenQueried => true;

    public static Dictionary<string, string> Environment(string? home)
    {
        var env = new Dictionary<string, string> { ["AGY_CLI_DISABLE_AUTO_UPDATE"] = "true" };
        if (home != null) { env["USERPROFILE"] = env["HOME"] = home; env["AGY_CLI_FORCE_FILE_TOKEN_STORAGE"] = "true"; }
        return env;
    }

    public override IEnumerable<Account> Discover(Settings settings)
    {
        if (Tool.Find("agy") == null) return [];
        // The CLI does not expose the account identity, so use its directory.
        return Homes(Provider.Antigravity).Where(home => Directory.Exists(Path.Combine(home ?? Paths.Home, ".gemini", "antigravity-cli"))).Select(home =>
            home == null ? Default(Provider.Antigravity) : new Account(Provider.Antigravity, Path.GetFileName(home), L("Account ", "账户 ") + Path.GetFileName(home), home, false));
    }

    public override FetchResult Remote(Account account)
    {
        if (Tool.Find("agy") is not { } agy) return Failure.MissingTool("agy");
        var result = Tool.Run(agy, ["usage", "--output-format", "json"], TimeSpan.FromSeconds(30), Environment(account.Home));
        return result?.Status != 0 ? Failure.QueryFailed : FetchResult.Of(ParseUsage(Parse(result.Output), DateTimeOffset.UtcNow));
    }

    public static Reading? ParseUsage(JsonObject? root, DateTimeOffset at) => Reading.From(List(Obj(Obj(root?["command"])?["data"])?["groups"]).SelectMany(group =>
    {
        var name = Str(group["name"])?.StartsWith("Gemini", StringComparison.Ordinal) == true ? "Gemini" : "Claude/GPT";
        return List(group["buckets"]).Select(bucket => Num(bucket["remaining_fraction"]) is { } left
            ? new Window(Str(bucket["window"]) == "5h" ? Kind.FiveHour : Kind.Weekly, (1 - left) * 100, IsoDate(bucket["reset_time"]), name) : null);
    }), at);
}
