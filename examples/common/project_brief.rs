//! Shared product context for ADK examples (one fictional studio codebase).
//!
//! Aligns examples with the same software project so they read as one product, not unrelated demos.
//! Pair each example with a card on your GitHub Project board; when you start work, move that
//! card to **In Progress** via `examples/scripts/mark-project-in-progress.sh`.

/// GitHub Project (view) for studio work tracking.
pub const STUDIO_BOARD_URL: &str = "https://github.com/users/sweeden-ttu/projects/11/views/1";

/// Product name and version (matches typical PRD / spec headers).
pub const PRODUCT_NAME: &str = "Consumer Law Application";
pub const PRODUCT_VERSION: &str = "1.0";

/// R1 — intake / complaints (see also `DesignPatterns/sample_spec.yml` style specs).
pub const REQ_COMPLAINTS: &str = "R1: The system shall process consumer complaints.";
/// R2 — responsiveness.
pub const REQ_PERFORMANCE: &str = "R2: The system shall be fast for intake workflows.";

/// Short scenario text for console demos (import in examples that seed user input).
#[allow(dead_code)]
pub const SAMPLE_COMPLAINT_SNIPPET: &str = "A customer paid $200 for a defective item; the seller \
promised a refund in 14 days but 30 days have passed with no payment.";

/// Print board link, requirements, and the command to mark the matching project card in progress.
pub fn print_studio_banner(example_slug: &str) {
    println!("\n[Studio] {} v{} — {}", PRODUCT_NAME, PRODUCT_VERSION, STUDIO_BOARD_URL);
    println!("  {} {}", REQ_COMPLAINTS, REQ_PERFORMANCE);
    println!("  When you start this example’s board card, set Status to In Progress:");
    println!("    examples/scripts/mark-project-in-progress.sh {example_slug}");
    println!();
}
