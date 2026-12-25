// SPDX-License-Identifier: EUPL-1.2
//! The commands, as the command line names them, and what they print.

use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::error::ErrorKind;
use clap::{ArgAction, Args, CommandFactory, Parser, Subcommand};
use clap_complete::Shell;
use serde_json::{Value, json};
use tracing::field::Empty;

use crate::catalog::Catalog;
use crate::dialect::{Defaults, Dialect};
use crate::engine::known::Known;
use crate::format::{Format, Printed};
use crate::shared::name::{Name, RelationName};
use crate::shared::parallel::in_parallel;
use crate::shared::text::{listing, spelled};
use crate::syncs::column_is_followed::{Gathered, Start};
use crate::syncs::script_is_read::graph_and_catalog;
use crate::syncs::write_is_answered::Answered;
use crate::walk::Followed;
use crate::write::{Clause, Finding, Graph, Location, Mode, Position, Script, Scripted, Write};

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

impl Cli {
    /// The command line that the program is given. A usage error, a request read from a terminal
    /// unasked among them, help and the version are clap's to print, and end the process.
    pub fn given() -> Cli {
        let cli = Cli::parse();
        if !cli.describe && cli.verb.is_none() && std::io::stdin().is_terminal() {
            let reason = "standard input is a terminal: give a request on it, `-` to read one from it, or a command";
            Cli::command().error(ErrorKind::MissingSubcommand, reason).exit()
        }
        cli
    }

    /// The log asked for: by `-v` when given, else by the first variable set, else none.
    pub fn log(&self) -> String {
        let level = [None, Some("info"), Some("debug"), Some("trace")][usize::from(self.verbose.min(3))];
        let variable = |name| std::env::var(name).ok();
        let asked = level.map(String::from).or_else(|| variable("STATIC_SQL_LINEAGE_LOG"));
        asked.or_else(|| variable("RUST_LOG")).unwrap_or_else(|| "off".to_string())
    }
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
    /// Print as text, json, jsonl (JSON Lines), csv, mermaid or dot; outline prints text or json.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// As --format json.
    #[arg(long, conflicts_with = "format")]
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

/// The end of a command's help: its examples, each a question and, on the next line, the
/// command that answers it, both indented, run from the root of a clone of the repository.
macro_rules! examples {
    ($($line:literal),+) => {
        concat!("Examples, from the root of a clone of the repository:", $("\n  ", $line),+)
    };
}

/// What follows `static-sql-lineage`: a command, with its argument, its options and its
/// paths; `completions` and its shell; or `-`.
#[derive(Subcommand)]
pub enum Verb {
    /// The writes of the scripts, in the order to migrate them in.
    #[command(after_help = examples!(
        "In what order should the statements run, so that each comes after what it reads?",
        "$ static-sql-lineage graph --dialect duckdb examples/tpch",
        "The same of a T-SQL estate, as JSON for a program:",
        "$ static-sql-lineage graph --dialect tsql --json examples/legacy-estate",
        "What does the tool refuse, and what does it miss? `lineage` gives every refusal:",
        "$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql"
    ))]
    Graph(Options),
    /// A column's edges upstream, through the writes that fill its relation.
    #[command(after_help = examples!(
        "Where does `revenue` in `order_revenue` come from?",
        "$ static-sql-lineage trace --dialect duckdb order_revenue.revenue examples/tpch",
        "Where does `AverageOrder` in the T-SQL view `dbo.vRegionReport` come from?",
        "$ static-sql-lineage trace --dialect tsql dbo.vRegionReport.AverageOrder examples/legacy-estate"
    ))]
    Trace(Argument),
    /// A column's edges downstream, through the writes that read it.
    #[command(after_help = examples!(
        "What would a change to `l_discount` in `lineitem` reach?",
        "$ static-sql-lineage uses --dialect duckdb lineitem.l_discount examples/tpch",
        "What would a change to `Amount` in the T-SQL table `dbo.Sales` reach?",
        "$ static-sql-lineage uses --dialect tsql dbo.Sales.Amount examples/legacy-estate"
    ))]
    Uses(Argument),
    /// One write in brief, by its id as `graph` prints it.
    #[command(mut_args(|arg| if arg.get_id() == "argument" { arg.value_name("ID") } else { arg }))]
    #[command(after_help = examples!(
        "What does `region_report` do, in brief?",
        "$ static-sql-lineage outline --dialect duckdb examples/tpch/reports.sql:8:1 examples/tpch",
        "The same, as JSON for a program:",
        "$ static-sql-lineage outline --dialect duckdb --json examples/tpch/reports.sql:8:1 examples/tpch"
    ))]
    Outline(Argument),
    /// Every write's edges, as one lineage, with every gap and every refusal of the scripts.
    #[command(after_help = examples!(
        "What does the tool refuse, and what does it miss, in `reports.sql` read alone?",
        "$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql",
        "Every edge of a T-SQL estate, as CSV for a spreadsheet:",
        "$ static-sql-lineage lineage --dialect tsql --format csv examples/legacy-estate"
    ))]
    Lineage {
        /// Exit with status 1 when it lists a refusal: an answer's refusal or a script's refused
        /// statement.
        #[arg(long)]
        fail_on_refusal: bool,
        #[command(flatten)]
        options: Options,
    },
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
    /// The command's argument, empty for `graph` and `lineage`, and its options.
    fn parts(&self) -> (&str, &Options) {
        match self {
            Verb::Graph(options) | Verb::Lineage { options, .. } => ("", options),
            Verb::Trace(given) | Verb::Uses(given) | Verb::Outline(given) => (&given.argument, &given.options),
            Verb::Completions { .. } | Verb::Request => unreachable!("main prints completions and reads a request"),
        }
    }
}

