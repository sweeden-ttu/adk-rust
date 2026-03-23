use adk_core::{AdkError, Llm, LlmRequest, LlmResponseStream, Result};
use async_trait::async_trait;
use std::sync::Arc;

use crate::retry::is_retryable_model_error;

#[derive(Clone)]
struct FailoverTarget {
    llm: Arc<dyn Llm>,
    model: Option<String>,
    label: Option<String>,
}

impl FailoverTarget {
    fn new(llm: Arc<dyn Llm>, model: Option<String>, label: Option<String>) -> Self {
        Self { llm, model, label }
    }

    fn with_request_model(&self, mut req: LlmRequest) -> LlmRequest {
        if let Some(model) = &self.model {
            req.model = model.clone();
        }
        req
    }

    fn display_label(&self) -> &str {
        self.label.as_deref().or(self.model.as_deref()).unwrap_or_else(|| self.llm.name())
    }
}

#[derive(Clone)]
pub struct FailoverPolicy {
    pub max_failovers: usize,
}

impl Default for FailoverPolicy {
    fn default() -> Self {
        Self { max_failovers: 1 }
    }
}

/// LLM wrapper that falls back to alternate targets on retryable limit errors.
///
/// The wrapper keeps provider-local retry semantics intact. It only switches targets
/// when a target call returns a retryable model error (for example HTTP 429 or
/// RESOURCE_EXHAUSTED) and failover budget permits it.
pub struct FailoverLlm {
    name: String,
    targets: Vec<FailoverTarget>,
    policy: FailoverPolicy,
}

impl FailoverLlm {
    #[must_use]
    pub fn new(primary: Arc<dyn Llm>) -> Self {
        Self {
            name: format!("failover:{}", primary.name()),
            targets: vec![FailoverTarget::new(primary, None, Some("primary".to_string()))],
            policy: FailoverPolicy::default(),
        }
    }

    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    #[must_use]
    pub fn with_max_failovers(mut self, max_failovers: usize) -> Self {
        self.policy.max_failovers = max_failovers;
        self
    }

    #[must_use]
    pub fn with_primary_model(mut self, model: impl Into<String>) -> Self {
        if let Some(primary) = self.targets.first_mut() {
            primary.model = Some(model.into());
        }
        self
    }

    #[must_use]
    pub fn with_fallback(mut self, fallback: Arc<dyn Llm>) -> Self {
        self.targets.push(FailoverTarget::new(fallback, None, None));
        self
    }

    #[must_use]
    pub fn with_fallback_model(mut self, fallback: Arc<dyn Llm>, model: impl Into<String>) -> Self {
        self.targets.push(FailoverTarget::new(fallback, Some(model.into()), None));
        self
    }

    #[must_use]
    pub fn with_labeled_fallback(
        mut self,
        fallback: Arc<dyn Llm>,
        model: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        self.targets.push(FailoverTarget::new(fallback, Some(model.into()), Some(label.into())));
        self
    }

    fn failover_limit(&self) -> usize {
        self.policy.max_failovers.min(self.targets.len().saturating_sub(1))
    }
}

#[async_trait]
impl Llm for FailoverLlm {
    fn name(&self) -> &str {
        &self.name
    }

