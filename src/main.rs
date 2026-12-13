use clap::{CommandFactory, Parser};
use ksub::{
    cli::{Cli, Cmd},
    k8s::config::Config,
    ops, submit,
};

#[tokio::main]
async fn main() {
    if let Err(e) = real().await {
        eprintln!("ksub: {e:#}");
        std::process::exit(1);
    }
}

async fn real() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cfg = Config::load()?;
    match cli.cmd {
        None if cli.submit.script.is_none() => {
            Cli::command().print_help()?;
            std::process::exit(2);
        }
        None => submit::run(cli.submit, &cfg).await,
        Some(Cmd::Q { all }) => ops::q::run(&cfg, all).await,
        Some(Cmd::Cancel { id }) => ops::cancel::run(&cfg, &id).await,
        Some(Cmd::Show { id }) => ops::show::run(&cfg, &id).await,
        Some(Cmd::Logs { id, follow, index }) => ops::logs::run(&cfg, &id, follow, index).await,
        Some(Cmd::Hist) => ops::hist::run(&cfg).await,
        Some(Cmd::Nodes) => ops::nodes::run(&cfg).await,
        Some(Cmd::Hold { id }) => ops::hold::run(&cfg, &id, true).await,
        Some(Cmd::Release { id }) => ops::hold::run(&cfg, &id, false).await,
        Some(c @ Cmd::Run { .. }) => ops::run::run(&cfg, c).await,
    }
}
