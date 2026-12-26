// SPDX-License-Identifier: EUPL-1.2
//! The log, as `docs/protocol.md`'s section *Logging* gives it: `-v` and where it is read,
//! and which of it and the two variables wins.

use std::collections::BTreeSet;
use std::process::Output;

use crate::{assert_succeeded, assert_usage_error, binary, command, fed, request};

/// The binary's output for the command line `arguments`, with `variables` set and a request
/// of one write, `t`, on its standard input.
fn logged(arguments: &[&str], variables: &[(&str, &str)]) -> Output {
    let request = request(&[("s", &["a"])], &[("t", "select a from s")]).to_string();
    fed(binary().args(arguments).envs(variables.iter().copied()), request.as_bytes())
}

/// Status 0, and standard error, which says something.
#[track_caller]
fn said(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
    assert!(!stderr.is_empty());
    stderr
}

#[test]
fn placement() {
    let graph = ["graph", "--dialect", "duckdb", "examples/tpch"];
    for output in [command(&[&graph[..], &["-v"]].concat()), logged(&["-", "-v"], &[]), logged(&["-v"], &[])] {
        assert!(said(&output).contains("INFO"));
    }
    assert_usage_error(&command(&[&["-v"], &graph[..]].concat()), "'graph'");
    // Refused before standard input is read, so none is given.
    assert_usage_error(&command(&["-v", "-"]), "'-'");
    assert_usage_error(&command(&["--describe", "-v"]), "-v");
    assert_usage_error(&command(&["-v", "--describe"]), "-v");
}

#[test]
fn precedence() {
    let stderr = said(&logged(&["-v"], &[("STATIC_SQL_LINEAGE_LOG", "trace"), ("RUST_LOG", "trace")]));
    assert!(stderr.contains("INFO") && !stderr.contains("DEBUG") && !stderr.contains("TRACE"), "{stderr}");
    assert!(said(&logged(&[], &[("STATIC_SQL_LINEAGE_LOG", "debug"), ("RUST_LOG", "off")])).contains("DEBUG"));
    assert!(said(&logged(&[], &[("RUST_LOG", "debug")])).contains("DEBUG"));
    for silenced in ["off", ""] {
        assert_succeeded(&logged(&[], &[("STATIC_SQL_LINEAGE_LOG", silenced), ("RUST_LOG", "trace")]));
    }
}

#[test]
fn levels() {
    let info = said(&logged(&["-v"], &[]));
    assert!(info.contains("dialect=snowflake") && info.contains("writes=1") && !info.contains("answer{id="), "{info}");
    // A replace write, one that does not parse, and one whose `INTERSECT` asks for the lineage.
    let writes =
        [("t", "select a from s"), ("u", "select from from"), ("v", "select a from s intersect select a from s")];
    let request = request(&[("s", &["a"])], &writes).to_string();
    let debug = said(&fed(binary().arg("-vv"), request.as_bytes()));
    assert!(debug.lines().any(|line| line.contains("answer{id=t") && line.contains("read pieces=1")), "{debug}");
    // The lines of writes of which none depends on another come in any order.
    let mut answered: Vec<&str> = debug.lines().filter(|line| line.contains("answered")).collect();
    answered.sort_unstable_by_key(|line| line.find("answer{id=").map(|at| &line[at..]));
    let [t, u, _] = answered[..] else { panic!("{debug}") };
    assert!(t.contains("answer{id=t") && t.contains("replaces=true") && t.contains("edges=1"), "{t}");
    assert!(u.contains("answer{id=u") && u.contains("refused=true") && !u.contains("replaces"), "{u}");
    let trace = said(&fed(binary().arg("-vvv"), request.as_bytes()));
    assert!(trace.lines().any(|line| line.contains("analyze_query") && line.contains("time.busy")), "{trace}");
    for span in ["parse_one", "validate_with_schema", "lineage_at_with_schema"] {
        assert!(trace.contains(&format!(":{span}: ")), "{span}: {trace}");
    }
    let graph = said(&command(&["graph", "-v", "--dialect", "duckdb", "examples/tpch"]));
    assert!(graph.contains("files=") && graph.contains("writes="), "{graph}");
}

#[test]
fn filter() {
    let stderr = said(&logged(&[], &[("STATIC_SQL_LINEAGE_LOG", "static_sql_lineage::write=trace")]));
    assert!(stderr.lines().all(|line| line.contains("static_sql_lineage::write:")), "{stderr}");
}

#[test]
fn a_command_answers_only_the_writes_that_its_question_needs() {
    // `s` and `r` declared; v1 <- s, v2 <- v1, w <- r, x <- v2, w; and y <- s, which none of
    // these questions needs.
    let path = "tests/scripts/duckdb/needed/views.sql";
    let [v1, v2, w, x] = [3, 4, 5, 6].map(|line| format!("{path}:{line}:1"));
    let views = [v1.as_str(), &v2, &w, &x];
    let needed: [(&[&str], &[&str]); 8] = [
        (&["outline", &w], &[&w]),
        (&["outline", &v2], &[&v1, &v2]),
        (&["trace", "x.a"], &views),
        (&["trace", "v1.a"], &[&v1]),
        (&["trace", "s.a"], &[]),
        // The writes that fill or read the column's relation, all that depend on them, and
        // all that these depend on.
        (&["uses", "v1.a"], &views),
        (&["uses", "w.a"], &views),
        (&["uses", "r.a"], &views),
    ];
    for (arguments, expected) in needed {
        let stderr = said(&command(&[arguments, &["-vv", "--dialect", "duckdb", path]].concat()));
        let answered = stderr.lines().filter(|line| line.contains(" answered"));
        let ids: BTreeSet<&str> =
            answered.filter_map(|line| line.split("answer{id=").nth(1)?.split('}').next()).collect();
        assert_eq!(ids, expected.iter().copied().collect(), "{arguments:?}: {stderr}");
    }
}

#[test]
fn stdout_unchanged() {
    let tpch = ["--dialect", "duckdb", "--json", "examples/tpch"];
    let outline = ["outline", "examples/tpch/reports.sql:8:1"];
    let uses = [&["graph"][..], &["trace", "order_revenue.revenue"], &["uses", "lineitem.l_discount"], &outline];
    let mut pairs: Vec<_> =
        uses.map(|verb| (command(&[verb, &tpch].concat()), command(&[verb, &["-vvv"], &tpch].concat()))).into();
    pairs.push((logged(&[], &[]), logged(&["-vvv"], &[])));
    for (quiet, loud) in pairs {
        assert_succeeded(&quiet);
        said(&loud);
        assert_eq!(String::from_utf8_lossy(&quiet.stdout), String::from_utf8_lossy(&loud.stdout));
    }
}
