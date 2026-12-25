// SPDX-License-Identifier: EUPL-1.2
//! `static-sql-lineage`: the column lineage of SQL that writes relations.  How to run it
//! is in `docs/protocol.md`.

mod answer;
mod catalog;
mod command;
mod describe;
mod dialect;
mod edge;
mod format;
mod graph;
mod lineage;
mod relation;
mod request;
mod script;
mod shared;
mod workaround;
mod write;

use std::process::ExitCode;

use clap::CommandFactory;
use command::{Cli, Command, Verb};
use describe::Description;
use request::Request;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::FmtSpan;

/// The longest request read, in bytes: a project of 6,000 models is a few tens of
/// megabytes.
const LIMIT: u64 = 512 << 20;

fn main() -> ExitCode {
    let cli = Cli::given();
    let filter = EnvFilter::new(cli.log());
    let subscriber = tracing_subscriber::fmt().with_writer(std::io::stderr).with_timer(()).with_env_filter(filter);
    subscriber.with_span_events(FmtSpan::CLOSE).init();
    let output = match cli {
        Cli { describe: true, .. } => Ok((
            serde_json::to_string(&Description::of_build(include_str!("../Cargo.lock")))
                .expect("a description serializes"),
            ExitCode::SUCCESS,
        )),
        Cli { verb: None | Some(Verb::Request), .. } => Request::read(std::io::stdin().lock(), LIMIT)
            .and_then(Request::respond)
            .map(|response| (serde_json::to_string(&response).expect("a response serializes"), ExitCode::SUCCESS)),
        Cli { verb: Some(Verb::Completions { shell }), .. } => {
            clap_complete::generate(shell, &mut Cli::command(), "static-sql-lineage", &mut std::io::stdout());
            return ExitCode::SUCCESS;
        }
        Cli { verb: Some(verb), .. } => Command::read(verb).and_then(|command| command.run()),
    };
    match output {
        Ok((output, code)) => {
            println!("{output}");
            code
        }
        Err(reason) => {
            eprintln!("static-sql-lineage: {reason}");
            ExitCode::from(2)
        }
    }
}
