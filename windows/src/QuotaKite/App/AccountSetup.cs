using System.ComponentModel;
using System.Diagnostics;
using Microsoft.VisualBasic.FileIO;

namespace QuotaKite;

/// Run the official sign-in command in a console with a separate account directory.
internal static class AccountSetup
{
    public static string Explanation(Provider provider) => provider switch
    {
        Provider.Copilot => L("Signs in to another GitHub account with gh, then switches back to the one you use now.", "会用 gh 登录另一个 GitHub 账户，完成后切换回现在使用的账户。"),
        Provider.Cursor => L("Cursor allows one sign-in at a time. QuotaKite saves the current one to Windows Credential Manager, then signs in to the new account. The Cursor CLI will use the new account, and both will be shown.", "Cursor 只能同时登录一个账户。会先把当前登录保存到 Windows 凭据管理器，再登录新账户；之后 Cursor CLI 使用新账户，两个都会显示。"),
        _ => L("Opens the official sign-in in a console window. The new account is kept in its own folder, so your current sign-in isn't affected.", "会在命令行窗口里打开官方登录。新账户保存在单独的目录，不影响你现在的登录。"),
    };

    /// Return null when the sign-in window opens. Notify finished on a background thread after it closes.
    public static string? Login(Provider provider, Action finished)
    {
        var name = provider switch { Provider.Antigravity => "agy", Provider.Copilot => "gh", Provider.Cursor => "cursor-agent", _ => provider.ToString().ToLowerInvariant() };
        if (Tool.Find(name) is not { } tool) return L($"The {name} command wasn't found. Install it first.", $"没有找到 {name} 命令，请先安装。");

        var home = Path.Combine(Paths.Accounts(provider), Guid.NewGuid().ToString("N")[..8]);
        Dictionary<string, string> env = provider switch
        {
            Provider.Claude => new() { ["CLAUDE_CONFIG_DIR"] = home },
            Provider.Codex => new() { ["CODEX_HOME"] = home },
            Provider.Antigravity => AntigravitySource.Environment(home),
            _ => [],
        };
        // Pass the executable path through the environment to preserve special characters.
        env["QUOTAKITE_TOOL"] = tool;
        var command = provider switch { Provider.Claude => "auth login", Provider.Copilot => "auth login --hostname github.com --git-protocol https --skip-ssh-key --web", _ => "login" };
        var info = Tool.StartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"), env);
        info.Arguments = $"/d /s /c \"title QuotaKite & \"%QUOTAKITE_TOOL%\" {command} & echo. & pause\"";
        try
        {
            if (provider is not (Provider.Copilot or Provider.Cursor)) Directory.CreateDirectory(home);
            var previous = provider == Provider.Copilot ? Tool.Run(tool, ["api", "user", "--jq", ".login"], TimeSpan.FromSeconds(15)) : null;
            var process = Process.Start(info)!;
            process.EnableRaisingEvents = true;
            process.Exited += (_, _) =>
            {
                process.Dispose();
                if (previous is { Status: 0 } && previous.Text.Trim() is { Length: > 0 } user) Tool.Run(tool, ["auth", "switch", "--hostname", "github.com", "--user", user], TimeSpan.FromSeconds(15));
                // Remove the empty directory after an incomplete sign-in.
                try { if (Directory.Exists(home) && !Directory.EnumerateFileSystemEntries(home).Any()) Directory.Delete(home); } catch (IOException) { }
                finished();
            };
            return null;
        }
        catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException) { return e.Message; }
    }

    /// Only move sign-ins created by QuotaKite to the Recycle Bin.
    public static void Remove(Account account)
    {
        if (account.Home is { } home && home.StartsWith(Paths.Accounts(account.Provider) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
        {
            if (account.Provider == Provider.Claude && Tool.Find("claude") is { } claude) Tool.Run(claude, ["auth", "logout"], TimeSpan.FromSeconds(15), new() { ["CLAUDE_CONFIG_DIR"] = home });
            try { FileSystem.DeleteDirectory(home, UIOption.OnlyErrorDialogs, RecycleOption.SendToRecycleBin); }
            catch (Exception e) when (e is IOException or OperationCanceledException or UnauthorizedAccessException) { }
        }
        else if (KeyStore.Owns(account)) KeyStore.Delete(account);
        else if (account is { Provider: Provider.Cursor, IsCurrent: false }) CursorSource.DeleteSaved(account.Id);
    }
}

/// Ways to add an account when discovery fails.
internal static class ManualSetup
{
    /// Official API key hosts. Other services require signing in with their own tools.
    public static (string Name, string? Host)[] KeyHosts(this Provider provider) => provider switch
    {
        Provider.Kimi => [("Kimi Code", null)],
        Provider.GLM => [("GLM · Z.ai", "api.z.ai"), ("GLM · " + L("Zhipu", "智谱"), "open.bigmodel.cn")],
        Provider.OpenCodeGo => [("OpenCode Go", null)],
        _ => [],
    };

    public static string Website(this Provider provider) => provider switch
    {
        Provider.Claude => "https://claude.com/claude-code",
        Provider.Codex => "https://openai.com/codex",
        Provider.Cursor or Provider.Grok => "https://grok.com",
        Provider.Antigravity => "https://antigravity.google",
        Provider.Copilot => "https://cli.github.com",
        Provider.Windsurf => "https://windsurf.com",
        Provider.Kiro => "https://kiro.dev",
        Provider.Amp => "https://ampcode.com",
        Provider.Kimi => "https://www.kimi.com/code",
        Provider.WorkBuddy => "https://www.workbuddy.cn",
        Provider.GLM => "https://z.ai",
        _ => "https://opencode.ai",
    };

    /// Validate the saved key on a background thread and delete it if rejected. Return null on success.
    public static string? AddKey(string key, Account account)
    {
        if (!KeyStore.Save(key, account)) return L("Couldn't save the key to Windows Credential Manager.", "无法把密钥保存到 Windows 凭据管理器。");
        var error = Source.All[account.Provider].Remote(account).Error;
        if (error != Failure.SignedOut && error != Failure.NoPlan) return null;
        KeyStore.Delete(account);
        return error == Failure.SignedOut ? L("The service rejected this key.", "服务拒绝了这个密钥。") : error.Text;
    }
}
