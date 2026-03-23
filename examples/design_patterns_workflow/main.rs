//! Design-patterns graph: multi-agent collaboration, memory, guardrails, artifacts,
//! eval fixtures, optional browser probe, and **Ch.16 resource-aware routing** (Flash vs Pro).
//! Writes outputs under `projects/ll/_data/adk/`.
//!
//! Design mapping (see `DesignPatterns/` markdown in your workspace):
//! - Ch.7 Multi-Agent Collaboration: planner → worker → critic pipeline.
//! - Ch.9 Learning & Adaptation: `adapt` node records a run summary into memory + disk.
//! - Ch.16 Resource-Aware Optimization: `resource_router` tier + conditional edges to
//!   eco (all Flash) / balanced (Flash worker + Pro critic) / quality (Pro worker + Pro critic).
//! - Ch.17 Reasoning Techniques: planner instructions (CoT / ReAct-style decomposition).
//! - Ch.18 Guardrails: `ContentFilter` + `PiiRedactor` on agents.
//!
//! Env:
//! - `LL_DATA_ROOT` — override output root (default: `<repo>/examples/../../projects/ll/_data/adk`)
//! - `ADK_RESOURCE_TIER` — `eco` | `balanced` | `quality` (overrides heuristic on `task_text`)
//! - `ADK_MODEL_FLASH`, `ADK_MODEL_PRO` — Gemini model ids (defaults: 2.5-flash / 2.5-pro)
//! - `ADK_DESIGN_PATTERNS_BROWSER=1` — run optional `adk-browser` probe (needs chromedriver + Chrome)
//! - `CHROMEDRIVER_PATH`, `CHROME_BINARY`, `ADK_BROWSER_URL`
//!
//! Run: `cargo run -p adk-examples --example design_patterns_workflow`
//!
//! Default graph task is framed for the **Consumer Law Application** studio project
//! (board: see `examples/common/project_brief.rs`).

#[path = "../common/project_brief.rs"]
mod project_brief;

#[path = "../common/resource_aware.rs"]
mod resource_aware;

use adk_agent::LlmAgentBuilder;
use adk_agent::guardrails::{ContentFilter, GuardrailSet, PiiRedactor};
use adk_artifact::{FileArtifactService, ScopedArtifacts};
use adk_browser::{BrowserConfig, BrowserSession};
use adk_core::{Artifacts, Llm, Part};
use adk_eval::schema::ContentData;
use adk_eval::{EvalCase, TestFile, Turn};
use adk_graph::{
    edge::{END, START},
    error::GraphError,
    graph::StateGraph,
    node::{AgentNode, ExecutionConfig, FunctionNode, NodeContext, NodeOutput},
    state::State,
};
use adk_memory::{InMemoryMemoryService, MemoryEntry, MemoryService, MemoryServiceAdapter};
use adk_model::GeminiModel;
use chrono::Utc;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thirtyfour::{ChromiumLikeCapabilities, DesiredCapabilities};

const APP: &str = "design_patterns_graph";
const USER: &str = "local_user";

fn resolve_ll_data_adk_root() -> PathBuf {
    if let Ok(p) = std::env::var("LL_DATA_ROOT") {
        return PathBuf::from(p);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/ll/_data/adk")
}

async fn ensure_dir(path: &Path) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(path).await?;
    Ok(())
}

async fn write_eval_fixture(eval_dir: &Path) -> anyhow::Result<()> {
    let path = eval_dir.join("collab_graph_smoke.test.json");
    let test_file = TestFile {
        eval_set_id: "collab_graph_smoke".to_string(),
        name: "Consumer Law Application — collaboration graph smoke".to_string(),
        description:
            "Sanity eval for multi-agent graph handoff on an intake task (manual or runner use)."
                .to_string(),
        eval_cases: vec![EvalCase {
            eval_id: "handoff_plan_to_answer".to_string(),
            description: "User asks for a short plan for complaint documentation.".to_string(),
            conversation: vec![Turn {
                invocation_id: "t1".to_string(),
                user_content: ContentData::text(
                    "Outline two steps to document a consumer refund delay for escalation.",
                ),
                final_response: Some(ContentData::model_response(
                    "1) Collect order ID, promise date, and proof of contact. 2) Summarize timeline in 3 bullets for the caseworker.",
                )),
                intermediate_data: None,
            }],
            session_input: Default::default(),
            tags: vec![
                "graph".into(),
                "collab".into(),
                "consumer-law".into(),
                "resource-aware".into(),
            ],
        }],
    };
    let json = serde_json::to_string_pretty(&test_file)?;
    tokio::fs::write(&path, json).await?;
    Ok(())
}

