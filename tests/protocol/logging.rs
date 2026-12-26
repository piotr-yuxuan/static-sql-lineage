// SPDX-License-Identifier: EUPL-1.2
//! The log, as `docs/protocol.md`'s section *Logging* gives it: `-v`, where it is read, and what
//! it says.

use std::collections::BTreeSet;
use std::process::Output;

use crate::{assert_succeeded, assert_usage_error, binary, command, fed, request};

/// The binary's output for the command line `arguments`, with a request of one write, `t`, on
/// its standard input.
fn logged(arguments: &[&str]) -> Output {
    let request = request(&[("s", &["a"])], &[("t", "select a from s")]).to_string();
    fed(binary().args(arguments), request.as_bytes())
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
    for output in [command(&[&graph[..], &["-v"]].concat()), logged(&["-", "-v"]), logged(&["-v"])] {
        assert!(said(&output).contains("INFO"));
    }
    assert_usage_error(&command(&[&["-v"], &graph[..]].concat()), "'graph'");
    // Refused before standard input is read, so none is given.
    assert_usage_error(&command(&["-v", "-"]), "'-'");
}

#[test]
fn what_it_says() {
    // A replace write, and one that does not parse.
    let request = request(&[("s", &["a"])], &[("t", "select a from s"), ("u", "select from from")]).to_string();
    let log = said(&fed(binary().arg("-v"), request.as_bytes()));
    assert!(log.contains("dialect=snowflake") && log.contains("writes=2") && log.contains("time.busy"), "{log}");
    let line =
        |id: &str| log.lines().find(|line| line.contains(&format!("answer{{id={id}")) && line.contains("answered"));
    let [t, u] = ["t", "u"].map(|id| line(id).unwrap_or_else(|| panic!("{id}: {log}")));
    assert!(t.contains("replaces=true") && t.contains("edges=1"), "{t}");
    assert!(u.contains("refused=true") && !u.contains("replaces"), "{u}");
    let graph = said(&command(&["graph", "-v", "--dialect", "duckdb", "examples/tpch"]));
    assert!(graph.contains("files=") && graph.contains("writes="), "{graph}");
}

#[test]
fn no_variable_asks_for_a_log() {
    let request = request(&[("s", &["a"])], &[("t", "select a from s")]).to_string();
    let variables = [("STATIC_SQL_LINEAGE_LOG", "trace"), ("RUST_LOG", "trace")];
    assert_succeeded(&fed(binary().envs(variables), request.as_bytes()));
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
        let stderr = said(&command(&[arguments, &["-v", "--dialect", "duckdb", path]].concat()));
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
        uses.map(|verb| (command(&[verb, &tpch].concat()), command(&[verb, &["-v"], &tpch].concat()))).into();
    pairs.push((logged(&[]), logged(&["-v"])));
    for (quiet, loud) in pairs {
        assert_succeeded(&quiet);
        said(&loud);
        assert_eq!(String::from_utf8_lossy(&quiet.stdout), String::from_utf8_lossy(&loud.stdout));
    }
}
