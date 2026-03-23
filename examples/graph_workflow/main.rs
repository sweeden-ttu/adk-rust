//! Graph Workflow with AgentNode
//!
//! This example demonstrates using AgentNode to wrap LlmAgent instances
//! as graph nodes, creating a multi-agent pipeline.
//!
//! Graph: START -> resource_profile -> extractor -> (analyzer_flash | analyzer_pro) -> formatter -> END
//!
//! **DesignPatterns Ch.16 (Resource-Aware Optimization)**: narrative complexity selects Flash vs Pro
//! for the analyzer step (`complaint_needs_deep_analysis` in `common/resource_aware.rs`).
//! Override with `ADK_INTAKE_FORCE_DEEP=1` or `ADK_INTAKE_FORCE_SHALLOW=1`.
//!
//! Studio scenario: **Consumer Law Application** — complaint entity extraction, issue analysis,
//! and executive summary for intake staff (see `examples/common/project_brief.rs`).
//!
//! Run with: cargo run --example graph_workflow
//!
//! Requires: GOOGLE_API_KEY or GEMINI_API_KEY environment variable

#[path = "../common/project_brief.rs"]
mod project_brief;

#[path = "../common/resource_aware.rs"]
mod resource_aware;

use adk_agent::LlmAgentBuilder;
use adk_core::Llm;
use adk_graph::{
    edge::{END, START},
    graph::StateGraph,
    node::{AgentNode, ExecutionConfig, FunctionNode, NodeContext, NodeOutput},
    state::State,
};
use adk_model::GeminiModel;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

fn intake_analyzer_route(state: &State) -> String {
    if state.get("intake_deep").and_then(|v| v.as_bool()).unwrap_or(false) {
        "deep".to_string()
    } else {
        "standard".to_string()
    }
}

fn analyzer_graph_input(state: &State) -> adk_core::Content {
    let text = state.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let entities = state.get("entities").and_then(|v| v.as_str()).unwrap_or("");
    let deep = state.get("intake_deep").and_then(|v| v.as_bool()).unwrap_or(false);
    adk_core::Content::new("user").with_text(format!(
        "Analyze this text:\n{text}\n\nEntities found: {entities}\n\nDeep analysis path: {deep}"
    ))
}

