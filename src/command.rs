// SPDX-License-Identifier: EUPL-1.2
//! The commands, as the command line names them, and what they print.

use std::collections::HashMap;
use std::io::IsTerminal;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand};
use tracing::field::Empty;

use crate::catalog::Catalog;
use crate::dialect::{Defaults, Dialect};
use crate::engine::known::Known;
use crate::format::{Format, LIMIT, Printed, advice};
use crate::names::Names;
use crate::order::Ordered;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::parallel::in_parallel;
use crate::shared::text::unrepeated;
use crate::syncs::column_is_followed::{Gathered, Start};
use crate::syncs::script_is_read::graph_and_catalog;
use crate::unused::Idle;
use crate::walk::Followed;
use crate::write::{Graph, Mode, Script, Scripted, Write};

/// The end of the program's help: an example, with what its answer says; the lines that hide something;
/// how to ask of a dbt project; and what no argument means.
const AFTER: &str = r#"How to read an answer. With this in shop.sql:
  create table raw.orders (id int, amount int, tax int, status text);
  create view orders as select id, amount, tax as vat, status from raw.orders;
  create view paid as select id, amount + vat as total from orders where status = 'paid';
`static-sql-lineage trace --dialect duckdb paid.total shop.sql` prints:
  paid.total, filled by shop.sql:3:1
  1 paid <- orders: derive total from amount, vat
  2 orders <- raw.orders: copy amount, tax as vat
  rows of paid by orders: status
  behind these rows alone, 1 more edges (--all)
  skipped: 0
1 and 2: how many columns away the value is, from `paid`. `derive`: computed from these columns; `copy`: taken as it is. `rows of ... by`: these columns decide which rows there are, in a join, a filter, a grouping or an order, and give no value. `skipped`: how many statements are not read, being no query that fills a table, such as a procedure or an `INSERT` of values.
An edge is one column that reaches another. `behind these rows alone`: more edges, which lead only to what decides rows. `further on`: more edges, past `--depth`. `+3 more (--all)`: what the text leaves out.

What may hide an edge is told, and without such a line nothing is missing:
  gap: unknown_relation x in y      y reads x, whose columns nobody gives: add `create table x (<column> <type>, ...);`
  gap: wildcard x in y              y takes the `*` of such an x
  gap: unresolved_reference in y    a name in y is no known column, or may be one of several
  gap: unattributed_use in y        a filter, a join or another use in y is not followed
  gap: analysis_failed in y         y holds a form that the tool does not read
  refused, not_read                 a statement that is not read, and why
  skipped, other than 0             statements that fill nothing that the tool can tell, any of which may
  replaced_twice: x by y, z         two statements define x: which one stands, the scripts do not say

A dbt project: `dbt compile` writes queries, which do not say which relation they fill. Its manifest does, and the catalog of `dbt docs generate` gives the columns of the sources, the seeds and the models that read themselves. With jq:
  $ jq -r '.nodes[] | select(.resource_type == "model" and .relation_name and .compiled_code) | "create view \(.relation_name) as\n\(.compiled_code)\n;"' target/manifest.json > models.sql
  $ jq -r --slurpfile manifest target/manifest.json '($manifest[0] | .nodes + .sources) as $known | [.nodes + .sources | to_entries[] | select($known[.key].relation_name) | "create table \($known[.key].relation_name) (\([.value.columns[] | "\"\(.name)\" int"] | join(", ")));"] | unique[]' target/catalog.json > columns.sql
  $ static-sql-lineage graph --dialect postgresql models.sql columns.sql
Databricks quotes a column with backticks, where the second command writes `"`. dbt copies an ephemeral model into each model that reads it, as a step named `__dbt__cte__<model>`.

With no argument, a request in JSON on standard input, as `docs/reference/protocol.md` of the repository says."#;

/// The command line: a command or, without one, a request on standard input.
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
#[command(after_help = AFTER)]
pub struct Cli {
    /// Log on standard error what is read and answered, and the time that it takes.
    #[arg(short, global = true)]
    pub verbose: bool,
    #[command(subcommand)]
    pub verb: Option<Verb>,
}

