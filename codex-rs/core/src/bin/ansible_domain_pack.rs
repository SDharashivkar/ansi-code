use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

#[derive(Parser)]
#[command(name = "codex-write-ansible-domain-pack")]
struct Args {
    #[arg(long, value_name = "PATH")]
    repo: PathBuf,
    #[arg(long, value_name = "PATH")]
    out: Option<PathBuf>,
    #[arg(long, value_name = "REVISION")]
    source_revision: Option<String>,
    #[arg(long, value_name = "RFC3339")]
    generated_at: Option<String>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let out_dir = args
        .out
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("domain_packs/ansible"));
    codex_core::domain_pack::write_ansible_domain_pack(
        &args.repo,
        &out_dir,
        args.source_revision.as_deref(),
        args.generated_at.as_deref(),
    )?;
    Ok(())
}
