// SPDX-License-Identifier: EUPL-1.2
//! The commands, as the command line names them, and what they print.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use serde_json::{Value, json};
use tracing::field::Empty;

use crate::answer::{Answer, Clause, spelled};
use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::graph::Graph;
use crate::in_parallel;
use crate::lineage::{Lineage, Start, Walk};
use crate::relation::{Defaults, Name, RelationName, listing};
use crate::script::{Finding, Script, Scripted};
use crate::write::Write;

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

/// How a command prints what it finds: text for a person; JSON, one object; JSON Lines, a
/// line per item; CSV, a record per item; Mermaid and DOT, a drawing of its text.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Text,
    Json,
    Jsonl,
    Csv,
    Mermaid,
    Dot,
}

impl Format {
    /// `value`, a command's JSON object, in this format, JSON Lines and CSV listing its
    /// items: each element of each field that holds a list, and the value of each other
    /// field that is not `null`, the fields in the order of their names, each item named
    /// after its field less a final `s`; JSON Lines, a line per item, `{"<name>": <value>}`;
    /// CSV, by [`Format::comma_separated`] under `pointers`.
    pub fn rendered(self, value: Value, pointers: &[&str]) -> String {
        let fields = value.as_object().into_iter().flatten().filter(|(_, field)| !field.is_null());
        let items = fields.flat_map(|(name, field)| {
            let name = name.strip_suffix('s').unwrap_or(name);
            let elements = field.as_array().map_or(std::slice::from_ref(field), Vec::as_slice);
            elements.iter().map(move |element| (name, element))
        });
        match self {
            Format::Json => value.to_string(),
            Format::Jsonl => {
                items.map(|(name, element)| json!({ name: element }).to_string()).collect::<Vec<_>>().join("\n")
            }
            Format::Csv => Format::comma_separated(items.collect(), pointers),
            Format::Text | Format::Mermaid | Format::Dot => unreachable!("each command prints its own text"),
        }
    }

    /// The items that `Format::rendered` draws from a command's JSON, as CSV: a line of
    /// headings, then a record per item, each cell read by its heading's JSON pointer,
    /// nothing for `null`. Each heading after `item` is its pointer in `pointers` less its
    /// first `/`, every other `/` read as `_`.
    pub fn comma_separated(items: Vec<(&str, &Value)>, pointers: &[&str]) -> String {
        // A cell as RFC 4180 quotes it.
        let quoted = |text: String| {
            if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
        };
        let names = pointers.iter().map(|pointer| pointer[1..].replace('/', "_"));
        let names: Vec<String> = std::iter::once("item".to_string()).chain(names).collect();
        let mut lines = vec![names.join(",")];
        for (name, element) in items {
            let element = if element.is_object() { element.clone() } else { json!({ "value": element }) };
            let cell = |pointer: &str| {
                let found = element.pointer(pointer).filter(|value| !value.is_null());
                found.map_or(String::new(), |value| value.as_str().map_or_else(|| value.to_string(), str::to_string))
            };
            let cells = std::iter::once(name.to_string()).chain(pointers.iter().copied().map(cell));
            lines.push(cells.map(quoted).collect::<Vec<_>>().join(","));
        }
        lines.join("\n")
    }

