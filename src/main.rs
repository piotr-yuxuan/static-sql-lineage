// SPDX-License-Identifier: EUPL-1.2
//! `static-sql-lineage`: the column lineage of SQL that writes relations.  How to run it
//! is in `docs/reference/protocol.md`.

mod answer;
mod catalog;
mod command;
mod dialect;
mod engine;
mod format;
mod lineage;
mod names;
mod order;
mod request;
mod shared;
mod syncs;
mod unused;
mod walk;
mod write;

use std::process::ExitCode;

use command::{Cli, Command, Verb};
use request::Request;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::fmt::format::FmtSpan;

/// The longest request read, in bytes: a project of 6,000 models is a few tens of
/// megabytes.
const LIMIT: u64 = 512 << 20;

fn main() -> ExitCode {
    let cli = Cli::given();
    let level = if cli.verbose { LevelFilter::INFO } else { LevelFilter::OFF };
    let subscriber = tracing_subscriber::fmt().with_writer(std::io::stderr).with_timer(()).with_max_level(level);
    subscriber.with_span_events(FmtSpan::CLOSE).init();
    let output = match cli {
        Cli { verb: None | Some(Verb::Request), .. } => Request::read(std::io::stdin().lock(), LIMIT)
            .and_then(Request::respond)
            .map(|response| serde_json::to_string(&response).expect("a response serializes")),
        Cli { verb: Some(verb), .. } => Command::read(verb).and_then(|command| command.run()),
    };
    match output {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{}: {reason}", env!("CARGO_PKG_NAME"));
            ExitCode::from(2)
        }
    }
}
