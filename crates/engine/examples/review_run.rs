//! Rebuild the review page for an isolated automatic run without using a GPU.
#[path = "support/review.rs"]
mod review;
use anyhow::{Context, Result};
use uuid::Uuid;

fn main() -> Result<()> {
    let run = Uuid::parse_str(
        &std::env::args()
            .nth(1)
            .context("provide the automatic run UUID")?,
    )?;
    let root = std::env::current_dir()?
        .join(".local/automatic")
        .join(run.to_string());
    review::write_page(&root)
}
