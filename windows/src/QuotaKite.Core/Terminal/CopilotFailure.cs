using System.Globalization;
using System.Text;

namespace QuotaKite;

/// Copilot runs errorOccurred before retrying. Only a subsequent terminal
/// session.error can release the turn. Never persist any part of the log.
public sealed class CopilotFailure
{
    private (SessionTurn Turn, DateTimeOffset Date, SessionTurn Result)? last;

    public SessionTurn Check(SessionTurn turn)
    {
        if (turn.Phase != TurnPhase.Working || turn.ModelErrorAt == null || !Guid.TryParseExact(turn.Point.Id, "D", out _)) return turn;
        var path = Paths.InHome(".copilot", "session-state", turn.Point.Id, "events.jsonl");
        try
        {
            if (Files.Modified(path) is not { } date) return turn;
            if (last is { } cached && cached.Turn == turn && cached.Date == date) return cached.Result;
            using var file = Files.Open(path);
            const int bound = 65536;
            var bytes = new byte[Math.Min(bound, file.Length)];
            file.Seek(-bytes.Length, SeekOrigin.End);
            file.ReadExactly(bytes);
            var result = Completion(turn, Encoding.UTF8.GetString(bytes));
            last = (turn, date, result);
            return result;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return turn; }
    }

    public static SessionTurn Completion(SessionTurn turn, string tail)
    {
        if (turn.ModelErrorAt is not { } at) return turn;
        foreach (var line in tail.Split('\n', StringSplitOptions.RemoveEmptyEntries).Reverse())
        {
            var evt = Parse(line);
            var type = Str(evt?["type"]);
            if (type is "session.usage_checkpoint" or "hook.start" or "hook.end") continue;
            if (type != "session.error" || evt!["agentId"] != null ||
                !DateTimeOffset.TryParse(Str(evt["timestamp"]), CultureInfo.InvariantCulture, DateTimeStyles.None, out var time) ||
                time.ToUnixTimeMilliseconds() < at || Obj(evt["data"]) is not { } data || data["parentToolCallId"] != null ||
                Str(data["errorType"]) is not { } kind || Is(data["eligibleForAutoSwitch"], true)) return turn;
            var code = Str(data["errorCode"]) ?? Str(data["providerErrorCode"]);
            var exhausted = code is "quota_exceeded" or "session_quota_exceeded";
            var limited = kind == "quota" && (exhausted || code == null) ||
                kind == "query" && Num(data["statusCode"]) == 402 && exhausted;
            return new(turn.Token, turn.Point with { ExplicitLimit = limited && exhausted }, limited ? TurnPhase.Limited : TurnPhase.Ready);
        }
        return turn;
    }
}
