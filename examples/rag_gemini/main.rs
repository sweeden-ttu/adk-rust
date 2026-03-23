//! RAG + Gemini Thinking Model Example
//!
//! Demonstrates retrieval-augmented generation with a Gemini thinking model.
//! This exercises the exact scenario from issue #205: multi-turn tool calling
//! with a thinking model that produces `thoughtSignature` in responses.
//!
//! ```bash
//! GOOGLE_API_KEY=... cargo run --example rag_gemini --features rag-gemini
//! ```
//!
//! Retrieval corpus describes **Consumer Law Application** policies and workflows (fictional sample text).

#[path = "../common/project_brief.rs"]
mod project_brief;

use adk_agent::LlmAgentBuilder;
use adk_model::gemini::GeminiModel;
use adk_rag::{
    Document, FixedSizeChunker, GeminiEmbeddingProvider, InMemoryVectorStore, RagConfig,
    RagPipeline, RagTool,
};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let api_key = std::env::var("GOOGLE_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .expect("GOOGLE_API_KEY or GEMINI_API_KEY must be set");

    // Use the latest thinking model — this is the scenario that was crashing in #205
    let model_name =
        std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".to_string());

    println!("=== RAG + Gemini Thinking Model ===");
    println!("Model: {model_name}");
    println!();
    project_brief::print_studio_banner("rag_gemini");

    // --- Build RAG pipeline with Gemini embeddings + in-memory store ---
    let embedding_provider = GeminiEmbeddingProvider::new(&api_key)?;
    let vector_store = InMemoryVectorStore::new();
    let chunker = FixedSizeChunker::new(256, 50);

    let pipeline = Arc::new(
        RagPipeline::builder()
            .config(RagConfig { top_k: 3, similarity_threshold: 0.0, ..Default::default() })
            .embedding_provider(Arc::new(embedding_provider))
            .vector_store(Arc::new(vector_store))
            .chunker(Arc::new(chunker))
            .build()?,
    );

    // --- Ingest sample documents ---
    pipeline.create_collection("docs").await?;

    let documents = vec![
        Document {
            id: "intake-sla".into(),
            text: "Consumer Law Application SLA: acknowledge new complaints within 1 business day; \
                   assign a caseworker within 3 business days for high-priority financial harm. \
                   Log every merchant contact attempt with timestamp and channel."
                .into(),
            metadata: Default::default(),
            source_uri: None,
        },
        Document {
            id: "refund-evidence".into(),
            text: "Refund disputes: required evidence includes order confirmation, proof of payment, \
                   photos of defects if applicable, return tracking, and any written refund promises. \
                   If the merchant disputes receipt, prioritize carrier delivery scans."
                .into(),
            metadata: Default::default(),
            source_uri: None,
        },
        Document {
            id: "chargeback-basics".into(),
            text: "Chargebacks: card networks allow consumers to dispute charges when goods are not as \
                   described or not received. Intake should capture issuer, last four digits, dispute \
                   window per network rules, and prior good-faith resolution attempts."
                .into(),
            metadata: Default::default(),
            source_uri: None,
        },
    ];

    for doc in &documents {
        pipeline.ingest("docs", doc).await?;
    }
    println!("Ingested {} documents into 'docs' collection", documents.len());

    // --- Build agent with RAG tool + thinking model ---
    let model = GeminiModel::new(&api_key, &model_name)?;
    let rag_tool = RagTool::new(pipeline, "docs");

    let agent = LlmAgentBuilder::new("rag_agent")
        .description("Consumer Law Application knowledge assistant with RAG retrieval")
        .instruction(
            "You answer questions about the Consumer Law Application using rag_search first. \
             Cite document ids from retrieval. Be concise and intake-oriented; do not give individualized legal advice.",
        )
        .model(Arc::new(model))
        .tool(Arc::new(rag_tool))
        .build()?;

    println!("Agent ready. Try: 'What evidence do we require for refund disputes?'\n");

    adk_cli::console::run_console(
        Arc::new(agent),
        "rag_gemini_app".to_string(),
        "user1".to_string(),
    )
    .await?;

    Ok(())
}
