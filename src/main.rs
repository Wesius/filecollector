use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let cli = filecollector::Cli::parse();
    filecollector::run(cli)
}