fn analyzer_graph_output(events: &[adk_core::Event]) -> HashMap<String, serde_json::Value> {
    let mut updates = HashMap::new();
    let text: String = events
        .iter()
        .filter_map(|event| event.content())
        .flat_map(|content| content.parts.iter())
        .filter_map(|part| part.text())
        .collect::<Vec<_>>()
        .join("");
    if !text.is_empty() {
        updates.insert("analysis".to_string(), json!(text));
    }
    updates
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    println!("=== Graph Workflow with AgentNode ===\n");
    project_brief::print_studio_banner("graph_workflow");

    // Load API key
    let _ = dotenvy::dotenv();
    let api_key = match std::env::var("GOOGLE_API_KEY").or_else(|_| std::env::var("GEMINI_API_KEY"))
    {
        Ok(key) => key,
        Err(_) => {
            println!("GOOGLE_API_KEY or GEMINI_API_KEY not set");
            println!("\nTo run this example:");
            println!("  export GOOGLE_API_KEY=your_api_key");
            println!("  cargo run --example graph_workflow");
            return Ok(());
        }
    };

    let flash_id = resource_aware::model_flash_id();
    let pro_id = resource_aware::model_pro_id();
    let model_flash: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &flash_id)?);
    let model_pro: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &pro_id)?);

    // Create specialized LlmAgent instances
    let extractor_agent = Arc::new(
        LlmAgentBuilder::new("extractor")
            .description("Extracts intake entities from a consumer complaint narrative")
            .model(model_flash.clone())
            .instruction(
                "You extract structured intake fields from consumer complaint text: consumer, merchant, \
                product/service, amounts, dates, channels (email, web, store), and evidence mentioned. \
                Return a clear bullet list.",
            )
            .build()?,
    );

    let analyzer_flash_agent = Arc::new(
        LlmAgentBuilder::new("analyzer_flash")
            .description("Analyzes issues (Ch.16 — Flash path for simpler intakes)")
            .model(model_flash.clone())
            .instruction(
                "You analyze consumer complaint narratives for the Consumer Law Application: \
                identify issue types (refund, defect, billing, delivery), urgency signals, \
                and whether key facts are missing. Note sentiment briefly but prioritize factual gaps.",
            )
            .build()?,
    );

    let analyzer_pro_agent = Arc::new(
        LlmAgentBuilder::new("analyzer_pro")
            .description("Analyzes issues (Ch.16 — Pro path for complex intakes)")
            .model(model_pro.clone())
            .instruction(
                "You analyze consumer complaint narratives for the Consumer Law Application: \
                identify issue types (refund, defect, billing, delivery), urgency signals, \
                and whether key facts are missing. Note sentiment briefly but prioritize factual gaps. \
                For ambiguous or high-stakes patterns, call out what a human reviewer should verify.",
            )
            .build()?,
    );

    let formatter_agent = Arc::new(
        LlmAgentBuilder::new("formatter")
            .description("Formats a caseworker-facing executive summary")
            .model(model_flash.clone())
            .instruction(
                "You format the analysis as a short executive summary for intake staff: \
                Context, Key facts, Issues, Recommended next steps (non-legal), and Data to collect.",
            )
            .build()?,
    );

    // Wrap agents as graph nodes with custom input/output mappers
    let extractor_node = AgentNode::new(extractor_agent)
        .with_input_mapper(|state| {
            let text = state.get("text").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user").with_text(format!("Extract entities from: {}", text))
        })
        .with_output_mapper(|events| {
            let mut updates = std::collections::HashMap::new();
            let text: String = events
                .iter()
                .filter_map(|event| event.content())
                .flat_map(|content| content.parts.iter())
                .filter_map(|part| part.text())
                .collect::<Vec<_>>()
                .join("");
            if !text.is_empty() {
                updates.insert("entities".to_string(), json!(text));
            }
            updates
        });

    let analyzer_flash_node = AgentNode::new(analyzer_flash_agent)
        .with_input_mapper(analyzer_graph_input)
        .with_output_mapper(analyzer_graph_output);

    let analyzer_pro_node = AgentNode::new(analyzer_pro_agent)
        .with_input_mapper(analyzer_graph_input)
        .with_output_mapper(analyzer_graph_output);

    let resource_profile = FunctionNode::new("resource_profile", |ctx: NodeContext| {
        let text = ctx.state.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
        Box::pin(async move {
            let deep = resource_aware::complaint_needs_deep_analysis(&text);
            Ok(NodeOutput::new().with_update("intake_deep", json!(deep)))
        })
    });

    let formatter_node = AgentNode::new(formatter_agent)
        .with_input_mapper(|state| {
            let analysis = state.get("analysis").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user")
                .with_text(format!("Format this analysis as an executive summary:\n{}", analysis))
        })
        .with_output_mapper(|events| {
            let mut updates = std::collections::HashMap::new();
            let text: String = events
                .iter()
                .filter_map(|event| event.content())
                .flat_map(|content| content.parts.iter())
                .filter_map(|part| part.text())
                .collect::<Vec<_>>()
                .join("");
            if !text.is_empty() {
                updates.insert("summary".to_string(), json!(text));
            }
            updates
        });

    // Build the graph with AgentNodes (Ch.16: conditional analyzer tier)
    let graph =
        StateGraph::with_channels(&["text", "entities", "analysis", "summary", "intake_deep"])
            .add_node(resource_profile)
            .add_node(extractor_node)
            .add_node(analyzer_flash_node)
            .add_node(analyzer_pro_node)
            .add_node(formatter_node)
            .add_edge(START, "resource_profile")
            .add_edge("resource_profile", "extractor")
            .add_conditional_edges(
                "extractor",
                intake_analyzer_route,
                [("standard", "analyzer_flash"), ("deep", "analyzer_pro")],
            )
            .add_edge("analyzer_flash", "formatter")
            .add_edge("analyzer_pro", "formatter")
            .add_edge("formatter", END)
            .compile()?;

    // Sample narrative for the Consumer Law Application intake graph
    let sample_text = "I ordered a laptop online on Jan 3 for $899. It arrived damaged. \
        I emailed support Jan 5 with photos; they said a refund would post within 14 business days. \
        Today is Feb 10 and my card still shows no credit. Order #44192, merchant: Northwind Devices.";

    let mut input = State::new();
    input.insert("text".to_string(), json!(sample_text));

    println!("Input text:\n\"{}\"\n", sample_text);
    println!("{}\n", "=".repeat(60));

    println!("[Running resource_profile → extractor → analyzer (Flash or Pro) → formatter...]");

    let result = graph.invoke(input, ExecutionConfig::new("workflow-thread")).await?;

    println!("\n{}", "=".repeat(60));
    println!("\nCh.16 intake_deep (use Pro analyzer): {:?}", result.get("intake_deep"));
    println!("\nEntities:\n{}", result.get("entities").and_then(|v| v.as_str()).unwrap_or("None"));
    println!("\nAnalysis:\n{}", result.get("analysis").and_then(|v| v.as_str()).unwrap_or("None"));
    println!(
        "\nFinal Summary:\n{}",
        result.get("summary").and_then(|v| v.as_str()).unwrap_or("None")
    );

    println!("\n=== Complete ===");
    println!("\nThis example demonstrated:");
    println!("  - Using AgentNode to wrap LlmAgent as graph nodes");
    println!("  - Ch.16 resource-aware routing (Flash vs Pro analyzer by intake complexity)");
    println!("  - Custom input/output mappers for state transformation");
    println!("  - Multi-agent pipeline with conditional execution");
    Ok(())
}