    /// The marks of this format's drawing, as `docs/protocol.md` gives them; none for a format
    /// that does not draw.
    pub fn marks(self) -> Option<Marks> {
        match self {
            Format::Mermaid => Some(Marks {
                header: &["flowchart LR"],
                footer: &[],
                cluster: r#"subgraph c{id}["{label}"]"#,
                end: "end",
                node: r#"n{id}["{label}"]"#,
                note: r#"m{id}>"{label}"]"#,
                arrows: [
                    r#"n{id} ==>|"{label}"| n{to}"#,
                    r#"n{id} -->|"{label}"| n{to}"#,
                    r#"n{id} -.->|"{label}"| n{to}"#,
                    r#"n{id} -->|"{label}"| n{to}"#,
                ],
                escapes: &[
                    ('"', "#34;"),
                    ('#', "#35;"),
                    ('&', "#38;"),
                    ('<', "#60;"),
                    ('>', "#62;"),
                    ('`', "#96;"),
                    ('\n', "#10;"),
                ],
            }),
            Format::Dot => Some(Marks {
                header: &["digraph lineage {", "rankdir=LR;"],
                footer: &["}"],
                cluster: "subgraph cluster_{id} {\nlabel=\"{label}\";",
                end: "}",
                node: r#"n{id} [label="{label}"];"#,
                note: r#"m{id} [label="{label}", shape=note];"#,
                arrows: [
                    r#"n{id} -> n{to} [label="{label}", style=bold];"#,
                    r#"n{id} -> n{to} [label="{label}", style=solid];"#,
                    r#"n{id} -> n{to} [label="{label}", style=dotted];"#,
                    r#"n{id} -> n{to} [label="{label}"];"#,
                ],
                escapes: &[('"', r#"\""#), ('\\', r"\\")],
            }),
            Format::Text | Format::Json | Format::Jsonl | Format::Csv => None,
        }
    }
}

/// The syntax of one drawing format: the lines of its header and of its footer; a cluster's
/// opening, with `{id}` and `{label}`, and its end; a node and a note, with `{id}` and
/// `{label}`; the arrows of `copy`, `derive` and `rows`, then a plain one, with `{id}`, the
/// parent's, `{to}`, the child's, and `{label}`; and the escapes of a label, each a character
/// and the text written for it.
pub struct Marks {
    header: &'static [&'static str],
    footer: &'static [&'static str],
    cluster: &'static str,
    end: &'static str,
    node: &'static str,
    note: &'static str,
    arrows: [&'static str; 4],
    escapes: &'static [(char, &'static str)],
}

impl Marks {
    /// `label`, each character that has an escape written as its escape, one character at a
    /// time, so that no escape is escaped again.
    pub fn escaped(&self, label: &str) -> String {
        label.chars().fold(String::new(), |mut escaped, character| {
            match self.escapes.iter().find(|(escapable, _)| *escapable == character) {
                Some((_, text)) => escaped.push_str(text),
                None => escaped.push(character),
            }
            escaped
        })
    }
}

/// A drawing of a command's text, as `docs/protocol.md` gives it: its clusters, each a label
/// and its nodes, keyed by their relation; its nodes, each a label, keyed by their relation
/// and column, those of a relation with no column in no cluster; its arrows, each from a node
/// to a node, with its label and the index of its mark among a [`Marks`]'s arrows; its notes.
#[derive(Default)]
pub struct Drawing<'a> {
    clusters: Vec<(String, Vec<usize>)>,
    grouped: HashMap<&'a RelationName, usize>,
    nodes: Vec<String>,
    found: HashMap<(&'a RelationName, Option<&'a Name>), usize>,
    apart: Vec<usize>,
    arrows: Vec<(usize, usize, String, usize)>,
    notes: Vec<String>,
}