/// A command to run: its verb, as the command line gives it, then its dialect, its
/// defaults and its format, as its options give them.
pub struct Command {
    verb: Verb,
    dialect: Dialect,
    defaults: Vec<Name>,
    format: Format,
}

impl Command {
    /// The command that `verb` gives: `--dialect`, a dialect of the build; `--database` and
    /// `--schema`, the defaults, a database without a schema taking the dialect's usual one.
    /// `--format`, or JSON for `--json`. Refused for a default that is not one identifier,
    /// and for `outline` in any format but text and JSON.
    pub fn read(verb: Verb) -> Result<Command, String> {
        let (_, options) = verb.parts();
        let dialect = options.dialect;
        let format = if options.json { Format::Json } else { options.format };
        if matches!(verb, Verb::Outline(_)) && !matches!(format, Format::Text | Format::Json) {
            return Err("outline prints text or json".to_string());
        }
        let defaults = Defaults::given(options.database.clone(), options.schema.clone(), dialect).read(dialect)?;
        Ok(Command { verb, dialect, defaults, format })
    }

    /// What the command prints and its status, or why it cannot run: a path that does not
    /// read, or an argument that names no column or write of the scripts. The scripts that
    /// [`Command::scripts`] reads give the
    /// graph of their writes and the catalog of their declarations; then `graph` prints the
    /// graph as [`Command::graph`] spells it, `lineage` the whole lineage of every write, its
    /// status 1 where `--fail-on-refusal` holds and it lists a refusal, `trace` and `uses` the walk
    /// from the argument's column, upstream or downstream, over the lineage of the writes, and
    /// `outline` the argument's write in brief.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect.name(), files = Empty, writes = Empty))]
    pub fn run(&self) -> Result<(String, ExitCode), String> {
        let (argument, _) = self.verb.parts();
        let scripts = self.scripts()?;
        tracing::Span::current().record("files", scripts.len());
        let (graph, catalog) = graph_and_catalog(scripts);
        tracing::Span::current().record("writes", graph.writes.len());
        match self.verb {
            Verb::Graph(_) => Ok((self.graph(graph, catalog), ExitCode::SUCCESS)),
            Verb::Lineage { fail_on_refusal, .. } => {
                let gathered = Gathered::of(&graph, 0..graph.writes.len(), catalog, &self.dialect, false);
                let lineage = gathered.lineage();
                let whole = Followed { from: Value::Null, walk: lineage.whole(), skipped: &graph.skipped };
                let refused = fail_on_refusal && whole.refused();
                Ok((whole.printed(self.format), ExitCode::from(u8::from(refused))))
            }
            Verb::Outline(_) => self.outline(&graph, catalog, argument),
            Verb::Trace(_) | Verb::Uses(_) => self.walked(&graph, catalog, argument),
            Verb::Completions { .. } | Verb::Request => unreachable!("main prints completions and reads a request"),
        }
    }

