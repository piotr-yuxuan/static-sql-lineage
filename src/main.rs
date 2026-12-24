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
mod workaround;
mod write;

use std::io::IsTerminal;
use std::num::NonZeroUsize;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use command::{Cli, Command, Verb};
use describe::Description;
use request::Request;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::FmtSpan;

/// The longest request read, in bytes: a project of 6,000 models is a few tens of
/// megabytes.
const LIMIT: u64 = 512 << 20;

/// What `make` makes of each of `items`, in their order: on the calling thread for one
/// item; else on at most as many threads as the machine runs at once, each a run of
/// consecutive items in the caller's span, with the main thread's 8 MiB of stack, which
/// deep queries need. A run whose thread cannot start is made on the calling thread; the
/// first panic, in the items' order, ends the caller once the threads before it end.
pub fn in_parallel<T: Sync, U: Send>(items: &[T], make: impl Fn(&T) -> U + Sync) -> Vec<U> {
    if items.len() < 2 {
        return items.iter().map(make).collect();
    }
    let size = items.len().div_ceil(std::thread::available_parallelism().map_or(1, NonZeroUsize::get));
    let span = tracing::Span::current();
    std::thread::scope(|threads| {
        let runs: Vec<_> = (items.chunks(size))
            .map(|run| {
                let builder = std::thread::Builder::new().stack_size(8 << 20);
                (run, builder.spawn_scoped(threads, || span.in_scope(|| run.iter().map(&make).collect::<Vec<_>>())))
            })
            .collect();
        let mut made = Vec::with_capacity(items.len());
        for (run, started) in runs {
            match started {
                Ok(thread) => made.extend(thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))),
                Err(_) => made.extend(run.iter().map(&make)),
            }
        }
        made
    })
}

fn main() -> ExitCode {
    // A usage error, help and the version are clap's to print, and end the process.
    let cli = Cli::parse();
    // The log asked for: by -v when given, else by the first variable set, else none.
    let level = [None, Some("info"), Some("debug"), Some("trace")][usize::from(cli.verbose.min(3))].map(String::from);
    let variable = |name| std::env::var(name).ok();
    let filter = level.or_else(|| variable("STATIC_SQL_LINEAGE_LOG")).or_else(|| variable("RUST_LOG"));
    let filter = EnvFilter::new(filter.as_deref().unwrap_or("off"));
    let subscriber = tracing_subscriber::fmt().with_writer(std::io::stderr).with_timer(()).with_env_filter(filter);
    subscriber.with_span_events(FmtSpan::CLOSE).init();
    let output = match cli {
        Cli { describe: true, .. } => Ok((
            serde_json::to_string(&Description::of_build(include_str!("../Cargo.lock")))
                .expect("a description serializes"),
            ExitCode::SUCCESS,
        )),
        Cli { verb: None, .. } if std::io::stdin().is_terminal() => {
            let reason = "standard input is a terminal: give a request on it, `-` to read one from it, or a command";
            Cli::command().error(ErrorKind::MissingSubcommand, reason).exit()
        }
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
