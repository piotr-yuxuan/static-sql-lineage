// SPDX-License-Identifier: EUPL-1.2
//! The claims of the concepts' entries, `src/<concept>/`, held against the program: those that
//! no other test holds, over many cases rather than one. The test that holds a claim, here or
//! elsewhere, names it on a line `Claim: <concept>.<Name>`; `tests/concepts.rs` checks that each
//! has one.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::commands::scratch;
use super::{
    all_of, answer_in, assert_usage_error, command, finds, outline, printed_json, refused, request, request_in,
    respond, text, trace, traced,
};

/// `items` in every order.
fn orders<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let from = |at: usize| {
        let rest = [&items[..at], &items[at + 1..]].concat();
        orders(&rest).into_iter().map(move |rest| [vec![items[at].clone()], rest].concat())
    };
    (0..items.len()).flat_map(from).collect()
}

/// What the command `name` prints in Snowflake for `statements`, each a file of its own named
/// after `test`, given in every order.
fn in_every_order(name: &str, test: &str, statements: &[&str]) -> Vec<Vec<String>> {
    let file = |(at, sql): (usize, &&str)| scratch(&format!("{test}-{at}.sql"), sql);
    let files: Vec<String> = statements.iter().enumerate().map(file).collect();
    let printed = |files: Vec<String>| {
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        finds(&[&[name, "--dialect", "snowflake"], &files[..]].concat())
    };
    orders(&files).into_iter().map(printed).collect()
}