    /// The scripts of the command's paths, read in the order given, the files of each in the order
    /// of [`Command::files`], each file alone and in parallel; or why the first whose bytes do not
    /// read does not.
    pub fn scripts(&self) -> Result<Vec<Script<'_>>, String> {
        let mut scripts = Vec::new();
        for given in &self.verb.parts().1.paths {
            // The bytes of each file, on this thread, up to the first that does not read, which
            // is reported once those before it are read, as they would panic first.
            let mut read = Vec::new();
            let failed = Command::files(given)?.into_iter().find_map(|file| match std::fs::read(&file) {
                Ok(bytes) => {
                    read.push((file.display().to_string(), bytes));
                    None
                }
                Err(error) => Some(Command::unread(&file, &error)),
            });
            let script = |path: &str, bytes: &[u8]| Script::read(path, bytes, &self.dialect, self.defaults.clone());
            scripts.extend(in_parallel(&read, |(path, bytes)| script(path, bytes)));
            if let Some(reason) = failed {
                return Err(reason);
            }
        }
        Ok(scripts)
    }

    /// The files that the path `given` names: itself, or, for a directory, those ending `.sql`, in
    /// any case, that it holds at any level, sorted by path. Why not: a directory that does not
    /// read.
    pub fn files(given: &Path) -> Result<Vec<PathBuf>, String> {
        let (mut pending, mut files) = (vec![(given.to_path_buf(), given.is_dir())], Vec::new());
        while let Some((path, directory)) = pending.pop() {
            if directory {
                pending.extend(Command::entries(&path).map_err(|error| Command::unread(&path, &error))?);
            } else if path == *given || path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("sql"))
            {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    /// The paths that the directory at `path` holds, each with whether it is a directory: a link to
    /// one is not, so that a cyclic link ends.
    pub fn entries(path: &Path) -> std::io::Result<Vec<(PathBuf, bool)>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            entries.push((entry.path(), entry.file_type()?.is_dir()));
        }
        Ok(entries)
    }

    /// Why the command cannot run where `path` does not read.
    fn unread(path: &Path, error: &std::io::Error) -> String {
        format!("{} does not read: {error}", path.display())
    }

    /// What `graph` prints: `graph` in the command's format, each relation that a write reads
    /// spelled as its last replace write spells it; else, or for the target that a replace write
    /// reads, as its last declaration in `catalog` does; else as the write names it. A graph knows
    /// no columns, so a replace write counts whatever its answer would be.
    pub fn graph(&self, mut graph: Graph, catalog: Catalog) -> String {
        let writes: Vec<&Write> = graph.writes.iter().map(|scripted| &scripted.write).collect();
        let last = |(relation, all): (&RelationName, Vec<usize>)| {
            (relation.clone(), writes[all[all.len() - 1]].target.clone())
        };
        let defined: HashMap<_, _> = Graph::replacing(&writes).into_iter().map(last).collect();
        for Scripted { write, .. } in &mut graph.writes {
            for read in &mut write.reads {
                let defined = defined.get(read).filter(|_| write.mode == Mode::Contribute || *read != write.target);
                if let Some(known) = defined.or(catalog.named(read).map(|(known, _)| known)) {
                    *read = known.clone();
                }
            }
        }
        graph.printed(self.format)
    }

    /// What `trace` or `uses` prints: the walk from `argument`, as [`Start::read`] reads it,
    /// upstream for `trace`, over the lineage of the writes of `graph` that it needs against
    /// `catalog`, with paths for a walk from a step. It starts from the writes that fill the
    /// column's relation, or the step's write's target, and, for `uses`, those that read it
    /// and every write that reads what one of them fills, transitively.
    pub fn walked(&self, graph: &Graph, catalog: Catalog, argument: &str) -> Result<(String, ExitCode), String> {
        let from = Start::read(argument, &graph.writes, &self.dialect, &self.defaults)?;
        let upstream = matches!(self.verb, Verb::Trace(_));
        let relation = match &from {
            Start::Column(end) => &end.relation,
            Start::Step { target, .. } => target,
        };
        let started = (0..graph.writes.len()).filter(|&at| {
            let write = &graph.writes[at].write;
            write.target == *relation || !upstream && write.reads.contains(relation)
        });
        let from_writes = if upstream { started.collect() } else { Graph::transitive(&graph.writes, started, false) };
        let gathered = Gathered::of(graph, from_writes, catalog, &self.dialect, matches!(from, Start::Step { .. }));
        let lineage = gathered.lineage();
        let origin = gathered.origin(&from, &lineage)?;
        let walk = lineage.walk(&origin, upstream);
        let followed = Followed { from: json!(from), walk, skipped: &graph.skipped };
        Ok((followed.printed(self.format), ExitCode::SUCCESS))
    }

    /// The write of `graph` whose id is `argument`, in brief, answered with every write that
    /// it depends on, transitively, against `catalog`: as JSON, or one field per line, then
    /// its answer as it displays, each step at its place in the file, then where each output
    /// column's expression starts and ends, then the words and the place of each of its
    /// clauses, with where it ends and what it reads where the answer lists it, as
    /// [`Command::in_file`] places them. Why not: [`Command::no_write`].
    pub fn outline(&self, graph: &Graph, catalog: Catalog, argument: &str) -> Result<(String, ExitCode), String> {
        let Some(at) = graph.writes.iter().position(|scripted| scripted.write.id == argument) else {
            return Err(Command::no_write(graph, argument));
        };
        let gathered = Gathered::of(graph, [at], catalog, &self.dialect, true);
        let Scripted { write, position } = &graph.writes[at];
        let answer = gathered.answers.into_iter().find(|answer| answer.write == write.id).expect("its write's answer");
        let (answer, clauses) = Command::in_file(position, answer, Location::of(&write.sql, &self.dialect));
        let place = position.start();
        let mode = spelled(&write.mode);
        if self.format == Format::Json {
            let clauses = clauses.iter().map(|clause| json!({"keyword": clause.keyword, "place": clause.place}));
            let clauses: Vec<_> = clauses.collect();
            let (id, target) = (&write.id, &write.target);
            let value = json!({
                "id": id, "target": target, "mode": mode, "place": place, "clauses": clauses, "answer": answer,
            });
            return Ok((value.to_string(), ExitCode::SUCCESS));
        }
        let fields = [
            format!("id: {}", write.id),
            format!("target: {}", write.target),
            format!("mode: {mode}"),
            format!("place: {place}"),
            answer.to_string(),
        ];
        let expressions = answer.expressions.iter().flatten().zip(answer.answer.columns.iter().flatten());
        let expressions = expressions.map(|((place, end), column)| format!("expression: {column} {place} to {end}"));
        let clauses = clauses.iter().map(|clause| {
            let mut listed = answer.clauses.iter().zip(&answer.answer.clauses);
            let listed = listed.find(|(listed, _)| listed.place == clause.place);
            let reads = listed.map(|(listed, read)| format!(" to {} reads {}", listed.end, listing(&read.reads)));
            format!("clause: {} {}{}", clause.keyword, clause.place, reads.unwrap_or_default())
        });
        let lines = fields.into_iter().chain(expressions).chain(clauses);
        Ok((lines.collect::<Vec<_>>().join("\n"), ExitCode::SUCCESS))
    }

    /// `answer`, to the write that stands at `position` in its file, and the clauses of `location`,
    /// its location part, with the place in that file of each of their places: the steps', the
    /// clauses' and the expressions'.
    pub fn in_file(position: &Position, mut answer: Answered, mut location: Location) -> (Answered, Vec<Clause>) {
        let steps = answer.steps.iter_mut().filter_map(|step| step.place.as_mut());
        let clauses = location.clauses.iter_mut().chain(&mut answer.clauses);
        let clauses = clauses.flat_map(|clause| [&mut clause.place, &mut clause.end]);
        let expressions = answer.expressions.iter_mut().flatten().flat_map(|(place, end)| [place, end]);
        steps.chain(clauses).chain(expressions).for_each(|place| *place = position.at(place.offset));
        (answer, location.clauses)
    }

    /// Why no write of `graph` has the id `argument`: the statement at that place is refused,
    /// a write or a declaration, as its finding prints; else no script has that write.
    pub fn no_write(graph: &Graph, argument: &str) -> String {
        let refused = graph
            .findings
            .iter()
            .find(|finding| matches!(finding, Finding::Refused { place, .. } if place == argument));
        refused.map_or(format!("no script has the write {argument}"), ToString::to_string)
    }
}