impl Cli {
    /// The command line that the program is given. A usage error, a request read from a terminal
    /// unasked among them, help and the version are clap's to print, and end the process.
    pub fn given() -> Cli {
        let cli = Cli::parse();
        if cli.verb.is_none() && std::io::stdin().is_terminal() {
            let reason = "standard input is a terminal: give a request on it, `-` to read one from it, or a command";
            Cli::command().error(ErrorKind::MissingSubcommand, reason).exit()
        }
        cli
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
    /// Print everything: without it, a text holds 4,000 characters at most, and counts what it leaves
    /// out.
    #[arg(long)]
    all: bool,
    /// Print JSON, for a program, whole.
    #[arg(long)]
    json: bool,
    /// Print a drawing, in Mermaid, whole.
    #[arg(long, conflicts_with = "json")]
    mermaid: bool,
    /// A file, or a directory whose files ending `.sql` are read, sorted by path; a link in it to another
    /// directory is not followed.
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

/// Which writes `graph` gives; then its options and its paths.
#[derive(Args)]
pub struct Kept {
    /// Only the writes to run again once this relation changes: those that fill it, those that read what
    /// they fill, those that add to a relation that one of them replaces, and so on.
    #[arg(long, value_name = "RELATION")]
    after: Option<String>,
    /// Only the writes that this relation needs: those that fill it, those that fill what they read, and
    /// so on.
    #[arg(long, value_name = "RELATION", conflicts_with = "after")]
    before: Option<String>,
    #[command(flatten)]
    options: Options,
}

impl Kept {
    /// The relation that the graph is cut to, as it is given, and whether to what it needs; none for the
    /// whole graph.
    pub fn from(&self) -> Option<(&str, bool)> {
        let after = self.after.as_deref().map(|after| (after, false));
        after.or(self.before.as_deref().map(|before| (before, true)))
    }
}

/// What a walk is from, and how far it goes; then a command's options and its paths.
#[derive(Args)]
pub struct Argument {
    /// `<relation>.<column>`; `<relation>`, for all its columns; or `<relation>/<step>.<column>`, for a
    /// column of a CTE or of a derived table of the write that fills it. A relation's last part is
    /// enough, where no other relation has the same.
    #[arg(value_name = "START")]
    argument: String,
    /// Stop after this many edges, 1 at least, and count those further on; without it, a walk from a
    /// whole relation stops after 1, and any other goes to the end.
    #[arg(long, value_parser = |text: &str| text.parse::<NonZeroUsize>().map_err(|_| "a number, 1 at least"))]
    depth: Option<NonZeroUsize>,
    #[command(flatten)]
    options: Options,
}

/// The end of a command's help: its examples, each a question and, on the next line, the command that
/// answers it, both indented, on the script that the program's help gives; and where the rest is told.
macro_rules! examples {
    ($($line:literal),+) => {
        concat!(
            "Examples, on the shop.sql of `static-sql-lineage --help`, which says how to read an answer, and how to \
             ask of a dbt project:",
            $("\n  ", $line),+
        )
    };
}

/// What follows `static-sql-lineage`: a command, with its argument, its options and its
/// paths; or `-`.
#[derive(Subcommand)]
pub enum Verb {
    /// The statements that fill a relation, each with the relations that it reads, in the order to run
    /// them in; for a large project, its relations by layer, each layer reading those before it.
    #[command(after_help = examples!(
        "In what order should the statements run, so that each comes after what it reads?",
        "$ static-sql-lineage graph --dialect duckdb shop.sql",
        "Which of them should run again once `orders` changes?",
        "$ static-sql-lineage graph --dialect duckdb --after orders shop.sql"
    ))]
    Graph(Kept),
    /// Where a column, or a whole relation, comes from.
    #[command(after_help = examples!(
        "Where does `total` in `paid` come from?",
        "$ static-sql-lineage trace --dialect duckdb paid.total shop.sql",
        "What is each column of `paid` made of?",
        "$ static-sql-lineage trace --dialect duckdb paid shop.sql"
    ))]
    Trace(Argument),
    /// What a column, or a whole relation, reaches, and which statements fail without it.
    #[command(after_help = examples!(
        "What breaks without `tax` in `raw.orders`, and what does a change to it reach?",
        "$ static-sql-lineage uses --dialect duckdb raw.orders.tax shop.sql",
        "Which columns of `orders` does another relation take?",
        "$ static-sql-lineage uses --dialect duckdb orders shop.sql"
    ))]
    Uses(Argument),
    /// What nothing in the scripts uses: the relations that no statement reads, and the columns that lead to
    /// none of these.
    #[command(after_help = examples!(
        "What could go?",
        "$ static-sql-lineage unused --dialect duckdb shop.sql",
        "The same, for a program:",
        "$ static-sql-lineage unused --dialect duckdb --json shop.sql"
    ))]
    Unused(Options),
    /// What fills each relation, in numbers of edges, then everything that may hide an edge in the
    /// scripts; with `--all`, each edge by its columns.
    #[command(after_help = examples!(
        "What does the program not understand?",
        "$ static-sql-lineage lineage --dialect duckdb shop.sql",
        "Every edge, as a drawing:",
        "$ static-sql-lineage lineage --dialect duckdb --mermaid shop.sql"
    ))]
    Lineage(Options),
    /// A request in JSON on standard input, read even from a terminal.
    #[command(name = "-")]
    Request,
}

