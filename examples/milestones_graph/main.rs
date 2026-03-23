//! Multi-agent graph to execute milestones from:
//! https://github.com/users/sweeden-ttu/projects/11
//!
//! Graph:
//! START -> load_milestones -> triage
//! triage -> architecture -> implementation
//! triage -> qa_eval
//! implementation + qa_eval -> release_plan -> END
//!
//! Run:
//! cargo run -p adk-examples --example milestones_graph
//!
//! Requires:
//! GOOGLE_API_KEY or GEMINI_API_KEY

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

const PROJECT_URL: &str = "https://github.com/users/sweeden-ttu/projects/11";

const MILESTONES: &[&str] = &[
    "19: First Client Coordinator Workflow",
    "20: Core Components of the Client Coordinator",
    "21: Model Selection for the Client Coordinator",
    "22: Tools for the Client Coordinator",
    "23: Memory for the Client Coordinator",
    "24: Orchestration of Client Coordination",
    "25: Architecture Design Patterns for the Client Coordinator",
    "26: Architecture and Scaling for the Client Coordinator",
    "27: Design Trade-Offs for the Client Coordinator",
    "28: Best Practices for the Client Coordinator",
    "29: LangChain Fundamentals for Tools",
    "30: Local and API-Based Tools",
    "31: Model Context Protocol (in progress)",
    "32: Client Coordinator Types",
    "33: Context Engineering and Tool Selection",
    "34: Planning and Execution Topologies",
    "35: Foundational Approaches to Memory",
    "36: Retrieval-Augmented Generation and Semantic Memory",
    "37: LangGraph Memory Integration",
    "38: Nonparametric Exemplar Learning",
    "39: Reflexion and Self-Critique",
    "40: Parametric Fine-Tuning",
    "41: Single-Client Coordinator Scenarios",
    "42: Multiagent Patterns and Coordination",
    "43: Measurement and Evaluation Lifecycle",
    "44: Component Evaluation",
    "45: Holistic Evaluation",
    "46: Instrumentation and Observability",
    "47: Failure Detection and Variation",
    "48: Feedback Pipelines",
];

fn split_unique_milestones() -> (String, String, String) {
    let mut architecture = Vec::new();
    let mut implementation = Vec::new();
    let mut qa_eval = Vec::new();

    for (idx, milestone) in MILESTONES.iter().enumerate() {
        match idx % 3 {
            0 => architecture.push(*milestone),
            1 => implementation.push(*milestone),
            _ => qa_eval.push(*milestone),
        }
    }

    (architecture.join("\n"), implementation.join("\n"), qa_eval.join("\n"))
}

