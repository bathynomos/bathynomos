//! `bathynomos-release`: signs the files of a release, those of every processor together.
//! The workflow `release` runs it beside the keys (ADR 0107).

use anyhow::Result;
use bathynomos_release::sign::{self, Args};
use clap::Parser;

#[derive(Parser)]
#[command(about = "Signs the files of a release, those of every processor")]
struct Cli {
    #[command(flatten)]
    args: Args,
}

fn main() -> Result<()> {
    sign::sign(&Cli::parse().args)
}
