// Standard short-context USD per million tokens. Sources (2026-12-11):
// https://developers.openai.com/api/docs/pricing
// https://platform.claude.com/docs/en/about-claude/pricing
use super::parser::TokenUsage;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
pub(super) struct Rate {
    pub label: &'static str,
    pub input: f64,
    pub cached: f64,
    pub write: f64,
    pub output: f64,
}

impl Rate {
    const fn new(label: &'static str, input: f64, cached: f64, write: f64, output: f64) -> Self {
        Self {
            label,
            input,
            cached,
            write,
            output,
        }
    }

    pub fn cost(&self, tokens: &TokenUsage) -> f64 {
        // Only Claude exposes an exact count of 1h writes, billed at 2x base input.
        let long_write = self.input * 2.;
        (self.input * tokens.input as f64
            + self.cached * tokens.cached_input as f64
            + self.write * tokens.cache_write.saturating_sub(tokens.long_cache_write) as f64
            + long_write * tokens.long_cache_write as f64
            + self.output * tokens.output as f64)
            / 1_000_000.
    }
}

// Specific variants precede base model names. Dated snapshots inherit their base rate.
const RATES: &[Rate] = &[
    Rate::new("gpt-6.2-astra", 8., 0.4, 10., 40.),
    Rate::new("gpt-6.2-sol", 2., 0.1, 2.5, 10.),
    Rate::new("gpt-6.1-sol", 2., 0.1, 2.5, 10.),
    Rate::new("gpt-6.1-terra", 1., 0.05, 1.25, 5.),
    Rate::new("gpt-6-astra", 10., 1., 12.5, 50.),
    Rate::new("gpt-6-sol", 2., 0.2, 2.5, 10.),
    Rate::new("gpt-6-luna", 0.1, 0.01, 0.125, 0.5),
    Rate::new("gpt-5.6-sol", 5., 0.5, 6.25, 30.),
    Rate::new("gpt-5.6-terra", 2., 0.2, 2.5, 12.),
    Rate::new("gpt-5.6-luna", 0.2, 0.02, 0.25, 1.2),
    Rate::new("gpt-5.5-pro", 30., 30., 30., 180.),
    Rate::new("gpt-5.5", 5., 0.5, 5., 30.),
    Rate::new("gpt-5.4-pro", 30., 30., 30., 180.),
    Rate::new("gpt-5.4-mini", 0.75, 0.075, 0.75, 4.5),
    Rate::new("gpt-5.4-nano", 0.2, 0.02, 0.2, 1.25),
    Rate::new("gpt-5.4", 2.5, 0.25, 2.5, 15.),
    Rate::new("gpt-5.3-codex", 1.75, 0.175, 1.75, 14.),
    Rate::new("gpt-5.2-pro", 21., 21., 21., 168.),
    Rate::new("gpt-5.2", 1.75, 0.175, 1.75, 14.),
    Rate::new("gpt-5.1-codex-mini", 0.25, 0.025, 0.25, 2.),
    Rate::new("gpt-5.1", 1.25, 0.125, 1.25, 10.),
    Rate::new("gpt-5-pro", 15., 15., 15., 120.),
    Rate::new("gpt-5-mini", 0.25, 0.025, 0.25, 2.),
    Rate::new("gpt-5-nano", 0.05, 0.005, 0.05, 0.4),
    Rate::new("gpt-5", 1.25, 0.125, 1.25, 10.),
    Rate::new("claude-fable-5-2", 8., 0.2, 10., 40.),
    Rate::new("claude-fable-5-1", 10., 0.25, 12.5, 50.),
    Rate::new("claude-fable-5", 10., 1., 12.5, 50.),
    Rate::new("claude-opus-5-5", 4., 0.2, 5., 20.),
    Rate::new("claude-opus-5", 5., 0.5, 6.25, 25.),
    Rate::new("claude-opus-4-8", 5., 0.5, 6.25, 25.),
    Rate::new("claude-opus-4-7", 5., 0.5, 6.25, 25.),
    Rate::new("claude-opus-4-6", 5., 0.5, 6.25, 25.),
    Rate::new("claude-opus-4-5", 5., 0.5, 6.25, 25.),
    Rate::new("claude-opus-4", 15., 1.5, 18.75, 75.),
    Rate::new("claude-sonnet-5-5", 2., 0.1, 2.5, 10.),
    Rate::new("claude-sonnet-5", 2., 0.2, 2.5, 10.),
    Rate::new("claude-sonnet-4", 3., 0.3, 3.75, 15.),
    Rate::new("claude-haiku-5-5", 0.1, 0.01, 0.125, 0.5),
    Rate::new("claude-haiku-4-5", 1., 0.1, 1.25, 5.),
    Rate::new("claude-3-5-haiku", 0.8, 0.08, 1., 4.),
    Rate::new("claude-3-haiku", 0.25, 0.025, 0.3125, 1.25),
    Rate::new("claude-3-5-sonnet", 3., 0.3, 3.75, 15.),
    Rate::new("claude-3-7-sonnet", 3., 0.3, 3.75, 15.),
    Rate::new("claude-3-opus", 15., 1.5, 18.75, 75.),
];

pub(super) fn lookup(model: &str) -> Option<Rate> {
    let model = model.trim_end_matches("[1m]");
    RATES
        .iter()
        .find(|rate| {
            model == rate.label
                || model
                    .strip_prefix(rate.label)
                    .is_some_and(|suffix| suffix.starts_with('-'))
        })
        .copied()
}