fn events_to_state(
    key: &'static str,
) -> impl Fn(&[adk_core::Event]) -> HashMap<String, serde_json::Value> {
    move |events| {
        let mut updates = HashMap::new();
        let text: String = events
            .iter()
            .filter_map(|event| event.content())
            .flat_map(|content| content.parts.iter())
            .filter_map(|part| part.text())
            .collect::<Vec<_>>()
            .join("");
        if !text.is_empty() {
            updates.insert(key.to_string(), json!(text));
        }
        updates
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    let api_key = match std::env::var("GOOGLE_API_KEY").or_else(|_| std::env::var("GEMINI_API_KEY"))
    {
        Ok(k) => k,
        Err(_) => {
            println!("Set GOOGLE_API_KEY or GEMINI_API_KEY to run this example.");
            return Ok(());
        }
    };

    let flash_id = resource_aware::model_flash_id();
    let pro_id = resource_aware::model_pro_id();
    let model_flash: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &flash_id)?);
    let model_pro: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &pro_id)?);

    let triage_agent = Arc::new(
        LlmAgentBuilder::new("triage")
            .description("Groups milestones into execution workstreams.")
            .model(model_flash.clone())
            .instruction(
                "You are a principal program manager. Given milestone issue titles, create 4-6 workstreams. \
                 Output: stream name, included issue numbers, objective, and handoff dependency notes.",
            )
            .build()?,
    );

    let architecture_agent = Arc::new(
        LlmAgentBuilder::new("architecture")
            .description("Designs architecture and integration plan.")
            .model(model_pro.clone())
            .instruction(
                "You are a staff architect. Build a technical architecture plan from the milestone workstreams. \
                 Include system boundaries, agent roles, model/tool/memory/orchestration choices, and risks.",
            )
            .build()?,
    );

    let implementation_agent = Arc::new(
        LlmAgentBuilder::new("implementation")
            .description("Creates delivery roadmap and sprint milestones.")
            .model(model_flash.clone())
            .instruction(
                "You are an engineering manager. Convert architecture + workstreams into a milestone execution roadmap. \
                 Provide phased delivery (Phase 1/2/3), dependencies, owners by role, and a critical path.",
            )
            .build()?,
    );

    let qa_eval_agent = Arc::new(
        LlmAgentBuilder::new("qa_eval")
            .description("Defines evaluation, observability, and quality gates.")
            .model(model_pro.clone())
            .instruction(
                "You are an AI quality lead. Build the validation strategy: component evals, holistic evals, \
                 instrumentation, failure detection, and release gates tied to milestone groups.",
            )
            .build()?,
    );

    let release_agent = Arc::new(
        LlmAgentBuilder::new("release_plan")
            .description("Produces launch-ready integrated delivery plan.")
            .model(model_pro.clone())
            .instruction(
                "You are the launch coordinator. Merge implementation and QA outputs into one release plan. \
                 Output sections: launch milestones, go/no-go checklist, dependencies, and 30/60/90-day follow-up.",
            )
            .build()?,
    );

    let load_milestones = FunctionNode::new("load_milestones", |_ctx: NodeContext| {
        let milestones_text = MILESTONES.join("\n");
        let (architecture_milestones, implementation_milestones, qa_milestones) =
            split_unique_milestones();
        Box::pin(async move {
            Ok(NodeOutput::new()
                .with_update("project_url", json!(PROJECT_URL))
                .with_update("milestones", json!(milestones_text))
                .with_update("architecture_milestones", json!(architecture_milestones))
                .with_update("implementation_milestones", json!(implementation_milestones))
                .with_update("qa_milestones", json!(qa_milestones)))
        })
    });

    let triage_node = AgentNode::new(triage_agent)
        .with_input_mapper(|state| {
            let url = state.get("project_url").and_then(|v| v.as_str()).unwrap_or("");
            let milestones = state.get("milestones").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Project board: {url}\n\nMilestones:\n{milestones}\n\nCluster these milestones into execution workstreams."
            ))
        })
        .with_output_mapper(events_to_state("triage_output"));

    let architecture_node = AgentNode::new(architecture_agent)
        .with_input_mapper(|state| {
            let triage = state.get("triage_output").and_then(|v| v.as_str()).unwrap_or("");
            let milestones = state
                .get("architecture_milestones")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Use ONLY these milestones for architecture planning (do not use other milestone numbers):\n\
                 {milestones}\n\nTriage context:\n{triage}\n\nCreate architecture and integration plan."
            ))
        })
        .with_output_mapper(events_to_state("architecture_output"));

    let implementation_node = AgentNode::new(implementation_agent)
        .with_input_mapper(|state| {
            let milestones = state
                .get("implementation_milestones")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let architecture = state
                .get("architecture_output")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Use ONLY these milestones for implementation planning (do not use other milestone numbers):\n\
                 {milestones}\n\nArchitecture context:\n{architecture}\n\nBuild implementation roadmap."
            ))
        })
        .with_output_mapper(events_to_state("implementation_output"));

    let qa_eval_node = AgentNode::new(qa_eval_agent)
        .with_input_mapper(|state| {
            let milestones = state.get("qa_milestones").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Use ONLY these milestones for QA/evaluation planning (do not use other milestone numbers):\n\
                 {milestones}\n\nBuild QA and evaluation plan."
            ))
        })
        .with_output_mapper(events_to_state("qa_output"));

    let release_node = AgentNode::new(release_agent)
        .with_input_mapper(|state| {
            let implementation = state
                .get("implementation_output")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let qa = state.get("qa_output").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Implementation plan:\n{implementation}\n\nQA/eval plan:\n{qa}\n\nProduce final release plan."
            ))
        })
        .with_output_mapper(events_to_state("release_plan"));

    let graph = StateGraph::with_channels(&[
        "project_url",
        "milestones",
        "architecture_milestones",
        "implementation_milestones",
        "qa_milestones",
        "triage_output",
        "architecture_output",
        "implementation_output",
        "qa_output",
        "release_plan",
    ])
    .add_node(load_milestones)
    .add_node(triage_node)
    .add_node(architecture_node)
    .add_node(implementation_node)
    .add_node(qa_eval_node)
    .add_node(release_node)
    .add_edge(START, "load_milestones")
    .add_edge("load_milestones", "triage")
    .add_edge("triage", "architecture")
    .add_edge("triage", "qa_eval")
    .add_edge("architecture", "implementation")
    .add_edge("implementation", "release_plan")
    .add_edge("qa_eval", "release_plan")
    .add_edge("release_plan", END)
    .compile()?;

    println!("=== Milestones Multi-Agent Graph ===");
    println!("Project: {PROJECT_URL}");
    println!("Models: flash={flash_id}, pro={pro_id}");
    println!(
        "Nodes: load_milestones -> triage -> architecture/qa_eval -> implementation -> release_plan\n"
    );

    let result = graph.invoke(State::new(), ExecutionConfig::new("milestone-graph-thread")).await?;
    println!("Unique milestone routing:");
    println!(
        "- architecture:\n{}\n",
        result.get("architecture_milestones").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "- implementation:\n{}\n",
        result.get("implementation_milestones").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "- qa_eval:\n{}\n",
        result.get("qa_milestones").and_then(|v| v.as_str()).unwrap_or("None")
    );

    println!(
        "--- TRIAGE ---\n{}\n",
        result.get("triage_output").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "--- ARCHITECTURE ---\n{}\n",
        result.get("architecture_output").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "--- IMPLEMENTATION ---\n{}\n",
        result.get("implementation_output").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "--- QA/EVAL ---\n{}\n",
        result.get("qa_output").and_then(|v| v.as_str()).unwrap_or("None")
    );
    println!(
        "--- RELEASE PLAN ---\n{}\n",
        result.get("release_plan").and_then(|v| v.as_str()).unwrap_or("None")
    );

    Ok(())
}
