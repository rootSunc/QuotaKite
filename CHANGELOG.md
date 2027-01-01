# Changelog

## 0.7.0 (2027-01-02)

- Choose the account for new terminal sessions from the quota panel. Continue a running session on another approved account immediately or after the current turn, without changing the default.
- Turn on automatic switching at quota limits for each tool in Settings. Choose the account with the most quota left or set a custom order. This experimental feature is off by default.
- Added terminal switching for Claude Code, Codex, Cursor Agent, GitHub Copilot CLI and Antigravity CLI, plus OpenCode Go, Kimi Code and GLM through OpenCode.
- Manage accounts, shell integrations and switching rules in a dedicated Settings window. Improved text contrast in the macOS quota and token panels.
- Count Gemini tokens from the Antigravity desktop app and show Claude desktop usage under the correct account.
- Fixed an extra monthly quota on weekly Grok and Cursor plans. Legacy Cursor plans still show monthly usage.
- Added README translations in Traditional Chinese, French, German and Brazilian Portuguese.

## 0.6.0 (2026-12-26)

- Expand a tool to see local reset times alongside countdowns. Hover over a reset time to see the full date and time down to the second.
- Hover over any day in the 14-day token chart to see its total and a breakdown of new and cached tokens by tool. Move away to return to the 7-day and 30-day totals.
- Fixed countdowns that showed a reset up to a minute early. The final minute now shows as less than a minute, followed by a refresh indicator when the reset is due.

## 0.5.0 (2026-12-26)

- Renamed QuotaBar to QuotaKite. Existing settings and saved accounts stay in their original directories.
- Added a 14-day token chart and estimated totals for today, 7 days and 30 days. Open the chart next to Refresh. You can turn counting off in the menu.
- Added WorkBuddy token counts and CodeBuddy CLI quotas. Grok and Cursor now appear together when tracking their shared usage.
- Added manual setup for undetected tools and support for API keys from Kimi Code, GLM and OpenCode Go.
- Added provider icons on both platforms. The macOS menu bar shows up to four bars and the percentage closest to its limit.
- Added weekly update checks. You can install updates from the app menu after QuotaKite verifies the download against the GitHub release checksum.

## 0.4.0 (2026-12-25)

- Added a Windows version, with an installer that needs no administrator rights.
- Split the project into `macos`, `windows` and `shared`.

## 0.3.0 (2026-12-25)

- Added Windsurf, Kiro, Amp, Grok, Kimi Code, GLM Coding Plan and OpenCode Go. These haven't been checked against live subscriptions yet.
- The menu bar now shows a blue dot when a new version of QuotaBar is available. You can turn this off in the menu.
- Reorganized the project and rewrote the documentation.

## 0.2.0 (2026-12-25)

- First public release, with Claude, Codex, Cursor, Antigravity and GitHub Copilot.
- One bar per tool in the menu bar, and a panel that groups accounts by tool.
- English and Simplified Chinese.
