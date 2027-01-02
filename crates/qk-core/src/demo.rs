//! The same fixed snapshot drives both native prototypes.
pub const BARS: [u8; 14] = [14, 33, 22, 38, 19, 9, 17, 26, 13, 35, 44, 21, 28, 40];
pub const CLAUDE_ICON: &[u8] = include_bytes!("../../../shared/ProviderIcons/claude.png");
pub const CODEX_ICON: &[u8] = include_bytes!("../../../shared/ProviderIcons/openai.png");
pub const DETAIL: &str = "work@example.com   65%     ·     me@example.com   33%";

#[derive(Clone, Copy)]
pub struct Labels {
    pub title: &'static str,
    pub usage: &'static str,
    pub quit: &'static str,
    pub empty: &'static str,
}

pub const EN: Labels = Labels {
    title: "QuotaKite  ·  Preview",
    usage: "Token usage  ·  14 days",
    quit: "Quit",
    empty: "No accounts",
};
pub const ZH: Labels = Labels {
    title: "QuotaKite  ·  预览",
    usage: "Token 用量  ·  近 14 天",
    quit: "退出",
    empty: "暂无账户",
};