async fn optional_browser_context() -> String {
    if std::env::var("ADK_DESIGN_PATTERNS_BROWSER").ok().as_deref() != Some("1") {
        return "Browser probe skipped (set ADK_DESIGN_PATTERNS_BROWSER=1 to enable).".to_string();
    }
    let url =
        std::env::var("ADK_BROWSER_URL").unwrap_or_else(|_| "https://example.com".to_string());
    let chromedriver =
        std::env::var("CHROMEDRIVER_PATH").unwrap_or_else(|_| "chromedriver".to_string());

    let mut child = match tokio::process::Command::new(&chromedriver)
        .arg("--port=9515")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return format!("chromedriver spawn failed: {e}"),
    };
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

    let mut caps = DesiredCapabilities::chrome();
    if let Ok(bin) = std::env::var("CHROME_BINARY") {
        if let Err(e) = caps.set_binary(&bin) {
            let _ = child.kill().await;
            return format!("set_binary failed: {e}");
        }
    }

    let config = BrowserConfig::new()
        .webdriver_url("http://localhost:9515")
        .headless(true)
        .viewport(1280, 720);
    let browser = Arc::new(BrowserSession::new(config));

    let result = async {
        browser.start().await.map_err(|e| e.to_string())?;
        browser.navigate(&url).await.map_err(|e| e.to_string())?;
        let title = browser.title().await.map_err(|e| e.to_string())?;
        browser.stop().await.map_err(|e| e.to_string())?;
        Ok::<String, String>(format!("Opened {url} — title: {title}"))
    }
    .await;

    let _ = child.kill().await;

    match result {
        Ok(s) => s,
        Err(e) => format!("browser error: {e}"),
    }
}

fn tier_route(state: &State) -> String {
    state
        .get("resource_tier")
        .and_then(|v| v.as_str())
        .filter(|s| matches!(*s, "eco" | "balanced" | "quality"))
        .unwrap_or("balanced")
        .to_string()
}

fn worker_graph_input(state: &State) -> adk_core::Content {
    let task = state.get("task_text").and_then(|v| v.as_str()).unwrap_or("");
    let plan = state.get("plan").and_then(|v| v.as_str()).unwrap_or("");
    adk_core::Content::new("user")
        .with_text(format!("Task:\n{task}\n\nApproved plan:\n{plan}\n\nExecute and answer."))
}

