//! `bathynomos-release`: signs what the firmware checks in the files of a release, those of
//! every processor together. The workflow `release` runs it beside the boot key (ADR 0107).

use anyhow::Result;
use bathynomos_release::sign::{self, Args};
use clap::Parser;

#[derive(Parser)]
#[command(about = "Signs what the firmware checks in the files of a release")]
struct Cli {
    #[command(flatten)]
    args: Args,
}

fn main() -> Result<()> {
    sign::sign(&Cli::parse().args)
}