/// Two spellings of one name, or of two, in a dialect.
struct Spellings(&'static str, &'static str, &'static str, bool);

/// The Dialect entry's rules for quoting and case, one row or more for each dialect.
const SPELLINGS: [Spellings; 15] = [
    Spellings("snowflake", "orders", "ORDERS", true),
    Spellings("snowflake", "orders", "\"ORDERS\"", true),
    Spellings("snowflake", "orders", "\"orders\"", false),
    Spellings("snowflake", "\"Orders\"", "\"orders\"", false),
    Spellings("postgresql", "Orders", "\"orders\"", true),
    Spellings("postgresql", "ORDERS", "orders", true),
    Spellings("postgresql", "orders", "\"Orders\"", false),
    Spellings("duckdb", "orders", "ORDERS", true),
    Spellings("duckdb", "orders", "\"Orders\"", true),
    Spellings("duckdb", "\"ORDERS\"", "\"orders\"", true),
    Spellings("tsql", "Orders", "[ORDERS]", true),
    Spellings("tsql", "[orders]", "\"Orders\"", true),
    Spellings("redshift", "orders", "\"Orders\"", true),
    Spellings("redshift", "\"ORDERS\"", "\"orders\"", true),
    Spellings("databricks", "orders", "`ORDERS`", true),
];

#[test]
fn a_name_is_one_wherever_it_is_spelled() {
    // Claim: dialect.OneNameThroughout
    // Claim: dialect.Story
    for Spellings(dialect, one, other, same) in SPELLINGS {
        let edges = |catalog: &[(&str, &[&str])], writes: &[(&str, &str)]| {
            let answers = respond(&request_in(dialect, catalog, writes));
            let last = outline(answers.last().expect("an answer"));
            last.into_iter().filter(|line| line.contains(" -> ")).count()
        };
        let case = format!("{dialect}: {one} and {other}");
        // A relation of the catalog, a column of it, the target of a write, a column that a write
        // defines, and a CTE.
        let relation = edges(&[(one, &["a"])], &[("t", &format!("select a from {other}"))]);
        let column = edges(&[("s", &[one])], &[("t", &format!("select {other} as x from s"))]);
        let target = edges(&[("s", &["a"])], &[(one, "select a from s"), ("t", &format!("select a from {other}"))]);
        let defined = format!("select a as {one} from s");
        let defined = edges(&[("s", &["a"])], &[("v", &defined), ("t", &format!("select {other} as x from v"))]);
        let step = format!("with {one} as (select a from s) select a from {other}");
        let step = edges(&[("s", &["a"])], &[("t", &step)]);
        assert_eq!([relation, column, target, defined, step], [usize::from(same); 5], "{case}");
    }
}

/// The dialects whose names ignore case, quoted or not, as the Dialect entry says.
const IGNORE_CASE: [&str; 4] = ["tsql", "duckdb", "redshift", "databricks"];

#[test]
fn a_dialect_that_ignores_case_answers_any_case_alike() {
    // Claim: dialect.OneNameThroughout
    let catalog: &[(&str, &[&str])] = &[("s", &["k", "a"]), ("u", &["k", "x"])];
    for sql in [
        "select q.* from s as q",
        "select q.a from ( select a , k from s ) as q join u on q.k = u.k",
        "select s.k , ( select max( u.x ) from u where u.k = s.k ) as m from s",
        "with c as ( select a , k from s where k > 0 ) , d as ( select a from c ) select d.a from d",
    ] {
        // The text with every other word in capitals, from the first or from the second.
        let mixed = |from: usize| {
            let words = sql.split(' ').enumerate();
            let words = words.map(|(at, word)| if at % 2 == from { word.to_uppercase() } else { word.to_string() });
            words.collect::<Vec<_>>().join(" ")
        };
        for dialect in IGNORE_CASE {
            let answer = |sql: &str| answer_in(dialect, catalog, sql).to_string().to_lowercase();
            let plain = answer(sql);
            assert!(plain.contains("\"kind\":\"copy\"") && plain.contains("\"gaps\":[]"), "{dialect}: {sql}: {plain}");
            for from in [0, 1] {
                assert_eq!(answer(&mixed(from)), plain, "{dialect}: {}", mixed(from));
            }
        }
    }
}

#[test]
fn a_dialect_that_is_not_built_is_never_read_as_another() {
    // Claim: dialect.NeverGeneric
    let path = scratch("a-dialect-not-built.sql", "create view v as select a from s;\n");
    for unbuilt in ["generic", "ansi", "mysql", "SNOWFLAKE", ""] {
        refused(&request_in(unbuilt, &[("s", &["a"])], &[("t", "select a from s")]), "dialect");
        for name in ["graph", "lineage"] {
            assert_usage_error(&command(&[name, "--dialect", unbuilt, &path]), "--dialect");
        }
    }
}

#[test]
fn the_order_of_the_files_changes_no_answer() {
    // Claim: catalog.TwoWritesInEitherOrder
    // Claim: catalog.AListAndAWriteInEitherOrder
    // Claim: catalog.TwoListsInEitherOrder
    let (list, reader) = ("create table s (a int, b int);", "create view u as select a, b from t;");
    let cases = [
        [list, "create table t as select a, b from s;", "create or replace table t as select b as a, a as b from s;"],
        [list, "create table t as select a, b from s;", "create or replace table t as select a from s;"],
        [list, "create table t (a int);", "create or replace table t as select a, b from s;"],
        [list, "create table t (a int, b int);", "create or replace table t as select a + 1 from s;"],
        ["create table t (a int, b int);", "create table t (b int, a int);", "insert into t select a, b from s;"],
    ];
    for (at, [one, two, three]) in cases.into_iter().enumerate() {
        // The lines, and the writes that one names, are told in the order of the files, which this
        // leaves out.
        let sorted = |lines: Vec<String>| {
            let words = |line: &String| {
                let words = line.split(' ').map(|word| word.trim_matches(['(', ')', ',']).to_string());
                let (mut writes, words): (Vec<_>, Vec<_>) = words.partition(|word| word.contains(".sql:"));
                writes.sort();
                (words, writes)
            };
            lines.iter().map(words).collect::<BTreeSet<_>>()
        };
        let printed = in_every_order("lineage", &format!("order-{at}"), &[one, two, three, reader]);
        let found: BTreeSet<_> = printed.into_iter().map(sorted).collect();
        assert_eq!(found.len(), 1, "{one} {two} {three}: {found:?}");
    }
}

#[test]
fn a_query_says_the_columns_of_its_target_and_no_other() {
    // Claim: catalog.AsItsQuerySays
    // Claim: write.NothingOfBefore
    let (old, writes) = ("select a from t", [("t", "select b from s"), ("u", "select b from t")]);
    let answers = respond(&request(&[("s", &["b"]), ("t", &["a"])], &[writes[0], writes[1], ("w", old)]));
    let found: Vec<_> = answers.iter().map(outline).collect();
    assert_eq!(found, [["s.b -> t.b copy"], ["t.b -> u.b copy"], ["gap unresolved_reference - a"]]);
}

#[test]
fn a_contribute_write_leaves_the_columns_of_its_target() {
    // Claim: write.ColumnsStay
    // Claim: catalog.ContributeLeavesItsTarget
    let read = [
        "insert into t (b) select x from s",
        "update t set b = s.x from s where t.a = s.x",
        "delete from t where a in (select x from s)",
        "merge into t using s on t.a = s.x when matched then update set b = s.x",
    ];
    let refused =
        ["insert into t (a) select x, x from s", "insert into t select from where", "delete from t where where"];
    for (sql, broken) in read.map(|sql| (sql, false)).into_iter().chain(refused.map(|sql| (sql, true))) {
        let writes = [("t", sql), ("u", "select * from t")];
        let answers = respond(&request(&[("s", &["x"]), ("t", &["a", "b"])], &writes));
        assert_eq!(answers[0]["refusal"].is_object(), broken, "{sql}");
        assert_eq!(answers[1]["columns"], json!(["a", "b"]), "{sql}");
        assert_eq!(outline(&answers[1]), ["t.a -> u.a copy", "t.b -> u.b copy"], "{sql}");
    }
}

#[test]
fn a_statement_that_fills_is_a_write_whether_it_defines_or_not() {
    // Claim: write.FillingIsEnough
    let statements = [
        ("snowflake", "create table t as select a from s"),
        ("snowflake", "create or replace view t as select a from s"),
        ("snowflake", "create materialized view t as select a from s"),
        ("snowflake", "create dynamic table t target_lag = '1 hour' warehouse = w as select a from s"),
        ("snowflake", "insert into t (a) select a from s"),
        ("snowflake", "merge into t using s on t.k = s.a when not matched then insert (a) values (s.a)"),
        ("snowflake", "update t set a = s.a from s where t.k = s.a"),
        ("tsql", "select a into t from s"),
        ("tsql", "alter view t as select a from s"),
    ];
    for (at, (dialect, sql)) in statements.into_iter().enumerate() {
        let batch = if dialect == "tsql" { "go\n" } else { "" };
        let path = scratch(&format!("filling-{at}.sql"), &format!("create table s (a int);\n{batch}{sql};\n"));
        let edges = finds(&["lineage", "--dialect", dialect, &path]);
        assert!(edges.iter().any(|line| line.starts_with("s.a -> t.a copy ")), "{sql}: {edges:?}");
    }
}

#[test]
fn a_write_fills_its_target_and_nothing_else() {
    // Claim: write.OneTarget
    let estates =
        [("duckdb", "examples/tpch"), ("tsql", "examples/legacy-estate"), ("tsql", "tests/scripts/tsql/lineage")];
    for (dialect, path) in estates {
        let graph = printed_json(&["graph", "--dialect", dialect, "--json", path]);
        let targets: Vec<_> = all_of(&graph["writes"]).map(|write| (&write["id"], &write["target"])).collect();
        assert_eq!(
            targets.iter().map(|(id, _)| id.to_string()).collect::<BTreeSet<_>>().len(),
            targets.len(),
            "{path}"
        );
        let lineage = printed_json(&["lineage", "--dialect", dialect, "--json", path]);
        assert!(!targets.is_empty() && all_of(&lineage["edges"]).next().is_some(), "{path}");
        for edge in all_of(&lineage["edges"]) {
            for write in all_of(&edge["writes"]) {
                let filled: Vec<_> = targets.iter().filter(|(id, _)| *id == write).map(|(_, target)| target).collect();
                assert_eq!(filled, [&&edge["child"]["relation"]], "{edge}");
            }
        }
    }
}

#[test]
fn each_write_is_told_after_those_that_it_needs() {
    // Claim: write.AfterWhatItReads
    // Claim: write.AfterItsDefinition
    let statements = [
        "create table t as select a from s;",
        "insert into t select a from r;",
        "create view u as select a from t;",
        "create view v as select a from u;",
    ];
    for printed in in_every_order("graph", "needed", &statements) {
        let targets: Vec<_> =
            printed.iter().filter_map(|line| line.split_once(".sql:1:1 ")).map(|(_, on)| on).collect();
        assert_eq!(targets, ["t <- s", "t <- r", "u <- t", "v <- u"], "{printed:?}");
    }
}

#[test]
fn each_statement_is_read_or_told_as_not_read() {
    // Claim: write.NothingInSilence
    let sql = "use shop;\ncreate table s (a int);\ngo\ncreate view v as select a from s;\ngo\n\
               create view w as select from from;\ngo\ncreate table x (;\ngo\nexec('insert into v select 1');\n\
               drop table y;\ngrant select on v to bob;\nupdate s set a = 1 where a = 2;\n";
    let path = scratch("nothing-in-silence.sql", sql);
    let printed = finds(&["graph", "--dialect", "tsql", &path]);
    let heads = [
        // The view reads the table that the update changes: it comes after it.
        format!("{path}:13:1 s <- s"),
        format!("{path}:4:1 v <- s"),
        format!("refused: {path}:6:1 "),
        format!("refused: {path}:8:1 "),
        format!("not_read: {path}:10:1 "),
        "skipped: 2 (DROP TABLE 1, GRANT 1)".to_string(),
    ];
    assert_eq!(printed.len(), heads.len(), "{printed:?}");
    assert!(printed.iter().zip(&heads).all(|(line, head)| line.starts_with(head.as_str())), "{printed:?}");
}

#[test]
fn a_refused_write_has_no_edge_and_no_gap() {
    // Claim: answer.Sound
    let refused = [
        ("select from where", "unparsed"),
        ("truncate table t", "not_a_query"),
        ("create view other as select a from s", "other_target"),
        ("insert into t (a) select a, b from s", "invalid"),
        ("select a, a + 1 from s", "unnamed_column"),
        ("select a, b as a from s", "duplicate_column"),
    ];
    for (sql, reason) in refused {
        let answer = answer_in("snowflake", &[("s", &["a", "b"]), ("t", &["a"])], sql);
        assert_eq!(outline(&answer), [format!("refused {reason}")], "{sql}");
        assert_eq!(answer["write"], "t", "{sql}");
        for part in ["edges", "gaps", "steps", "clauses", "mentions"] {
            assert_eq!(answer[part], json!([]), "{sql}: {part}");
        }
        assert_eq!((&answer["columns"], &answer["expressions"]), (&Value::Null, &Value::Null), "{sql}");
    }
}

#[test]
fn each_relation_that_nobody_describes_has_its_gap() {
    // Claim: answer.NothingHidden
    // Claim: answer.UnknownIsNotNone
    let known: [(&str, &[&str]); 5] = [("p", &["a"]), ("q", &["a"]), ("r", &["a"]), ("x", &["a"]), ("y", &["a"])];
    let sql = "with c as (select a from p) select c.a from c join q on c.a = q.a \
               where c.a in (select a from r) and exists (select 1 from x where x.a = c.a) \
               union all select a from (select a from y) as d";
    for unknown in 0..1 << known.len() {
        let described = |told: bool| {
            let chosen = known.iter().enumerate().filter(move |(at, _)| (unknown >> at & 1 == 0) == told);
            chosen.map(|(_, relation)| *relation).collect::<Vec<_>>()
        };
        let answer = answer_in("snowflake", &described(true), sql);
        let told = |gap: &Value| gap["reason"].as_str() == Some("unknown_relation");
        let gaps: Vec<&str> =
            all_of(&answer["gaps"]).filter(|gap| told(gap)).filter_map(|gap| gap["relation"].as_str()).collect();
        assert_eq!(gaps, described(false).iter().map(|(name, _)| *name).collect::<Vec<_>>(), "{answer}");
        assert_eq!(all_of(&answer["edges"]).count() == known.len(), unknown == 0, "{answer}");
    }
}

#[test]
fn a_list_cures_each_unknown_relation_and_no_function() {
    // Claim: answer.AListCures
    for (dialect, function) in [("postgresql", "a_series"), ("duckdb", "range"), ("tsql", "dbo.udf")] {
        let sql = format!("select r.a, q.b from r join q on r.a = q.a join {function}(3) as f on r.a = q.b");
        let named = |catalog: &[(&str, &[&str])]| {
            let answer = answer_in(dialect, catalog, &sql);
            let gaps = all_of(&answer["gaps"]).filter(|gap| gap["relation"].is_string());
            gaps.map(|gap| format!("{} {}", text(&gap["reason"]), text(&gap["relation"]))).collect::<Vec<_>>()
        };
        let unfollowed = format!("unattributed_use {function}");
        assert_eq!(named(&[]), [&unfollowed, "unknown_relation q", "unknown_relation r"], "{dialect}");
        assert_eq!(named(&[("q", &["a", "b"]), ("r", &["a"])]), [unfollowed], "{dialect}");
    }
}

#[test]
fn the_first_kind_is_kept_whatever_the_order() {
    // Claim: answer.WhateverTheOrder
    // Claim: answer.TheFirstOfThem
    let merged = |updated: &str, inserted: &str, on: &str| {
        let sql = format!(
            "merge into t using s on t.k = {on} when matched then update set x = {updated} \
             when not matched then insert (x) values ({inserted})"
        );
        trace(&[("s", &["a", "b"]), ("t", &["k", "x"])], &sql)
    };
    let cases = [("s.a", "s.a + 1", "copy"), ("s.a", "s.b", "copy"), ("s.a + 1", "s.b", "derive")];
    for (one, other, kind) in cases {
        for found in [merged(one, other, "s.a"), merged(other, one, "s.a")] {
            let edges: Vec<_> = found.iter().filter(|line| line.starts_with("s.a -> t.x ")).collect();
            assert_eq!(edges, [&format!("s.a -> t.x {kind}")], "{one}, {other}: {found:?}");
        }
    }
    // `s.a`, which decides the rows alone.
    assert!(merged("s.b", "s.b", "s.a").contains(&"s.a -> t.x rows".to_string()));
}

#[test]
fn the_kinds_of_several_writes_are_one_whatever_their_order() {
    // Claim: lineage.WhicheverWriteIsFirst
    let statements = [
        "create table s (a int); create table t (x int);",
        "insert into t select a + 1 from s;",
        "insert into t select a from s;",
        "insert into t select max(a) from s;",
    ];
    for printed in in_every_order("lineage", "kinds", &statements) {
        let (edge, writes) = printed[0].split_once(" copy ").expect("a copy");
        assert_eq!(
            (edge, writes.split(", ").count(), &printed[1..]),
            ("s.a -> t.x", 3, &["skipped: 0".to_string()][..])
        );
    }
}

#[test]
fn a_walk_follows_each_edge_to_the_end_and_no_other() {
    // Claim: lineage.ToTheEnd
    // Claim: lineage.EachWriteIsFollowed
    // Claim: lineage.NothingElse
    // Claim: lineage.Story
    // The edges on the way from each column, worked out here from all the edges. In these
    // estates, two names that differ only by their case or their brackets are one.
    let estates = [
        ("duckdb", "tests/scripts/duckdb/incremental"),
        ("tsql", "tests/scripts/tsql/lineage"),
        ("tsql", "tests/scripts/tsql/19-cycle.sql"),
        ("tsql", "tests/scripts/tsql/20-diamond.sql"),
        ("duckdb", "examples/tpch/marts.sql"),
    ];
    let bare = |value: &Value| value.to_string().to_lowercase().replace(['[', ']'], "");
    let whole = |edge: &Value| ["parent", "child", "kind", "writes"].map(|part| bare(&edge[part]));
    for (dialect, path) in estates {
        let lineage = printed_json(&["lineage", "--dialect", dialect, "--json", path]);
        let edges: Vec<&Value> = all_of(&lineage["edges"]).collect();
        assert!(!edges.is_empty(), "{path}");
        let ends: Vec<&Value> = edges.iter().flat_map(|edge| [&edge["parent"], &edge["child"]]).collect();
        for (name, from, to) in [("trace", "child", "parent"), ("uses", "parent", "child")] {
            for start in &ends {
                let (mut met, mut on_the_way) = (vec![*start], BTreeSet::new());
                while let Some(column) = met.pop() {
                    for edge in edges.iter().filter(|edge| bare(&edge[from]) == bare(column)) {
                        if on_the_way.insert(whole(edge)) {
                            met.push(&edge[to]);
                        }
                    }
                }
                let text = |part: &str| start[part].as_str().expect("a name");
                let walk = traced(name, dialect, &format!("{}.{}", text("relation"), text("column")), &[path]);
                let found: Vec<_> = all_of(&walk["edges"]).map(whole).collect();
                assert_eq!(found.len(), on_the_way.len(), "{name} {start} {path}: {found:?}");
                assert_eq!(found.into_iter().collect::<BTreeSet<_>>(), on_the_way, "{name} {start} {path}");
            }
        }
    }
}
