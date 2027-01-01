using System.Text.Json;
using System.Text.Json.Nodes;

namespace QuotaKite;

/// Some interactive Cursor versions dispatch prompt and stop events only
/// when those hooks occur in the user or project configuration.
public sealed class CursorHooks(string path, string binary)
{
    public static readonly string[] Events = ["sessionStart", "beforeSubmitPrompt", "stop", "sessionEnd"];
    public static CursorHooks Current => new(Paths.InHome(".cursor", "hooks.json"), Path.Combine(AppContext.BaseDirectory, "QuotaKite.Terminal.exe"));

    private string Command(string evt) => $"\"{binary}\" --quota-hook cursor-{evt}";

    public bool Installed
    {
        get
        {
            var hooks = Obj(Files.ReadJson(path)?["hooks"]);
            return Events.All(evt => List(hooks?[evt]).Any(item => Str(item["command"]) == Command(evt)));
        }
    }

    public void SetInstalled(bool install)
    {
        if (new FileInfo(path).LinkTarget != null) throw new IOException(L("The hooks file is a link.", "钩子配置文件是链接。"));
        var original = File.Exists(path) ? File.ReadAllBytes(path) : null;
        var root = original == null ? new JsonObject { ["version"] = 1 } : Parse(original);
        if (root == null || root["version"] != null && Num(root["version"]) != 1) throw new InvalidDataException();
        root["hooks"] ??= new JsonObject();
        var hooks = Obj(root["hooks"]) ?? throw new InvalidDataException();
        foreach (var evt in Events)
        {
            hooks[evt] ??= new JsonArray();
            if (hooks[evt] is not JsonArray list) throw new InvalidDataException();
            for (var i = list.Count - 1; i >= 0; i--)
            {
                if (list[i] is not JsonObject item) throw new InvalidDataException();
                if (Str(item["command"]) == Command(evt)) list.RemoveAt(i);
            }
            if (install) list.Add(new JsonObject { ["command"] = Command(evt) });
            if (list.Count == 0) hooks.Remove(evt);
        }
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var temp = path + "." + Guid.NewGuid().ToString("N");
        try
        {
            File.WriteAllBytes(temp, JsonSerializer.SerializeToUtf8Bytes(root, new JsonSerializerOptions { WriteIndented = true }));
            if (original != null && !original.SequenceEqual(File.ReadAllBytes(path))) throw new IOException();
            File.Move(temp, path, overwrite: original != null);
        }
        finally { File.Delete(temp); }
    }
}
