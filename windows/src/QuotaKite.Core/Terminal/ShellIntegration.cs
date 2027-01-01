using System.Text;

namespace QuotaKite;

public sealed class ShellIntegration(string profile)
{
    private const string Start = "\r\n# >>> QuotaKite terminal >>>\r\n";
    private const string End = "# <<< QuotaKite terminal <<<\r\n";

    private const string Version = "# v2\r\n";
    public bool Installed => Contents.Contains(Start, StringComparison.Ordinal);
    public bool NeedsUpdate => Installed && !Contents.Contains(Start + Version, StringComparison.Ordinal);
    private string Contents
    {
        get
        {
            try { return File.Exists(profile) ? File.ReadAllText(profile) : ""; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return ""; }
        }
    }

    public static string Block(string binary)
    {
        var path = "'" + binary.Replace("'", "''") + "'";
        string Function(string name) => $$"""
            if (!(Test-Path Function:\{{name}}) -and !(Test-Path Alias:\{{name}})) {
                function global:{{name}} {
                    $tool = Get-Command {{name}} -CommandType Application -ErrorAction Stop | Select-Object -First 1
                    if ($MyInvocation.ExpectingInput) {
                        $input | & $tool.Source @args
                    } elseif ($args.Count -le {{(name == "opencode" ? 2 : 1)}} -and $tool.Extension -eq '.exe' -and (Test-Path -LiteralPath {{path}})) {
                        & {{path}} {{name}} $tool.Source @args
                    } else {
                        & $tool.Source @args
                    }
                }
            }
            """;
        return Start + Version + string.Join("\n", TerminalAgent.Commands.Select(Function)).ReplaceLineEndings("\r\n") + "\r\n" + End;
    }

    public static string Edit(string text, string binary, bool install)
    {
        var parts = text.Split(Start);
        if (parts.Length == 1 && !text.Contains(End, StringComparison.Ordinal)) return install ? text + Block(binary) : text;
        if (parts.Length != 2 || text.Split(End).Length != 2 || !parts[1].Contains(End, StringComparison.Ordinal))
            throw new InvalidDataException(L("Check the QuotaKite markers in the profile.", "请检查配置文件中的 QuotaKite 标记。"));
        return parts[0] + (install ? Block(binary) : "") + parts[1].Split(End)[1];
    }

    public void SetInstalled(bool install, string binary)
    {
        if (!Path.IsPathFullyQualified(profile)) throw new IOException(L("Profile location unavailable.", "找不到配置文件目录。"));
        Directory.CreateDirectory(Path.GetDirectoryName(profile)!);
        if (File.Exists(profile) && File.GetAttributes(profile).HasFlag(FileAttributes.ReparsePoint))
            throw new IOException(L("This profile is a link. Edit the target file directly.", "该配置文件是链接，请直接编辑目标文件。"));
        string text = "";
        Encoding encoding = new UTF8Encoding(true, true);
        if (File.Exists(profile))
        {
            using var reader = new StreamReader(profile, new UTF8Encoding(false, true), true);
            text = reader.ReadToEnd();
            encoding = reader.CurrentEncoding;
        }
        var result = Edit(text, binary, install);
        var temporary = profile + "." + Guid.NewGuid().ToString("N");
        try
        {
            File.WriteAllText(temporary, result, encoding);
            File.Move(temporary, profile, overwrite: true);
        }
        finally { File.Delete(temporary); }
    }
}
