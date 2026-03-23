#[path = "../common/project_brief.rs"]
mod project_brief;

use adk_agent::LlmAgentBuilder;
use adk_model::gemini::GeminiModel;
use adk_tool::GoogleSearchTool;
use anyhow::Result;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<()> {
    // Load environment variables from .env if present.
    dotenvy::dotenv().ok();

    project_brief::print_studio_banner("quickstart");

    let api_key = std::env::var("GOOGLE_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .expect("GOOGLE_API_KEY or GEMINI_API_KEY must be set");

    let model = GeminiModel::new(&api_key, "gemini-2.5-flash")?;

    let agent = LlmAgentBuilder::new("consumer_intake_agent")
        .description(concat!(
            "Helps intake staff for the Consumer Law Application: ",
            "find public agency guidance, typical timelines, and jurisdiction notes using search."
        ))
        .instruction(concat!(
            "You support the Consumer Law Application (consumer complaints and refunds). ",
            "Use Google Search to ground answers in current public sources (agencies, FAQs). ",
            "Do not give individualized legal advice; suggest when to escalate to a qualified professional. ",
            "Stay focused on intake-friendly facts: deadlines, chargebacks, refund norms, and where to file."
        ))
        .model(Arc::new(model))
        .tool(Arc::new(GoogleSearchTool::new()))
        .build()?;

    let app_name = "quickstart".to_string();
    let user_id = "user1".to_string();

    adk_cli::console::run_console(Arc::new(agent), app_name, user_id).await?;

    Ok(())
}
