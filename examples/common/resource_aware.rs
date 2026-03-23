//! Resource-aware routing helpers (DesignPatterns Ch.16 — cost / latency / capability tradeoffs).
//!
//! Heuristic tier selection with env override; maps to fast (Flash) vs capable (Pro) model use.
#![allow(dead_code)]
// Shared by multiple examples; each binary may only use a subset of helpers.

/// Budget / capability tier for multi-agent graphs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceTier {
    /// Minimize cost & latency: Flash for worker + critic.
    Eco,
    /// Balanced: Flash worker, Pro critic (QA without full Pro generation).
    Balanced,
    /// Max quality: Pro for worker + critic.
    Quality,
}

impl ResourceTier {
    pub fn as_str(self) -> &'static str {
        match self {
            ResourceTier::Eco => "eco",
            ResourceTier::Balanced => "balanced",
            ResourceTier::Quality => "quality",
        }
    }

    /// Parse `ADK_RESOURCE_TIER`: `eco` | `balanced` | `quality` (case-insensitive).
    pub fn from_env() -> Option<Self> {
        let v = std::env::var("ADK_RESOURCE_TIER").ok()?;
        match v.to_lowercase().as_str() {
            "eco" | "cheap" | "fast" => Some(ResourceTier::Eco),
            "balanced" | "standard" | "default" => Some(ResourceTier::Balanced),
            "quality" | "deep" | "pro" => Some(ResourceTier::Quality),
            _ => None,
        }
    }
}

/// Classify a natural-language task into a tier (Ch.16 router-style heuristic).
pub fn tier_for_task(task: &str) -> ResourceTier {
    if let Some(t) = ResourceTier::from_env() {
        return t;
    }
    let t = task.trim();
    if t.is_empty() {
        return ResourceTier::Balanced;
    }
    let words: Vec<_> = t.split_whitespace().collect();
    let n = words.len();
    let lower = t.to_lowercase();
    let complex_hints = [
        "multi-step",
        "multistep",
        "forensic",
        "litigation",
        "regulatory",
        "audit",
        "deep analysis",
        "comprehensive",
        "enumerate all",
        "edge case",
        "formal proof",
    ];
    let has_complex = complex_hints.iter().any(|h| lower.contains(h));

    if n < 22 && !has_complex {
        ResourceTier::Eco
    } else if n > 140 || has_complex {
        ResourceTier::Quality
    } else {
        ResourceTier::Balanced
    }
}

/// Short rationale for logging / memory (Ch.16 observability).
pub fn tier_rationale(task: &str, tier: ResourceTier) -> String {
    let n = task.split_whitespace().count();
    format!(
        "Ch16 resource tier={} (words≈{n}); ADK_RESOURCE_TIER overrides heuristic when set.",
        tier.as_str()
    )
}

/// Intake narrative complexity: `true` → prefer a stronger analyzer model.
pub fn complaint_needs_deep_analysis(text: &str) -> bool {
    if std::env::var("ADK_INTAKE_FORCE_DEEP").ok().as_deref() == Some("1") {
        return true;
    }
    if std::env::var("ADK_INTAKE_FORCE_SHALLOW").ok().as_deref() == Some("1") {
        return false;
    }
    let t = text.trim();
    let n = t.split_whitespace().count();
    let lower = t.to_lowercase();
    let signals = [
        "class action",
        "attorney",
        "small claims",
        "fdcpa",
        "ftc",
        "multiple",
        "pattern",
        "fraud",
        "identity",
    ];
    n >= 55 || signals.iter().any(|s| lower.contains(s))
}

/// Default Gemini model ids (override with `ADK_MODEL_FLASH` / `ADK_MODEL_PRO`).
pub fn model_flash_id() -> String {
    std::env::var("ADK_MODEL_FLASH").unwrap_or_else(|_| "gemini-2.5-flash".to_string())
}

pub fn model_pro_id() -> String {
    std::env::var("ADK_MODEL_PRO").unwrap_or_else(|_| "gemini-2.5-pro".to_string())
}
