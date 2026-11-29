// SPDX-License-Identifier: EUPL-1.2
//! The commands, as the command line names them, and what they print.

use std::path::PathBuf;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{ArgAction, Args, Parser, Subcommand};
use clap_complete::Shell;
use serde_json::json;
use tracing::field::Empty;

use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::graph::Graph;
use crate::in_parallel;
use crate::lineage::{Lineage, Start};
use crate::relation::Defaults;
use crate::script::Script;

/// The command line: `--describe`, or a command; with neither, a request on standard input.
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
#[command(after_help = "With no argument, a request of protocol 1 on standard input, unless it is a terminal.")]
pub struct Cli {
    /// Print what this build is, as JSON.
    #[arg(long, conflicts_with = "verbose")]
    pub describe: bool,
    /// Log on standard error: -v info, -vv debug, -vvv trace.
    #[arg(short, action = ArgAction::Count, global = true)]
    pub verbose: u8,
    #[command(subcommand)]
    pub verb: Option<Verb>,
}

/// The options that the commands share, and their paths.
#[derive(Args)]
pub struct Options {
    /// The dialect of the scripts.
    #[arg(long, value_parser = PossibleValuesParser::new(Dialect::built().into_iter().map(Dialect::name))
        .try_map(|name: String| Dialect::named(&name)))]
    dialect: Dialect,
    /// The database that completes a name of fewer than three parts.
    #[arg(long)]
    database: Option<String>,
    /// The schema that completes a name of fewer than three parts; for a database alone,
    /// the dialect's usual one.
    #[arg(long)]
    schema: Option<String>,
    /// Print JSON rather than text.
    #[arg(long)]
    json: bool,
    /// A file, or a directory whose files ending `.sql` are read, sorted by path.
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

/// A command's argument, a column or a write, then its options and its paths.
#[derive(Args)]
pub struct Argument {
    #[arg(value_name = "RELATION.COLUMN")]
    argument: String,
    #[command(flatten)]
    options: Options,
}

/// What follows `static-sql-lineage`: a command, with its argument, its options and its
/// paths; `completions` and its shell; or `-`.
#[derive(Subcommand)]
pub enum Verb {
    /// The writes of the scripts, in the order to migrate them in.
    Graph(Options),
    /// A column's edges upstream, through the writes that fill its relation.
    Trace(Argument),
    /// A column's edges downstream, through the writes that read it.
    Uses(Argument),
    /// One write in brief, by its id as `graph` prints it.
    #[command(mut_args(|arg| if arg.get_id() == "argument" { arg.value_name("ID") } else { arg }))]
    Outline(Argument),
    /// A script that completes the command line in a shell.
    Completions {
        #[arg(value_parser = PossibleValuesParser::new(["bash", "zsh", "fish"]).try_map(|name: String| name.parse::<Shell>()))]
        shell: Shell,
    },
    /// A request of protocol 1 on standard input, read even from a terminal.
    #[command(name = "-")]
    Request,
}

impl Verb {
    /// The command's argument, empty for `graph`, and its options.
    fn parts(&self) -> (&str, &Options) {
        match self {
            Verb::Graph(options) => ("", options),
            Verb::Trace(given) | Verb::Uses(given) | Verb::Outline(given) => (&given.argument, &given.options),
            Verb::Completions { .. } | Verb::Request => unreachable!("main prints completions and reads a request"),
        }
    }
}

/// A command to run: its verb, as the command line gives it, then its dialect and its
/// defaults, as its options give them.
pub struct Command {
    verb: Verb,
    dialect: Dialect,
    defaults: Defaults,
}

impl Command {
    /// The command that `verb` gives: `--dialect`, a dialect of the build; `--database` and
    /// `--schema`, the defaults, a database without a schema taking the dialect's usual one.
    /// Refused for a default that is not one identifier.
    pub fn read(verb: Verb) -> Result<Command, String> {
        let (_, options) = verb.parts();
        let dialect = options.dialect;
        let defaults = Defaults::given(options.database.clone(), options.schema.clone(), dialect);
        defaults.read(dialect)?;
        Ok(Command { verb, dialect, defaults })
    }

