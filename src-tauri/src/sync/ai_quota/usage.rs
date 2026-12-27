use super::types::Pool;
use super::types::Usage;
use serde::Deserialize;
#[cfg(test)]
use serde_json::Value;

pub(super) fn day() -> i32 {
    use chrono::Datelike;
    chrono::Local::now().date_naive().num_days_from_ce()
}
impl Usage {
    pub(super) fn rollover(&mut self, today: i32) {
        if self.day != today {
            self.previous = None;
            let old = std::mem::take(self);
            *self = Self {
                previous: (old.day != 0).then(|| Box::new(old)),
                day: today,
                ..Self::default()
            }
        }
    }
    pub(super) fn average(&self) -> u32 {
        self.latency_sum
            .checked_div(self.requests)
            .unwrap_or_default()
            .min(u32::MAX as u64) as u32
    }
}
impl Pool {
    pub(super) fn rollover(&mut self) {
        let today = day();
        self.usage.rollover(today);
        for a in &mut self.accounts {
            a.usage.rollover(today)
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Tokens {
    pub(super) prompt_tokens: Option<u64>,
    pub(super) input_tokens: Option<u64>,
    pub(super) completion_tokens: Option<u64>,
    pub(super) output_tokens: Option<u64>,
    pub(super) total_tokens: Option<u64>,
}
#[derive(Deserialize)]
pub(super) struct Envelope<'a> {
    #[serde(borrow)]
    pub(super) usage: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    pub(super) error: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    pub(super) message: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    pub(super) response: Option<&'a serde_json::value::RawValue>,
}
impl Envelope<'_> {
    pub(super) fn apply(&self, counter: &mut TokenCounter) {
        #[derive(Deserialize)]
        struct Nested {
            usage: Option<Tokens>,
        }
        let nested = |raw: &serde_json::value::RawValue| {
            serde_json::from_str::<Nested>(raw.get()).ok()?.usage
        };
        for u in [
            self.usage
                .and_then(|raw| serde_json::from_str::<Tokens>(raw.get()).ok()),
            self.message.and_then(nested),
            self.response.and_then(nested),
        ]
        .into_iter()
        .flatten()
        {
            counter.reported = true;
            counter.input = counter
                .input
                .max(u.prompt_tokens.or(u.input_tokens).unwrap_or_default());
            counter.output = counter
                .output
                .max(u.completion_tokens.or(u.output_tokens).unwrap_or_default());
            counter.total = counter.total.max(u.total_tokens.unwrap_or_default());
        }
    }
}
#[derive(Default)]
pub(super) struct TokenCounter {
    pub(super) event: Vec<u8>,
    pub(super) reported: bool,
    pub(super) discard_event: bool,
    pub(super) line: Vec<u8>,
    pub(super) oversized: bool,
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) total: u64,
}
impl TokenCounter {
    #[cfg(test)]
    pub(super) fn read(&mut self, v: &Value) {
        for usage in [&v["usage"], &v["message"]["usage"], &v["response"]["usage"]] {
            let Some(map) = usage.as_object() else {
                continue;
            };
            self.reported = true;
            let count = |a: &str, b: &str| {
                map.get(a)
                    .or_else(|| map.get(b))
                    .and_then(Value::as_u64)
                    .unwrap_or_default()
            };
            self.input = self.input.max(count("prompt_tokens", "input_tokens"));
            self.output = self.output.max(count("completion_tokens", "output_tokens"));
            self.total = self.total.max(count("total_tokens", "total_tokens"));
        }
    }
    pub(super) fn tokens(&self) -> u64 {
        self.total.max(self.input.saturating_add(self.output))
    }
    pub(super) fn feed(&mut self, chunk: &[u8]) -> u64 {
        let before = self.tokens();
        for b in chunk {
            if *b == b'\n' {
                let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
                if self.oversized {
                    self.discard_event = true;
                } else if line.is_empty() {
                    self.event.clear();
                    self.discard_event = false;
                } else if !self.discard_event
                    && let Some(data) = line.strip_prefix(b"data:")
                {
                    if self.event.len() + data.len() + 1 > 256 * 1024 {
                        self.discard_event = true;
                    } else {
                        if !self.event.is_empty() {
                            self.event.push(b'\n');
                        }
                        self.event
                            .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
                        // Some providers omit the blank separator between complete JSON lines.
                        if let Ok(v) = serde_json::from_slice::<Envelope>(&self.event) {
                            let mut part = Self::default();
                            v.apply(&mut part);
                            self.input = self.input.max(part.input);
                            self.output = self.output.max(part.output);
                            self.total = self.total.max(part.total);
                            self.reported |= part.reported;
                            self.event.clear();
                        }
                    }
                }
                self.line.clear();
                self.oversized = false;
            } else if self.line.len() < 256 * 1024 {
                self.line.push(*b)
            } else {
                self.oversized = true
            }
        }
        self.tokens().saturating_sub(before)
    }
}
