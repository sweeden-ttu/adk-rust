#[path = "../common/project_brief.rs"]
mod project_brief;

use adk_agent::LlmAgentBuilder;
use adk_browser::{BrowserConfig, BrowserProfile, BrowserSession, BrowserToolset};
use adk_model::gemini::GeminiModel;
use anyhow::Result;
use std::process::Command;
use std::sync::Arc;
use thirtyfour::ChromiumLikeCapabilities;
use thirtyfour::DesiredCapabilities;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    project_brief::print_studio_banner("browser_agent");

    let api_key = std::env::var("GOOGLE_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .expect("GOOGLE_API_KEY or GEMINI_API_KEY must be set");

    let model = GeminiModel::new(&api_key, "gemini-2.5-flash")?;

    let chromedriver_path = std::env::home_dir()
        .unwrap()
        .join(".webdrivers")
        .join("chromedriver-mac-arm64")
        .join("chromedriver");

    let mut child = Command::new(chromedriver_path).arg("--port=9515").arg("--verbose").spawn()?;

    tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;

    let mut caps = DesiredCapabilities::chrome();
    caps.set_binary("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")?;
    caps.add_arg("--headless=new")?;
    caps.add_arg("--no-sandbox")?;
    caps.add_arg("--disable-dev-shm-usage")?;
    caps.add_arg("--disable-gpu")?;

    let config = BrowserConfig::new()
        .webdriver_url("http://localhost:9515")
        .headless(true)
        .viewport(1920, 1080);

    let browser = Arc::new(BrowserSession::new(config));
    browser.start().await?;

    let toolset = BrowserToolset::with_profile(browser.clone(), BrowserProfile::Scraping);
    let tools = toolset.all_tools();

    let mut builder = LlmAgentBuilder::new("browser_agent")
        .description("Consumer Law Application research agent: browse public agency and help pages.")
        .instruction(
            "You support Consumer Law Application intake research on public websites only. \
             Use browser tools to open pages, extract plain-language policy snippets, and screenshot when useful. \
             Summarize neutrally; do not scrape authenticated user accounts.",
        )
        .model(Arc::new(model));

    for tool in tools {
        builder = builder.tool(tool);
    }

    let agent = builder.build()?;

    let app_name = "browser_agent".to_string();
    let user_id = "user1".to_string();

    let result = adk_cli::console::run_console(Arc::new(agent), app_name, user_id).await;

    browser.stop().await?;
    child.kill()?;

    result
}
