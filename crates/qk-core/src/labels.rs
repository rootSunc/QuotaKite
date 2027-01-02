#[derive(Clone, Copy)]
pub struct Labels {
    pub title: &'static str,
    pub usage: &'static str,
    pub quit: &'static str,
    pub failed: &'static str,
    pub refresh: &'static str,
    pub unlimited: &'static str,
    pub empty: &'static str,
}

pub const EN: Labels = Labels {
    title: "QuotaKite  ·  Preview",
    usage: "Token usage  ·  14 days",
    quit: "Quit",
    failed: "Check failed",
    refresh: "Needs refresh",
    unlimited: "Unlimited",
    empty: "No accounts",
};
pub const ZH: Labels = Labels {
    title: "QuotaKite  ·  预览",
    usage: "Token 用量  ·  近 14 天",
    quit: "退出",
    failed: "查询失败",
    refresh: "待刷新",
    unlimited: "不限量",
    empty: "暂无账户",
};
