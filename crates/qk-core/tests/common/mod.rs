use qk_core::tokens::{TokenFeeds, UsageRequest};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::Path;

pub const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
pub const STAMP: &str = "2026-12-25T12:00:00Z";

pub fn summary(steps: i32) -> Value {
    json!({"createdTime":STAMP,"lastModifiedTime":STAMP,"stepCount":steps,
           "status":"idle","title":"private-title"})
}

pub fn reply(seq: i32) -> Value {
    json!({"chatModel":{"modelDisplayName":"Gemini Neon","customMetadata":{"cascade_id":ID},
          "chatStartMetadata":{"createdAt":STAMP},"usage":{"responseId":format!("private-response-{seq}"),
          "inputTokens":"10","outputTokens":5,"cacheWriteTokens":"2","cacheReadTokens":"100","thinkingTokens":3}}})
}

pub fn event(millis: i64) -> Value {
    json!({"timestamp":millis.to_string(),"tokenUsage":{"inputTokens":"5","outputTokens":2,
          "cacheWriteTokens":5,"cacheReadTokens":"100"}})
}

pub struct Fixtures<'a>(pub &'a Path);

impl Fixtures<'_> {
    pub fn record(&self, n: i32) {
        let folder = self.0.join("gemini");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("summaries.json"),
            json!({"trajectorySummaries":{(ID):summary(n)}}).to_string(),
        )
        .unwrap();
        let replies: Vec<_> = (1..=n).rev().map(reply).collect();
        fs::write(
            folder.join(format!("{ID}.json")),
            json!({"generatorMetadata":replies}).to_string(),
        )
        .unwrap();
        fs::create_dir_all(self.0.join("cursor")).unwrap();
        for page in 1..=n {
            fs::write(
                self.0.join(format!("cursor/{page}.json")),
                json!({"totalUsageEventsCount":n,"usageEventsDisplay":[event(1798200000000)]})
                    .to_string(),
            )
            .unwrap();
        }
    }
}

impl TokenFeeds for Fixtures<'_> {
    fn summaries(&mut self) -> io::Result<Option<Vec<u8>>> {
        fs::read(self.0.join("gemini/summaries.json")).map(Some)
    }
    fn generations(&mut self, id: &str) -> io::Result<Vec<u8>> {
        fs::read(self.0.join(format!("gemini/{id}.json")))
    }
    fn usage(&mut self, req: &UsageRequest) -> io::Result<Vec<u8>> {
        fs::read(self.0.join(format!("cursor/{}.json", req.page)))
    }
}
