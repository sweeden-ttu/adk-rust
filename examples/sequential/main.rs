#[path = "../common/project_brief.rs"]
mod project_brief;

use adk_agent::{LlmAgentBuilder, SequentialAgent};
use adk_model::gemini::GeminiModel;
use anyhow::Result;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<()> {
    project_brief::print_studio_banner("sequential");

    let api_key = std::env::var("GOOGLE_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .expect("GOOGLE_API_KEY or GEMINI_API_KEY must be set");

    let model = GeminiModel::new(&api_key, "gemini-2.5-flash")?;

    // Step 1: Triage the consumer narrative
    let analyzer = LlmAgentBuilder::new("analyzer")
        .description("Triage consumer complaint narratives")
        .instruction(concat!(
            "For the Consumer Law Application intake: read the user's text, ",
            "list parties, products, dates, amounts, and claimed harm in short bullets."
        ))
        .model(Arc::new(GeminiModel::new(&api_key, "gemini-2.5-flash")?))
        .build()?;

    // Step 2: Map to intake checklist
    let expander = LlmAgentBuilder::new("expander")
        .description("Expands triage into checklist items")
        .instruction(concat!(
            "Expand each bullet into concrete intake fields to capture ",
            "(evidence, order IDs, channel of purchase, prior contact, desired remedy)."
        ))
        .model(Arc::new(GeminiModel::new(&api_key, "gemini-2.5-flash")?))
        .build()?;

    // Step 3: Case summary for staff
    let summarizer = LlmAgentBuilder::new("summarizer")
        .description("Summarizes for a human reviewer")
        .instruction(concat!(
            "Produce a concise case summary a caseworker can scan in under a minute, ",
            "with suggested next step labels (e.g. documentation request, merchant contact, escalation)."
        ))
        .model(Arc::new(model))
        .build()?;

    let sequential = SequentialAgent::new(
        "sequential_workflow",
        vec![Arc::new(analyzer), Arc::new(expander), Arc::new(summarizer)],
    );

    adk_cli::console::run_console(
        Arc::new(sequential),
        "sequential_app".to_string(),
        "user1".to_string(),
    )
    .await?;

    Ok(())
}