    /// What the command prints, or why it cannot run: a path that does not read, or an
    /// argument that names no column or write of the scripts. Each path is read in the order
    /// given, a directory's files ending `.sql`, in any case, sorted by path, each file
    /// alone and in parallel, up to the first whose bytes do not read, into the graph of
    /// their writes and the catalog of their declarations; then `graph` prints the graph,
    /// `trace` and `uses` the walk from the argument's column, upstream or downstream, over the
    /// lineage of the writes, and `outline` the argument's write in brief.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect.name(), files = Empty, writes = Empty))]
    pub fn run(&self) -> Result<String, String> {
        let (argument, options) = self.verb.parts();
        let unread = |path: &PathBuf, error: std::io::Error| format!("{} does not read: {error}", path.display());
        let mut scripts = Vec::new();
        for given in &options.paths {
            // Each path to read, with whether it is a directory: a link to one found under a
            // directory is not, so that a cyclic link ends.
            let (mut pending, mut files) = (vec![(given.clone(), given.is_dir())], Vec::new());
            while let Some((path, directory)) = pending.pop() {
                if directory {
                    let entries = std::fs::read_dir(&path).map_err(|error| unread(&path, error))?;
                    let entries =
                        entries.map(|entry| entry.and_then(|entry| Ok((entry.path(), entry.file_type()?.is_dir()))));
                    pending.extend(entries.collect::<std::io::Result<Vec<_>>>().map_err(|error| unread(&path, error))?);
                } else if path == *given
                    || path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("sql"))
                {
                    files.push(path);
                }
            }
            files.sort();
            // The bytes of each file, on this thread, up to the first that does not read, which
            // is reported once those before it are read, as they would panic first.
            let mut read = Vec::new();
            let failed = files.into_iter().find_map(|file| match std::fs::read(&file) {
                Ok(bytes) => {
                    read.push((file.display().to_string(), bytes));
                    None
                }
                Err(error) => Some(unread(&file, error)),
            });
            let (dialect, steps) = (self.dialect, matches!(self.verb, Verb::Outline(_)));
            scripts.extend(in_parallel(&read, |(path, bytes)| {
                Script::read(path, bytes, dialect, self.defaults.clone(), steps)
            }));
            if let Some(reason) = failed {
                return Err(reason);
            }
        }
        tracing::Span::current().record("files", scripts.len());
        let (graph, catalog) = Graph::of(scripts);
        tracing::Span::current().record("writes", graph.writes.len());
        match self.verb {
            Verb::Graph(_) => Ok(graph.printed(options.json)),
            Verb::Outline(_) => self.outline(&graph, catalog, argument),
            Verb::Trace(_) | Verb::Uses(_) => self.walked(&graph, catalog, argument),
            Verb::Completions { .. } | Verb::Request => unreachable!("main prints completions and reads a request"),
        }
    }

    /// What `trace` or `uses` prints: the walk from `argument`, as [`Start::read`] reads it,
    /// upstream for `trace`, over the lineage of the writes of `graph` that it needs against
    /// `catalog`, with paths for a walk from a step. It needs the writes that fill the
    /// column's relation, or the step's write, and, for `uses`, those that read the
    /// column's relation or the step's target, with every write that depends on one of
    /// them, transitively; and every write that one of all these depends on, transitively.
    pub fn walked(&self, graph: &Graph, catalog: Catalog, argument: &str) -> Result<String, String> {
        let from = Start::read(argument, &graph.writes, self.dialect, &self.defaults)?;
        let upstream = matches!(self.verb, Verb::Trace(_));
        let (step, relation) = match &from {
            Start::Column(end) => (None, &end.relation),
            Start::Step(write, ..) => {
                let known = graph.writes.iter().find(|known| known.id == *write).expect("a write's id");
                (Some(write), &known.target)
            }
        };
        let given = (0..graph.writes.len()).filter(|&at| {
            let write = &graph.writes[at];
            step.map_or(write.target == *relation, |id| write.id == *id) || !upstream && write.reads.contains(relation)
        });
        // Closed upstream, as a lineage needs; a set that `trace` gives already is.
        let needed = Graph::transitive(&graph.writes, Graph::transitive(&graph.writes, given, upstream), true);
        let lineage = Lineage::of(graph, &needed, catalog, self.dialect, matches!(from, Start::Step(..)));
        Ok(lineage.walk(&from, upstream)?.printed(self.verb.parts().1.json))
    }

    /// The write of `graph` whose id is `argument`, in brief, answered with every write that it
    /// depends on, transitively, against `catalog`: as JSON, or one field per line, then its
    /// answer as it displays, each step at its place in the file, then the words and the place of each of its clauses. Why not:
    /// no script has that write.
    pub fn outline(&self, graph: &Graph, catalog: Catalog, argument: &str) -> Result<String, String> {
        let at = graph.writes.iter().position(|write| write.id == argument);
        let at = at.ok_or_else(|| format!("no script has the write {argument}"))?;
        let needed = Graph::transitive(&graph.writes, [at], true);
        let mut lineage = Lineage::of(graph, &needed, catalog, self.dialect, true);
        let (write, mut answer) =
            (&graph.writes[at], lineage.answers.swap_remove(needed.binary_search(&at).expect("needed")));
        // Each step at its place in the script's file.
        for step in &mut answer.steps {
            step.place = write.steps.iter().find_map(|(at, place)| (Some(*at) == step.at).then_some(place.clone()));
        }
        let mode = if write.replaces { "replace" } else { "contribute" };
        if self.verb.parts().1.json {
            let clauses =
                write.clauses.iter().map(|(words, place)| json!({"keyword": words, "place": place.to_string()}));
            let clauses: Vec<_> = clauses.collect();
            let (id, target, place) = (&write.id, &write.target, write.place.to_string());
            return Ok(json!({
                "id": id, "target": target, "mode": mode, "place": place, "clauses": clauses, "answer": answer,
            })
            .to_string());
        }
        let fields = [
            format!("id: {}", write.id),
            format!("target: {}", write.target),
            format!("mode: {mode}"),
            format!("place: {}", write.place),
            answer.to_string(),
        ];
        let clauses = write.clauses.iter().map(|(words, place)| format!("clause: {words} {place}"));
        Ok(fields.into_iter().chain(clauses).collect::<Vec<_>>().join("\n"))
    }
}
