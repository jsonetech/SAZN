//! SAZN workspace automation: architecture gates and developer tooling.
#![forbid(unsafe_code)]

mod arch;

use anyhow::{bail, Context, Result};
use cargo_metadata::MetadataCommand;

fn main() -> Result<()> {
    let command = std::env::args().nth(1);
    match command.as_deref() {
        Some("arch") => {
            let metadata = MetadataCommand::new()
                .exec()
                .context("failed to run `cargo metadata`")?;
            arch::run_all(&metadata)?;
        }
        other => bail!("unknown xtask command {other:?} (expected: arch)"),
    }
    Ok(())
}