impl<'a> Drawing<'a> {
    /// The drawing of `walk`'s text: each edge an arrow from its parent's node to its child's,
    /// labelled with its kind and marked by it, each other line a note.
    pub fn of_walk(walk: &'a Walk<'_>) -> Drawing<'a> {
        let mut drawing = Drawing::default();
        for (at, line) in walk.lines().into_iter().enumerate() {
            match walk.edges.get(at) {
                Some(&(edge, ..)) => {
                    let ends = [&edge.parent, &edge.child].map(|end| (&end.relation, Some(&end.column)));
                    // The arrows of `Marks` are in the order of the kinds.
                    drawing.arrow(ends, spelled(&edge.kind), edge.kind as usize);
                }
                None => drawing.note(line),
            }
        }
        drawing
    }

    /// The drawing of `graph`'s text: each write that reads relations a plain arrow from each
    /// relation that it reads to its target, labelled with its id, each other line a note.
    pub fn of_graph(graph: &'a Graph) -> Drawing<'a> {
        let mut drawing = Drawing::default();
        for (at, line) in graph.lines().into_iter().enumerate() {
            match graph.writes.get(at).map(|scripted| &scripted.write).filter(|write| !write.reads.is_empty()) {
                Some(write) => {
                    // The plain arrow, the last of `Marks`'s.
                    for read in &write.reads {
                        drawing.arrow([(read, None), (&write.target, None)], write.id.clone(), 3);
                    }
                }
                None => drawing.note(line),
            }
        }
        drawing
    }

    /// The index of the node of a relation's column, or of a relation, added at its first
    /// appearance and labelled as then met: a column's in its relation's cluster, which its
    /// relation's first column adds, labelled as then met; a relation's in no cluster.
    pub fn node(&mut self, (relation, column): (&'a RelationName, Option<&'a Name>)) -> usize {
        let at = *self.found.entry((relation, column)).or_insert(self.nodes.len());
        if at < self.nodes.len() {
            return at;
        }
        let Some(column) = column else {
            self.nodes.push(relation.to_string());
            self.apart.push(at);
            return at;
        };
        let cluster = *self.grouped.entry(relation).or_insert(self.clusters.len());
        if cluster == self.clusters.len() {
            self.clusters.push((relation.to_string(), Vec::new()));
        }
        self.nodes.push(column.to_string());
        self.clusters[cluster].1.push(at);
        at
    }

    /// Adds an arrow between `ends`, from the node of the parent to that of the child, added in
    /// that order, with `label` and `mark`, the index of its mark among a [`Marks`]'s arrows.
    pub fn arrow(&mut self, ends: [(&'a RelationName, Option<&'a Name>); 2], label: String, mark: usize) {
        let [from, to] = ends.map(|end| self.node(end));
        self.arrows.push((from, to, label, mark));
    }

    /// Adds a note that holds `line`.
    pub fn note(&mut self, line: String) {
        self.notes.push(line);
    }

    /// The drawing spelt with `marks`, as `docs/protocol.md` orders it: the header; each
    /// cluster with its nodes; the nodes in no cluster; the arrows; the notes; the footer.
    pub fn printed(&self, marks: &Marks) -> String {
        // `template` with `{id}` the number of the item at `at`, from 1, then `{label}`
        // `label` escaped, last, so that no label is read as part of a template.
        let filled = |template: &str, at: usize, label: &str| {
            template.replace("{id}", &(at + 1).to_string()).replace("{label}", &marks.escaped(label))
        };
        let node = |at: usize| filled(marks.node, at, &self.nodes[at]);
        let mut lines: Vec<String> = marks.header.iter().map(ToString::to_string).collect();
        for (at, (label, nodes)) in self.clusters.iter().enumerate() {
            lines.push(filled(marks.cluster, at, label));
            lines.extend(nodes.iter().copied().map(node));
            lines.push(marks.end.to_string());
        }
        lines.extend(self.apart.iter().copied().map(node));
        for (from, to, label, mark) in &self.arrows {
            lines.push(filled(&marks.arrows[*mark].replace("{to}", &(to + 1).to_string()), *from, label));
        }
        lines.extend(self.notes.iter().enumerate().map(|(at, note)| filled(marks.note, at, note)));
        lines.extend(marks.footer.iter().map(ToString::to_string));
        lines.join("\n")
    }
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
        /// Exit with status 1 when it lists a refusal: an answer's refusal or a script's refused write.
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
    defaults: Defaults,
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
        let defaults = Defaults::given(options.database.clone(), options.schema.clone(), dialect);
        defaults.read(dialect)?;
        Ok(Command { verb, dialect, defaults, format })
    }

    /// What the command prints and its status, or why it cannot run: a path that does not
    /// read, or an argument that names no column or write of the scripts. Each path is read
    /// in the order given, a directory's files ending `.sql`, in any case, sorted by path,
    /// each file alone and in parallel, up to the first whose bytes do not read, into the
    /// graph of their writes and the catalog of their declarations; then `graph` prints the
    /// graph as [`Command::graph`] spells it, `lineage` the whole lineage of every write, its status 1 where
    /// `--fail-on-refusal` holds and it lists a refusal, `trace` and `uses` the walk from the
    /// argument's column, upstream or downstream, over the lineage of the writes, and
    /// `outline` the argument's write in brief.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect.name(), files = Empty, writes = Empty))]
    pub fn run(&self) -> Result<(String, ExitCode), String> {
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
            Verb::Graph(_) => Ok((self.graph(graph, catalog), ExitCode::SUCCESS)),
            Verb::Lineage { fail_on_refusal, .. } => {
                let lineage = Lineage::of(&graph, 0..graph.writes.len(), catalog, self.dialect, false);
                let (walk, refused) = lineage.whole(fail_on_refusal);
                Ok((walk.printed(self.format), ExitCode::from(u8::from(refused))))
            }
            Verb::Outline(_) => self.outline(&graph, catalog, argument),
            Verb::Trace(_) | Verb::Uses(_) => self.walked(&graph, catalog, argument),
            Verb::Completions { .. } | Verb::Request => unreachable!("main prints completions and reads a request"),
        }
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
                let defined = defined.get(read).filter(|_| !write.replaces || *read != write.target);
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
        let from = Start::read(argument, &graph.writes, self.dialect, &self.defaults)?;
        let upstream = matches!(self.verb, Verb::Trace(_));
        let relation = match &from {
            Start::Column(end) => &end.relation,
            Start::Step(write, ..) => &write.target,
        };
        let started = (0..graph.writes.len()).filter(|&at| {
            let write = &graph.writes[at].write;
            write.target == *relation || !upstream && write.reads.contains(relation)
        });
        let from_writes = if upstream { started.collect() } else { Graph::transitive(&graph.writes, started, false) };
        let lineage = Lineage::of(graph, from_writes, catalog, self.dialect, matches!(from, Start::Step(..)));
        Ok((lineage.walk(&from, upstream)?.printed(self.format), ExitCode::SUCCESS))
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
        let lineage = Lineage::of(graph, [at], catalog, self.dialect, true);
        let (scripted, write) = (&graph.writes[at], &graph.writes[at].write);
        let answer = lineage.answers.into_iter().find(|answer| answer.write == write.id).expect("its write's answer");
        let (answer, clauses) = Command::in_file(scripted, answer);
        let mode = if write.replaces { "replace" } else { "contribute" };
        if self.format == Format::Json {
            let clauses = clauses.iter().map(|clause| json!({"keyword": clause.keyword, "place": clause.place}));
            let clauses: Vec<_> = clauses.collect();
            let (id, target, place) = (&write.id, &write.target, scripted.place.to_string());
            let value = json!({
                "id": id, "target": target, "mode": mode, "place": place, "clauses": clauses, "answer": answer,
            });
            return Ok((value.to_string(), ExitCode::SUCCESS));
        }
        let fields = [
            format!("id: {}", write.id),
            format!("target: {}", write.target),
            format!("mode: {mode}"),
            format!("place: {}", scripted.place),
            answer.to_string(),
        ];
        let expressions = answer.expressions.iter().flatten().zip(answer.columns.iter().flatten());
        let expressions = expressions.map(|((place, end), column)| format!("expression: {column} {place} to {end}"));
        let clauses = clauses.iter().map(|clause| {
            let reads = clause.reads.first().map(|_| format!(" to {} reads {}", clause.end, listing(&clause.reads)));
            format!("clause: {} {}{}", clause.keyword, clause.place, reads.unwrap_or_default())
        });
        let lines = fields.into_iter().chain(expressions).chain(clauses);
        Ok((lines.collect::<Vec<_>>().join("\n"), ExitCode::SUCCESS))
    }

    /// `answer`, `scripted`'s, with each place in the script's file, its steps', its clauses' and
    /// its expressions'; and the clauses of `scripted`'s location part, each with what it reads
    /// where the answer lists it.
    pub fn in_file(scripted: &Scripted, mut answer: Answer) -> (Answer, Vec<Clause>) {
        for step in &mut answer.steps {
            step.place = scripted.steps.iter().find_map(|(at, place)| (Some(*at) == step.at).then_some(place.clone()));
        }
        let mut clauses = scripted.clauses.clone();
        for clause in &mut clauses {
            if let Some(listed) = answer.clauses.iter_mut().find(|listed| listed.first == clause.first) {
                (listed.place, listed.end, clause.reads) =
                    (clause.place.clone(), clause.end.clone(), listed.reads.clone());
            }
        }
        answer.expressions = answer.expressions.and(scripted.expressions.clone());
        (answer, clauses)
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