    async fn generate_content(&self, req: LlmRequest, stream: bool) -> Result<LlmResponseStream> {
        let limit = self.failover_limit();
        let mut attempt = 0usize;
        let mut last_error: Option<AdkError> = None;
        let mut attempts_desc: Vec<String> = Vec::new();

        while attempt < self.targets.len() {
            let target = &self.targets[attempt];
            let attempt_req = target.with_request_model(req.clone());
            attempts_desc.push(format!("{}:{}", attempt + 1, target.display_label()));

            match target.llm.generate_content(attempt_req, stream).await {
                Ok(stream) => return Ok(stream),
                Err(error) => {
                    let allow_failover = attempt < limit && is_retryable_model_error(&error);
                    if !allow_failover {
                        let attempt_chain = attempts_desc.join(" -> ");
                        return Err(AdkError::Model(format!(
                            "failover chain failed at {} after [{}]: {}",
                            target.display_label(),
                            attempt_chain,
                            error
                        )));
                    }
                    last_error = Some(error);
                    attempt += 1;
                }
            }
        }

        Err(AdkError::Model(format!(
            "failover chain exhausted [{}]: {}",
            attempts_desc.join(" -> "),
            last_error.map_or_else(|| "unknown error".to_string(), |err| err.to_string())
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use adk_core::{Content, Part};
    use futures::StreamExt;
    use std::sync::Mutex;

    #[derive(Clone)]
    enum ScriptedBehavior {
        Ok(String),
        Err(String),
    }

    struct ScriptedLlm {
        name: String,
        behavior: ScriptedBehavior,
        seen_models: Arc<Mutex<Vec<String>>>,
    }

    impl ScriptedLlm {
        fn ok(name: &str, text: &str, seen_models: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                name: name.to_string(),
                behavior: ScriptedBehavior::Ok(text.to_string()),
                seen_models,
            }
        }

        fn err(name: &str, message: &str, seen_models: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                name: name.to_string(),
                behavior: ScriptedBehavior::Err(message.to_string()),
                seen_models,
            }
        }
    }

    #[async_trait]
    impl Llm for ScriptedLlm {
        fn name(&self) -> &str {
            &self.name
        }

        async fn generate_content(
            &self,
            req: LlmRequest,
            _stream: bool,
        ) -> Result<LlmResponseStream> {
            self.seen_models.lock().expect("lock").push(req.model);
            match &self.behavior {
                ScriptedBehavior::Ok(text) => {
                    let text = text.clone();
                    let stream = async_stream::stream! {
                        yield Ok(adk_core::LlmResponse::new(
                            Content {
                                role: "model".to_string(),
                                parts: vec![Part::Text { text }],
                            },
                        ));
                    };
                    Ok(Box::pin(stream))
                }
                ScriptedBehavior::Err(message) => Err(AdkError::Model(message.clone())),
            }
        }
    }

    #[tokio::test]
    async fn switches_on_limit_error() {
        let primary_seen = Arc::new(Mutex::new(Vec::new()));
        let fallback_seen = Arc::new(Mutex::new(Vec::new()));
        let primary = Arc::new(ScriptedLlm::err(
            "primary",
            "HTTP 429 too many requests",
            Arc::clone(&primary_seen),
        ));
        let fallback =
            Arc::new(ScriptedLlm::ok("fallback", "fallback answer", Arc::clone(&fallback_seen)));

        let llm = FailoverLlm::new(primary)
            .with_primary_model("gemini-2.5-pro")
            .with_fallback_model(fallback, "gemini-2.5-flash");
        let request = LlmRequest::new("ignored", vec![]);
        let mut stream = llm.generate_content(request, false).await.expect("fallback success");
        let first = stream.next().await.expect("response").expect("ok response");
        let text = first
            .content
            .expect("content")
            .parts
            .into_iter()
            .find_map(|part| match part {
                Part::Text { text } => Some(text),
                _ => None,
            })
            .expect("text part");

        assert_eq!(text, "fallback answer");
        assert_eq!(primary_seen.lock().expect("lock").as_slice(), &["gemini-2.5-pro"]);
        assert_eq!(fallback_seen.lock().expect("lock").as_slice(), &["gemini-2.5-flash"]);
    }

    #[tokio::test]
    async fn does_not_switch_on_non_limit_error() {
        let primary_seen = Arc::new(Mutex::new(Vec::new()));
        let fallback_seen = Arc::new(Mutex::new(Vec::new()));
        let primary = Arc::new(ScriptedLlm::err(
            "primary",
            "HTTP 400 invalid request",
            Arc::clone(&primary_seen),
        ));
        let fallback =
            Arc::new(ScriptedLlm::ok("fallback", "should not run", Arc::clone(&fallback_seen)));

        let llm = FailoverLlm::new(primary)
            .with_primary_model("gemini-2.5-pro")
            .with_fallback_model(fallback, "gemini-2.5-flash");
        let request = LlmRequest::new("ignored", vec![]);
        let error = match llm.generate_content(request, false).await {
            Ok(_) => panic!("non-limit error must not fail over"),
            Err(error) => error,
        };

        let message = error.to_string();
        assert!(message.contains("failover chain failed"));
        assert_eq!(primary_seen.lock().expect("lock").as_slice(), &["gemini-2.5-pro"]);
        assert!(fallback_seen.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn primary_success_skips_fallback() {
        let primary_seen = Arc::new(Mutex::new(Vec::new()));
        let fallback_seen = Arc::new(Mutex::new(Vec::new()));
        let primary =
            Arc::new(ScriptedLlm::ok("primary", "primary answer", Arc::clone(&primary_seen)));
        let fallback =
            Arc::new(ScriptedLlm::ok("fallback", "fallback answer", Arc::clone(&fallback_seen)));

        let llm = FailoverLlm::new(primary)
            .with_primary_model("gemini-2.5-pro")
            .with_fallback_model(fallback, "gemini-2.5-flash");
        let request = LlmRequest::new("ignored", vec![]);
        let mut stream = llm.generate_content(request, false).await.expect("primary success");
        let first = stream.next().await.expect("response").expect("ok response");
        let text = first
            .content
            .expect("content")
            .parts
            .into_iter()
            .find_map(|part| match part {
                Part::Text { text } => Some(text),
                _ => None,
            })
            .expect("text part");

        assert_eq!(text, "primary answer");
        assert_eq!(primary_seen.lock().expect("lock").as_slice(), &["gemini-2.5-pro"]);
        assert!(fallback_seen.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn fallback_failure_surfaces_chain_context() {
        let primary_seen = Arc::new(Mutex::new(Vec::new()));
        let fallback_seen = Arc::new(Mutex::new(Vec::new()));
        let primary = Arc::new(ScriptedLlm::err(
            "primary",
            "HTTP 429 too many requests",
            Arc::clone(&primary_seen),
        ));
        let fallback = Arc::new(ScriptedLlm::err(
            "fallback",
            "HTTP 429 resource_exhausted",
            Arc::clone(&fallback_seen),
        ));

        let llm = FailoverLlm::new(primary)
            .with_primary_model("gemini-2.5-pro")
            .with_fallback_model(fallback, "gemini-2.5-flash");
        let request = LlmRequest::new("ignored", vec![]);
        let error = match llm.generate_content(request, false).await {
            Ok(_) => panic!("both targets should fail"),
            Err(error) => error,
        };

        let message = error.to_string();
        assert!(message.contains("failover chain failed"));
        assert!(message.contains("gemini-2.5-flash"));
        assert!(message.contains("1:primary"));
        assert!(message.contains("2:gemini-2.5-flash"));
        assert_eq!(primary_seen.lock().expect("lock").as_slice(), &["gemini-2.5-pro"]);
        assert_eq!(fallback_seen.lock().expect("lock").as_slice(), &["gemini-2.5-flash"]);
    }
}
