//! Rebuild the review page for an isolated automatic run without using a GPU.
#[path = "support/review.rs"]
mod review;
use anyhow::{Context, Result};
use uuid::Uuid;

fn main() -> Result<()> {
    let ids = std::env::args()
        .skip(1)
        .map(|arg| Uuid::parse_str(&arg))
        .collect::<Result<Vec<_>, _>>()?;
    let first = ids
        .first()
        .context("provide one or more automatic run UUIDs")?;
    let root = std::env::current_dir()?.join(".local/automatic");
    if ids.len() == 1 {
        review::write_page(&root.join(first.to_string()))
    } else {
        review::compare_runs(&root, &ids)
    }
}