fn critic_graph_input(state: &State) -> adk_core::Content {
    let plan = state.get("plan").and_then(|v| v.as_str()).unwrap_or("");
    let work = state.get("work_product").and_then(|v| v.as_str()).unwrap_or("");
    adk_core::Content::new("user")
        .with_text(format!("Plan:\n{plan}\n\nWorker output:\n{work}\n\nReview now."))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();

    project_brief::print_studio_banner("design_patterns_workflow");

    let data_root = resolve_ll_data_adk_root();
    let artifacts_root = data_root.join("artifacts");
    let eval_dir = data_root.join("eval");
    let graph_runs = data_root.join("graph_runs");

    ensure_dir(&data_root).await?;
    ensure_dir(&artifacts_root).await?;
    ensure_dir(&eval_dir).await?;
    ensure_dir(&graph_runs).await?;
    write_eval_fixture(&eval_dir).await?;

    let api_key = match std::env::var("GOOGLE_API_KEY").or_else(|_| std::env::var("GEMINI_API_KEY"))
    {
        Ok(k) => k,
        Err(_) => {
            println!("Set GOOGLE_API_KEY or GEMINI_API_KEY to run LLM nodes.");
            println!("Outputs prepared under: {}", data_root.display());
            return Ok(());
        }
    };

    let flash_id = resource_aware::model_flash_id();
    let pro_id = resource_aware::model_pro_id();
    let model_flash: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &flash_id)?);
    let model_pro: Arc<dyn Llm> = Arc::new(GeminiModel::new(&api_key, &pro_id)?);

    let memory_service = Arc::new(InMemoryMemoryService::new());
    memory_service
        .add_session(
            APP,
            USER,
            "bootstrap",
            vec![
                MemoryEntry {
                    content: adk_core::Content::new("user").with_text(
                        "Reasoning playbook: use short chain-of-thought (bullet steps), then act. \
                         Prefer ReAct: Thought → Action → Observation. Self-correct if evidence conflicts.",
                    ),
                    author: "DesignPatterns/Ch17".to_string(),
                    timestamp: Utc::now(),
                },
                MemoryEntry {
                    content: adk_core::Content::new("user").with_text(
                        "Resource-aware routing (Ch.16): prefer Flash for short/simple intake; use Pro for deep or \
                         high-stakes reasoning. Planner stays on Flash for latency; worker/critic tiers follow \
                         resource_tier in state (eco / balanced / quality).",
                    ),
                    author: "DesignPatterns/Ch16".to_string(),
                    timestamp: Utc::now(),
                },
                MemoryEntry {
                    content: adk_core::Content::new("user").with_text(
                        "Safety: refuse harmful instructions; redact emails/phones; stay on task.",
                    ),
                    author: "DesignPatterns/Ch18".to_string(),
                    timestamp: Utc::now(),
                },
            ],
        )
        .await?;

    let memory_adapter: Arc<dyn adk_core::Memory> =
        Arc::new(MemoryServiceAdapter::new(memory_service.clone(), APP, USER));

    let file_artifacts = Arc::new(FileArtifactService::new(&artifacts_root));

    let input_guardrails =
        || GuardrailSet::new().with(ContentFilter::harmful_content()).with(PiiRedactor::new());
    let output_guardrails = || GuardrailSet::new().with(ContentFilter::harmful_content());

    let worker_instruction = "You are the worker agent for consumer-intake tasks. Follow the plan from state. Produce a concise answer \
                 (markdown) that completes the user's task. Stay factual; note uncertainty briefly; no individualized legal advice.";
    let critic_instruction = "You are the critic agent. Review the worker output against the plan. \
                 List strengths, risks, and one concrete improvement. Keep under 12 lines.";

    let planner = Arc::new(
        LlmAgentBuilder::new("planner")
            .description("Decomposes the task using structured reasoning (Ch.16: always Flash for fast planning).")
            .model(model_flash.clone())
            .instruction(
                "You are the planning agent for the Consumer Law Application. Use brief chain-of-thought: \
                 list assumptions, break the task into 2-4 concrete intake steps, then output the plan as numbered lines. \
                 If browser context is provided, factor it into your plan.",
            )
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );

    let worker_eco = Arc::new(
        LlmAgentBuilder::new("worker_eco")
            .description("Worker (Ch.16 eco tier — Flash).")
            .model(model_flash.clone())
            .instruction(worker_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );
    let worker_bal = Arc::new(
        LlmAgentBuilder::new("worker_bal")
            .description("Worker (Ch.16 balanced tier — Flash).")
            .model(model_flash.clone())
            .instruction(worker_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );
    let worker_qual = Arc::new(
        LlmAgentBuilder::new("worker_qual")
            .description("Worker (Ch.16 quality tier — Pro).")
            .model(model_pro.clone())
            .instruction(worker_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );

    let critic_eco = Arc::new(
        LlmAgentBuilder::new("critic_eco")
            .description("Critic (Ch.16 eco — Flash).")
            .model(model_flash.clone())
            .instruction(critic_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );
    let critic_bal = Arc::new(
        LlmAgentBuilder::new("critic_bal")
            .description("Critic (Ch.16 balanced — Pro QA).")
            .model(model_pro.clone())
            .instruction(critic_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );
    let critic_qual = Arc::new(
        LlmAgentBuilder::new("critic_qual")
            .description("Critic (Ch.16 quality — Pro).")
            .model(model_pro.clone())
            .instruction(critic_instruction)
            .input_guardrails(input_guardrails())
            .output_guardrails(output_guardrails())
            .build()?,
    );

    let planner_node = AgentNode::new(planner)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(|state| {
            let task = state.get("task_text").and_then(|v| v.as_str()).unwrap_or("");
            let browser = state.get("browser_context").and_then(|v| v.as_str()).unwrap_or("");
            let tier = state.get("resource_tier").and_then(|v| v.as_str()).unwrap_or("balanced");
            let why = state.get("resource_rationale").and_then(|v| v.as_str()).unwrap_or("");
            adk_core::Content::new("user").with_text(format!(
                "Task:\n{task}\n\nBrowser context:\n{browser}\n\nResource tier: {tier}. Routing note: {why}\n\nProduce a numbered plan."
            ))
        })
        .with_output_mapper(events_from_agent("plan"));

    let worker_eco_node = AgentNode::new(worker_eco)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(worker_graph_input)
        .with_output_mapper(events_from_agent("work_product"));
    let worker_bal_node = AgentNode::new(worker_bal)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(worker_graph_input)
        .with_output_mapper(events_from_agent("work_product"));
    let worker_qual_node = AgentNode::new(worker_qual)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(worker_graph_input)
        .with_output_mapper(events_from_agent("work_product"));

    let critic_eco_node = AgentNode::new(critic_eco)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(critic_graph_input)
        .with_output_mapper(events_from_agent("critique"));
    let critic_bal_node = AgentNode::new(critic_bal)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(critic_graph_input)
        .with_output_mapper(events_from_agent("critique"));
    let critic_qual_node = AgentNode::new(critic_qual)
        .with_memory(memory_adapter.clone())
        .with_input_mapper(critic_graph_input)
        .with_output_mapper(events_from_agent("critique"));

    let memory_for_adapt = memory_service.clone();
    let artifacts_backend = file_artifacts.clone();
    let graph_runs_dir = graph_runs.clone();
    let data_root_label = data_root.display().to_string();
    let flash_id_for_adapt = flash_id.clone();
    let pro_id_for_adapt = pro_id.clone();

    let browser_node = FunctionNode::new("browser_probe", |_ctx: NodeContext| {
        Box::pin(async move {
            let note = optional_browser_context().await;
            Ok(NodeOutput::new().with_update("browser_context", json!(note)))
        })
    });

    let resource_router = FunctionNode::new("resource_router", |ctx: NodeContext| {
        let task = ctx.state.get("task_text").and_then(|v| v.as_str()).unwrap_or("").to_string();
        Box::pin(async move {
            let tier = resource_aware::tier_for_task(&task);
            let rationale = resource_aware::tier_rationale(&task, tier);
            Ok(NodeOutput::new()
                .with_update("resource_tier", json!(tier.as_str()))
                .with_update("resource_rationale", json!(rationale)))
        })
    });

    let adapt_node = FunctionNode::new("adapt", move |ctx: NodeContext| {
        let memory = memory_for_adapt.clone();
        let artifacts_backend = artifacts_backend.clone();
        let runs_dir = graph_runs_dir.clone();
        let data_root_label = data_root_label.clone();
        let flash_m = flash_id_for_adapt.clone();
        let pro_m = pro_id_for_adapt.clone();
        Box::pin(async move {
            let thread = ctx.config.thread_id.clone();
            let plan = ctx.state.get("plan").and_then(|v| v.as_str()).unwrap_or("");
            let work = ctx.state.get("work_product").and_then(|v| v.as_str()).unwrap_or("");
            let critique = ctx.state.get("critique").and_then(|v| v.as_str()).unwrap_or("");
            let resource_tier =
                ctx.state.get("resource_tier").and_then(|v| v.as_str()).unwrap_or("balanced");
            let resource_rationale =
                ctx.state.get("resource_rationale").and_then(|v| v.as_str()).unwrap_or("");

            let risk_hits = ["risk", "issue", "unsafe", "incorrect"]
                .iter()
                .filter(|w| critique.to_lowercase().contains(*w))
                .count();
            let score = 1.0_f32 - (risk_hits as f32 * 0.15).min(0.6);

            let learning_line = format!(
                "run={thread} tier={resource_tier} adaptation_score={score:.2}; critique_keywords={risk_hits}; \
                 prefer shorter plans when risks appear; tune ADK_RESOURCE_TIER if cost/latency skews."
            );

            memory
                .add_session(
                    APP,
                    USER,
                    &thread,
                    vec![MemoryEntry {
                        content: adk_core::Content::new("user").with_text(learning_line.clone()),
                        author: "adaptation".to_string(),
                        timestamp: Utc::now(),
                    }],
                )
                .await
                .map_err(|e| GraphError::NodeExecutionFailed {
                    node: "adapt".into(),
                    message: e.to_string(),
                })?;

            let summary = json!({
                "thread_id": thread,
                "resource_tier": resource_tier,
                "resource_rationale": resource_rationale,
                "model_flash": flash_m,
                "model_pro": pro_m,
                "adaptation_score": score,
                "plan_preview": &plan.chars().take(400).collect::<String>(),
                "work_preview": &work.chars().take(400).collect::<String>(),
                "critique_preview": &critique.chars().take(400).collect::<String>(),
                "data_root": data_root_label,
            });

            let run_path = runs_dir.join(format!("{thread}.json"));
            let bytes = serde_json::to_vec_pretty(&summary).map_err(|e| {
                GraphError::NodeExecutionFailed { node: "adapt".into(), message: e.to_string() }
            })?;
            tokio::fs::write(&run_path, bytes).await.map_err(|e| {
                GraphError::NodeExecutionFailed { node: "adapt".into(), message: e.to_string() }
            })?;

            let summary_text = summary.to_string();
            let scoped = ScopedArtifacts::new(
                artifacts_backend.clone(),
                APP.to_string(),
                USER.to_string(),
                thread.clone(),
            );
            scoped
                .save("last_graph_run.json", &Part::Text { text: summary_text.clone() })
                .await
                .map_err(|e| GraphError::NodeExecutionFailed {
                    node: "adapt".into(),
                    message: e.to_string(),
                })?;

            Ok(NodeOutput::new()
                .with_update("learning_log", json!(learning_line))
                .with_update("adaptation_notes", json!(summary_text)))
        })
    });

    let graph = StateGraph::with_channels(&[
        "task_text",
        "browser_context",
        "resource_tier",
        "resource_rationale",
        "plan",
        "work_product",
        "critique",
        "learning_log",
        "adaptation_notes",
    ])
    .add_node(browser_node)
    .add_node(resource_router)
    .add_node(planner_node)
    .add_node(worker_eco_node)
    .add_node(worker_bal_node)
    .add_node(worker_qual_node)
    .add_node(critic_eco_node)
    .add_node(critic_bal_node)
    .add_node(critic_qual_node)
    .add_node(adapt_node)
    .add_edge(START, "browser_probe")
    .add_edge("browser_probe", "resource_router")
    .add_conditional_edges(
        "resource_router",
        tier_route,
        [("eco", "planner"), ("balanced", "planner"), ("quality", "planner")],
    )
    .add_conditional_edges(
        "planner",
        tier_route,
        [("eco", "worker_eco"), ("balanced", "worker_bal"), ("quality", "worker_qual")],
    )
    .add_edge("worker_eco", "critic_eco")
    .add_edge("worker_bal", "critic_bal")
    .add_edge("worker_qual", "critic_qual")
    .add_edge("critic_eco", "adapt")
    .add_edge("critic_bal", "adapt")
    .add_edge("critic_qual", "adapt")
    .add_edge("adapt", END)
    .compile()?;

    let thread_id = format!(
        "run-{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
    );
    let mut input = State::new();
    input.insert(
        "task_text".into(),
        json!(
            "For the Consumer Law Application: summarize how planner–worker–critic collaboration \
             plus an adaptation/memory step improves intake quality, in 5 bullets."
        ),
    );

    let exec_config = ExecutionConfig::new(&thread_id);
    let result: State = graph.invoke(input, exec_config).await?;

    println!("--- Final state keys ---");
    for key in
        ["resource_tier", "resource_rationale", "plan", "work_product", "critique", "learning_log"]
    {
        if let Some(v) = result.get(key) {
            println!("{key}: {v}");
        }
    }
    println!("\nArtifacts root: {}", artifacts_root.display());
    println!("Eval fixture: {}", eval_dir.join("collab_graph_smoke.test.json").display());
    let run_file = graph_runs.join(format!("{thread_id}.json"));
    println!("Graph run JSON: {}", run_file.display());

    Ok(())
}

fn events_from_agent(
    key: &'static str,
) -> Box<
    dyn Fn(&[adk_core::Event]) -> std::collections::HashMap<String, serde_json::Value>
        + Send
        + Sync,
> {
    Box::new(move |events| {
        let mut out = std::collections::HashMap::new();
        let text: String = events
            .iter()
            .filter_map(|e| e.content())
            .flat_map(|c| c.parts.iter())
            .filter_map(|p| p.text())
            .collect::<Vec<_>>()
            .join("");
        if !text.is_empty() {
            out.insert(key.to_string(), json!(text));
        }
        out
    })
}
