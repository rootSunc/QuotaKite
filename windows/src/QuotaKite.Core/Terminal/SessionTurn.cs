using static QuotaKite.Json;

namespace QuotaKite;

public enum TurnPhase { Working, Retrying, Ready, Limited }

/// A request belongs to a single turn. Its token survives completion but never the next prompt.
public sealed record SessionTurn(Guid Token, Handoff.Checkpoint Point, TurnPhase Phase, string? TurnId = null, double? ModelErrorAt = null)
{
    [System.Text.Json.Serialization.JsonIgnore]
    public bool Busy => Phase is TurnPhase.Working or TurnPhase.Retrying;

    public static SessionTurn? Claude(JsonObject? evt, string cwd, SessionTurn? previous)
    {
        if (evt?["agent_id"] != null) return previous;
        var name = Str(evt?["hook_event_name"]);
        if (name is not ("UserPromptSubmit" or "Stop" or "StopFailure" or "Interrupt") ||
            Str(evt?["cwd"]) is not { } dir || !Handoff.SameDirectory(dir, cwd) ||
            Str(evt?["session_id"]) is not { } id || Str(evt?["transcript_path"]) is not { } path) return null;
        var failure = Handoff.ClaudeFailure(evt, cwd);
        var point = failure ?? new Handoff.Checkpoint(id, path, false);
        if (name == "UserPromptSubmit") return new(Guid.NewGuid(), point, TurnPhase.Working);
        if (previous != null && (previous.Point.Id != id || previous.Point.Path != path)) return previous;
        return new(previous?.Token ?? Guid.NewGuid(), point, failure == null ? TurnPhase.Ready : TurnPhase.Limited);
    }

    public static SessionTurn? Codex(JsonObject evt, Handoff.Checkpoint root, SessionTurn? previous)
    {
        var parameters = Obj(evt["params"]);
        if (Str(parameters?["threadId"]) != root.Id) return previous;
        var method = Str(evt["method"]);
        var turn = Obj(parameters?["turn"]);
        var id = Str(turn?["id"]);
        if (method == "thread/status/changed" && Str(Obj(parameters?["status"])?["type"]) == "active")
            return previous?.Phase == TurnPhase.Working ? previous : new(Guid.NewGuid(), root, TurnPhase.Working);
        if (method == "turn/started")
        {
            if (id != null && previous?.TurnId == id) return previous;
            var token = previous is { Phase: TurnPhase.Working, TurnId: null } ? previous.Token : Guid.NewGuid();
            return new(token, root, TurnPhase.Working, id);
        }
        if (method != "turn/completed" || Str(turn?["status"]) is not ("completed" or "interrupted" or "failed")) return previous;
        if (previous?.TurnId is { } expected && (expected != id || previous.Phase != TurnPhase.Working)) return previous;
        var phase = Handoff.CodexFailure(evt, root.Id) ? TurnPhase.Limited : TurnPhase.Ready;
        return new(previous?.Token ?? Guid.NewGuid(), root, phase, id);
    }
}
