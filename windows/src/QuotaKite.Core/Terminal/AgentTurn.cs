namespace QuotaKite;

public static class AgentTurn
{
    /// Each hook is installed only for the lifetime of the foreground process.
    public static SessionTurn? Read(string name, JsonObject? evt, string cwd, SessionTurn? previous)
    {
        if (evt == null) return null;
        if (Str(evt["parentAgentId"]) != null || Str(evt["parent_id"]) != null || Str(evt["subagent_id"]) != null) return previous;
        if (!(Str(evt["cwd"]) is { } dir && Handoff.SameDirectory(dir, cwd)) &&
            (evt["workspace_roots"] as System.Text.Json.Nodes.JsonArray)?.Any(root => Str(root) is { } path && Handoff.SameDirectory(path, cwd)) != true) return null;
        if (name == "agy")
        {
            if (Str(evt["conversation_id"]) is not { } conversation || !Guid.TryParseExact(conversation, "D", out _) ||
                Str(evt["transcript_path"]) is not { Length: > 0 } path ||
                Str(evt["agent_state"]) is not { } status || status is not ("working" or "tool_use" or "reviewing" or "idle" or "error") ||
                Num(evt["pending_input_count"]) > 0) return null;
            var busy = status is not ("idle" or "error") || Is(evt["tool_confirmation_pending"], true) ||
                Num(evt["task_count"]) > 0 || List(evt["subagents"]).Any(agent => Str(Obj(agent)?["status"]) == "running");
            var model = Str(Obj(evt["model"])?["id"]);
            var point = new Handoff.Checkpoint(conversation, path, false, AntigravitySource.Group(model) == null ? null : model);
            var same = previous?.Point == point && (!busy || previous.Phase == TurnPhase.Working);
            var failed = status == "error" && same && point.Model != null && previous!.Phase is TurnPhase.Working or TurnPhase.Limited;
            return new(same ? previous!.Token : Guid.NewGuid(), point, busy ? TurnPhase.Working : failed ? TurnPhase.Limited : TurnPhase.Ready);
        }
        var id = name switch
        {
            "beforeSubmitPrompt" or "stop" => Str(evt["conversation_id"]),
            "userPromptSubmitted" or "agentStop" or "errorOccurred" => Str(evt["sessionId"]),
            "openCodePrompt" or "openCodeIdle" or "openCodeBusy" or "openCodeRetry" => Str(evt["sessionID"]),
            _ => null
        };
        if (id == null || !(name.StartsWith("openCode", StringComparison.Ordinal) ? OpenCodeId(id) : Guid.TryParseExact(id, "D", out _))) return null;
        if (name is "beforeSubmitPrompt" or "userPromptSubmitted" or "openCodePrompt")
            return new(Guid.NewGuid(), new(id, "", false), TurnPhase.Working, Str(evt["generation_id"]));
        if (previous?.Point.Id != id || !previous.Busy) return previous;
        if (previous.TurnId is { } expected && Str(evt["generation_id"]) is { } generation && generation != expected) return previous;
        if (name == "errorOccurred")
            return Str(evt["errorContext"]) == "model_call" && Num(evt["timestamp"]) is { } at && at > 0
                ? previous with { ModelErrorAt = at } : previous;
        var failure = name == "openCodeIdle" ? Str(evt["failure"]) : null;
        var phase = name switch
        {
            "stop" when Str(evt["status"]) == "error" => TurnPhase.Limited,
            "openCodeRetry" => TurnPhase.Retrying,
            "openCodeBusy" => TurnPhase.Working,
            "openCodeIdle" when failure is "quota" or "check" => TurnPhase.Limited,
            _ => TurnPhase.Ready
        };
        return previous with { Phase = phase, Point = previous.Point with { ExplicitLimit = failure == "quota" }, ModelErrorAt = null };
    }

    public static bool OpenCodeId(string id) => id.StartsWith("ses_", StringComparison.Ordinal) &&
        id.Length is >= 12 and <= 68 && id[4..].All(char.IsAsciiLetterOrDigit);

    public static bool ValidTranscript(Handoff.Checkpoint point, string home)
    {
        if (!Guid.TryParseExact(point.Id, "D", out _) || !Path.IsPathFullyQualified(point.Path)) return false;
        bool Matches(string folder) => Handoff.SameDirectory(Path.GetDirectoryName(point.Path)!,
            Path.Combine(home, ".gemini", folder, "brain", point.Id, ".system_generated", "logs"));
        var file = new FileInfo(point.Path);
        if (!file.Exists || file.Name is not ("transcript.jsonl" or "transcript_full.jsonl") ||
            file.Attributes.HasFlag(FileAttributes.ReparsePoint) || (!Matches("antigravity-cli") && !Matches("antigravity"))) return false;
        for (var dir = file.Directory; dir != null; dir = dir.Parent)
        {
            if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint)) return false;
            if (Handoff.SameDirectory(dir.FullName, home)) return true;
        }
        return false;
    }
}