impl Verb {
    /// The command's options.
    fn options(&self) -> &Options {
        match self {
            Verb::Graph(kept) => &kept.options,
            Verb::Lineage(options) | Verb::Unused(options) => options,
            Verb::Trace(given) | Verb::Uses(given) => &given.options,
            Verb::Request => unreachable!("main reads a request"),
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
    /// JSON for `--json`, a drawing for `--mermaid`, else text. Refused for a default that is not
    /// one identifier.
    pub fn read(verb: Verb) -> Result<Command, String> {
        let options = verb.options();
        let dialect = options.dialect;
        let format = match (options.json, options.mermaid) {
            (true, _) => Format::Json,
            (_, true) => Format::Mermaid,
            _ => Format::Text,
        };
        let defaults = Defaults::given(options.database.clone(), options.schema.clone(), dialect).read(dialect)?;
        Ok(Command { verb, dialect, defaults, format })
    }

    /// What the command prints, or why it cannot run: a path that does not read, or an argument that
    /// names nothing of the scripts. The scripts that [`Command::scripts`] reads give the graph of their
    /// writes and the catalog of their declarations; then `graph` prints the graph as
    /// [`Command::spell`] spells it, or the part of it that its options keep, `lineage` the whole lineage of every
    /// write, and `trace` and `uses` the walk from the argument, upstream or downstream, over the lineage of the writes.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect.name(), files = Empty, writes = Empty))]
    pub fn run(&self) -> Result<String, String> {
        let scripts = self.scripts()?;
        tracing::Span::current().record("files", scripts.len());
        let (mut graph, catalog) = graph_and_catalog(scripts);
        tracing::Span::current().record("writes", graph.writes.len());
        if matches!(self.verb, Verb::Graph(_)) {
            Command::spell(&mut graph, &catalog);
        }
        let writes = graph.writes.iter().map(|scripted| &scripted.write);
        let named = writes.flat_map(|write| std::iter::once(&write.target).chain(&write.reads));
        let named: Vec<RelationName> = unrepeated(named.chain(catalog.relations())).cloned().collect();
        let names = Names::of(&named, graph.unread(), &self.dialect);
        match &self.verb {
            Verb::Graph(kept) => self.kept(graph, &names, kept),
            Verb::Lineage(_) | Verb::Unused(_) => Ok(self.whole(&graph, &names, catalog)),
            Verb::Trace(given) | Verb::Uses(given) => self.walked(&graph, &names, catalog, given),
            Verb::Request => unreachable!("main reads a request"),
        }
    }

    /// What `lineage` prints, the whole lineage of the writes of `graph`, or, for `unused`, what nothing in it
    /// uses, against `catalog`.
    pub fn whole(&self, graph: &Graph, names: &Names, catalog: Catalog) -> String {
        let gathered = Gathered::of(graph, 0..graph.writes.len(), catalog, &self.dialect, false);
        let (lineage, gathered) = (gathered.lineage(), &gathered);
        let (walk, all) = (lineage.whole(), self.tells_all());
        let whole = Followed { from: None, upstream: true, depth: None, all, walk, gathered, graph, names };
        let columns = |relation| End::of_columns(relation, gathered.columns(relation));
        match self.verb {
            Verb::Unused(_) => self.printed(&Idle { unused: lineage.unused(columns), whole }),
            _ => self.printed(&whole),
        }
    }

    /// What `graph` prints: `graph`, cut as `kept` says, if at all; or why it is not, for a relation that no
    /// script names.
    pub fn kept(&self, mut graph: Graph, names: &Names, kept: &Kept) -> Result<String, String> {
        let mut cut = None;
        if let Some((text, upstream)) = kept.from() {
            let relation = names.named(text, &self.defaults)?;
            let unnamed = || format!("no script names the relation {text}{}", names.meant(text));
            let (relation, _) = cut.insert((relation.ok_or_else(unnamed)?, upstream));
            graph.keep(relation, upstream);
        }
        let cut = cut.as_ref().map(|(relation, upstream)| (relation, *upstream));
        Ok(self.printed(&Ordered { graph: &graph, cut, all: self.tells_all(), names }))
    }

    /// What `found` prints in the command's format, its text whole with `--all`.
    fn printed(&self, found: &impl Printed) -> String {
        found.printed(self.format, (!self.tells_all()).then_some(LIMIT))
    }

    /// Whether what the command prints leaves out nothing, as with `--all`; so does a drawing.
    fn tells_all(&self) -> bool {
        self.verb.options().all || self.format == Format::Mermaid
    }

    /// The scripts of the command's paths, read in the order given, the files of each in the order
    /// of [`Command::files`], each file alone and in parallel; or why the first whose bytes do not
    /// read does not.
    pub fn scripts(&self) -> Result<Vec<Script<'_>>, String> {
        let mut scripts = Vec::new();
        for given in &self.verb.options().paths {
            // The bytes of each file, on this thread, up to the first that does not read, which
            // is reported once those before it are read, as they would panic first.
            let mut read = Vec::new();
            let failed = Command::files(given)?.into_iter().find_map(|file| match std::fs::read(&file) {
                Ok(bytes) => {
                    // With `/` on Windows too, so that the same files give the same answer.
                    read.push((file.display().to_string().replace(std::path::MAIN_SEPARATOR, "/"), bytes));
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

    /// Why the command cannot run where `path` cannot be read.
    fn unread(path: &Path, error: &std::io::Error) -> String {
        format!("cannot read {}: {error}", path.display())
    }

    /// Spells each relation that a write of `graph` reads as its last replace write spells it; else, or
    /// for the target that a replace write reads, as its last declaration in `catalog` does; else
    /// leaves it as the write names it. A graph knows no columns, so a replace write counts whatever
    /// its answer would be.
    pub fn spell(graph: &mut Graph, catalog: &Catalog) {
        let writes: Vec<&Write> = graph.writes.iter().map(|scripted| &scripted.write).collect();
        let last = |(relation, all): (&RelationName, Vec<usize>)| {
            (relation.clone(), writes[all[all.len() - 1]].target.clone())
        };
        let defined: HashMap<_, _> = Graph::replacing(&writes).into_iter().map(last).collect();
        for Scripted { write, .. } in &mut graph.writes {
            for read in &mut write.reads {
                let defined = defined.get(read).filter(|_| write.mode == Mode::Contribute || *read != write.target);
                if let Some(known) = defined.or(catalog.named_by_any(read).map(|(known, _)| known)) {
                    *read = known.clone();
                }
            }
        }
    }

    /// What `trace`, `upstream`, or `uses` prints: the walk from what `given` names, as
    /// [`Start::read`] reads it, over the lineage of the writes of `graph` that it needs against
    /// `catalog`, with steps and paths for a walk from a step or back from a relation. It starts from
    /// the writes that fill the relation that it is from, or the step's write's target, and, for `uses`,
    /// those that read it and every write that reads what one of them fills, transitively. From a whole
    /// relation, it stops after an edge unless told otherwise. An argument that names nothing is told
    /// with what to do of the queries that fill nothing, if any.
    pub fn walked(&self, graph: &Graph, names: &Names, catalog: Catalog, given: &Argument) -> Result<String, String> {
        let upstream = matches!(self.verb, Verb::Trace(_));
        let advised =
            |why| advice(&graph.skipped).map_or_else(|| String::clone(&why), |advice| format!("{why}; {advice}"));
        let from =
            Start::read(&given.argument, &graph.writes, names, &self.dialect, &self.defaults).map_err(advised)?;
        let depth = given.depth.map(NonZeroUsize::get);
        let (relation, depth, full) = match &from {
            Start::Column(end) => (&end.relation, depth, false),
            Start::Relation { relation } => (relation, depth.or(Some(1)), upstream || self.format == Format::Json),
            Start::Step { target, .. } => (*target, depth, true),
        };
        let gathered = Gathered::of(graph, graph.met(relation, upstream), catalog, &self.dialect, full);
        let mut lineage = gathered.lineage();
        let origin = gathered.origin(&from, &mut lineage, names)?;
        let walk = lineage.walk(&origin, upstream, depth);
        let (from, gathered, all) = (Some(&from), &gathered, self.tells_all());
        Ok(self.printed(&Followed { from, upstream, depth, all, walk, gathered, graph, names }))
    }
}
