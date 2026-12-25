// SPDX-License-Identifier: EUPL-1.2
//! The concept check: every type in `src/` has a home in `docs/concepts.md`, every home
//! names a type, no type's name is defined twice, every operation names a function, and
//! every filling is in its shape; and every claim of a concept's entry, `src/<concept>/`,
//! has a test that names it.  A type is a struct, an enum, a union, a trait or a
//! type alias outside tests, wherever it is defined and whatever its visibility; a home
//! is a name in backticks on a `home:` line, or in the Home cell of a table's row.

#[macro_use]
#[path = "protocol/rows.rs"]
mod rows;

use std::collections::BTreeSet;
use std::path::Path;

use syn::visit::Visit;

/// What the check finds wrong.
#[derive(Debug, Default, PartialEq)]
struct Undeclared {
    /// The types that no home names.
    types: BTreeSet<String>,
    /// The names in a home that are no type.
    homes: BTreeSet<String>,
    /// The names of types defined more than once, which one home cannot tell apart.
    duplicates: BTreeSet<String>,
    /// The functions that an operations item names and that do not exist, or are not
    /// visible outside their module, or serve tests only.
    operations: BTreeSet<String>,
    /// The lines that would fill a home or an operations list but are not in its shape.
    malformed: BTreeSet<String>,
}

/// What a walk of the sources' syntax trees finds defined.
#[derive(Default)]
struct Definitions {
    names: BTreeSet<String>,
    duplicates: BTreeSet<String>,
    /// The functions that an operations item may name: `name` for a free function,
    /// `Type::name` for one of `Type`'s, each visible outside its module.
    functions: BTreeSet<String>,
}

impl Definitions {
    fn record(&mut self, attrs: &[syn::Attribute], name: &syn::Ident) {
        if !test_only(attrs) && !self.names.insert(name.to_string()) {
            self.duplicates.insert(name.to_string());
        }
    }
}

impl<'ast> Visit<'ast> for Definitions {
    /// A struct, an enum, a union or a type alias is recorded and not descended into; any
    /// other item is visited as usual.
    fn visit_item(&mut self, item: &'ast syn::Item) {
        match item {
            syn::Item::Struct(syn::ItemStruct { attrs, ident, .. })
            | syn::Item::Enum(syn::ItemEnum { attrs, ident, .. })
            | syn::Item::Union(syn::ItemUnion { attrs, ident, .. })
            | syn::Item::Type(syn::ItemType { attrs, ident, .. }) => self.record(attrs, ident),
            _ => syn::visit::visit_item(self, item),
        }
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.record(&item.attrs, &item.ident);
        let visible = !matches!(item.vis, syn::Visibility::Inherited) && !test_only(&item.attrs);
        let methods = item.items.iter().filter_map(|member| match member {
            syn::TraitItem::Fn(method) if visible && !test_only(&method.attrs) => Some(&method.sig.ident),
            _ => None,
        });
        self.functions.extend(methods.map(|method| format!("{}::{method}", item.ident)));
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !test_only(&item.attrs) {
            if !matches!(item.vis, syn::Visibility::Inherited) {
                self.functions.insert(item.sig.ident.to_string());
            }
            syn::visit::visit_item_fn(self, item);
        }
    }

    /// A method of a trait's `impl` is visible wherever the trait is; one of an inherent
    /// `impl` must say so.
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if test_only(&item.attrs) {
            return;
        }
        if let syn::Type::Path(owner) = &*item.self_ty
            && let Some(owner) = owner.path.segments.last()
        {
            let methods = item.items.iter().filter_map(|member| match member {
                syn::ImplItem::Fn(method)
                    if !test_only(&method.attrs)
                        && (item.trait_.is_some() || !matches!(method.vis, syn::Visibility::Inherited)) =>
                {
                    Some(&method.sig.ident)
                }
                _ => None,
            });
            self.functions.extend(methods.map(|method| format!("{}::{method}", owner.ident)));
        }
        syn::visit::visit_item_impl(self, item);
    }

    fn visit_impl_item_fn(&mut self, method: &'ast syn::ImplItemFn) {
        if !test_only(&method.attrs) {
            syn::visit::visit_impl_item_fn(self, method);
        }
    }
}

/// Whether `attrs` hold `#[cfg(test)]` or `#[test]`.
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || attr.path().is_ident("cfg") && attr.parse_args::<syn::Ident>().is_ok_and(|arg| arg == "test")
    })
}

/// The types of `sources` that no home of `concepts` names, the homes that name no type,
/// the names defined twice, the operations that name no function, and the fillings out
/// of their shape.
fn undeclared(sources: &[String], concepts: &str) -> Undeclared {
    let mut definitions = Definitions::default();
    for source in sources {
        definitions.visit_file(&syn::parse_file(source).expect("a source file parses"));
    }
    let read = read_concepts(concepts);
    Undeclared {
        types: definitions.names.difference(&read.homes).cloned().collect(),
        homes: read.homes.difference(&definitions.names).cloned().collect(),
        duplicates: definitions.duplicates,
        operations: read.operations.difference(&definitions.functions).cloned().collect(),
        malformed: read.malformed,
    }
}

/// What `docs/concepts.md` lists: the names of its homes, the functions that its operations
/// name, and the lines that would fill either but are not in their shape.
#[derive(Default)]
struct Listed {
    homes: BTreeSet<String>,
    operations: BTreeSet<String>,
    malformed: BTreeSet<String>,
}

/// What `concepts` lists.  A home line is `- home: none yet.` or names in backticks
/// separated by `, `, then `.`; a Home cell is empty or such names; an operations line is
/// `- operations: none yet.`, or `- operations:` followed by items, each one line
/// `` - `name`: what it does ``, indented by two spaces; a line indented by four among
/// them, an item wrapped, is in no shape.
fn read_concepts(concepts: &str) -> Listed {
    let mut read = Listed::default();
    let (mut home_column, mut listing) = (None, false);
    for line in concepts.lines() {
        // A separator row, `|---|` or `| :-- |`, has no cells.
        let cells: Vec<&str> = (line.strip_prefix('|').filter(|row| !row.trim_start().starts_with(['-', ':'])))
            .map(|row| row.split('|').map(str::trim).collect())
            .unwrap_or_default();
        let item = listing && line.starts_with("  ");
        listing = item || line == "- operations:";
        // The column found in the header serves the rows after it, so the header itself
        // has no Home cell; it serves while the lines are the table's.
        let home_cell = home_column.and_then(|column| cells.get(column));
        home_column = cells.iter().position(|cell| *cell == "Home").or(home_column.filter(|_| line.starts_with('|')));
        let homes = match line.strip_prefix("- home: ") {
            Some(home) => home.strip_suffix('.').and_then(names_in),
            None => home_cell.map_or(Some(Vec::new()), |cell| names_in(cell)),
        };
        let operation = if item { operation_in(line).map(Some) } else { Some(None) };
        let list = line.strip_prefix("- operations:").is_none_or(|rest| ["", " none yet."].contains(&rest));
        match (homes, operation) {
            (Some(homes), Some(operation)) if list => {
                read.homes.extend(homes);
                read.operations.extend(operation.map(str::to_string));
            }
            _ => _ = read.malformed.insert(line.to_string()),
        }
    }
    read
}

/// The function that an operations item names, when `line` is one in its shape:
/// `` - `name`: what it does ``, indented by two spaces, `name` an identifier or
/// `Type::name`.
fn operation_in(line: &str) -> Option<&str> {
    let (name, what) = line.strip_prefix("  - `")?.split_once("`: ")?;
    (name.split("::").all(is_identifier) && !what.is_empty()).then_some(name)
}

/// The names of a home: none for an empty text or `none yet`, else names in backticks
/// separated by `, `; none at all when `text` is in no such shape.
fn names_in(text: &str) -> Option<Vec<String>> {
    if text.is_empty() || text == "none yet" {
        return Some(Vec::new());
    }
    (text.split(", "))
        .map(|part| part.strip_prefix('`')?.strip_suffix('`').filter(|name| is_identifier(name)).map(str::to_string))
        .collect()
}

fn is_identifier(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The repository's sources, and its `docs/concepts.md`.
fn repository() -> (Vec<String>, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = Vec::new();
    let mut directories = vec![root.join("src")];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("a source directory reads") {
            let path = entry.expect("a directory entry reads").path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(std::fs::read_to_string(&path).expect("a source file reads"));
            }
        }
    }
    let concepts = std::fs::read_to_string(root.join("docs/concepts.md")).expect("docs/concepts.md reads");
    (sources, concepts)
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(ToString::to_string).collect()
}

/// Two homes, `Answer` on a `home:` line and `Request` in a Home cell; the backticks of
/// another column name nothing.
const CONCEPTS: &str = "\
## Answer

- home: `Answer`.

| Term | Defined as | Home |
|---|---|---|
| request | one JSON document `on stdin` | `Request` |
| protocol | the number of its format | |
";

/// Asserts that the check finds `expected` in `source` against `CONCEPTS`.
#[track_caller]
fn finds(source: &str, expected: Undeclared) {
    assert_eq!(undeclared(&[source.to_string()], CONCEPTS), expected);
}

cases! {
    concepts_report_a_type_with_no_home: finds("struct Answer; struct Request; enum Stray {} union Loose { a: u8 }",
        Undeclared { types: names(&["Loose", "Stray"]), ..Undeclared::default() });
    concepts_report_a_home_with_no_type:
        finds("struct Answer;", Undeclared { homes: names(&["Request"]), ..Undeclared::default() });
    concepts_report_a_name_defined_twice: {
        let sources = ["struct Answer; struct Request;".to_string(), "mod other { pub enum Request {} }".to_string()];
        let found = undeclared(&sources, CONCEPTS);
        assert_eq!(found, Undeclared { duplicates: names(&["Request"]), ..Undeclared::default() });
    };
    concepts_ignore_associated_types: finds("struct Answer; struct Request;
        impl std::str::FromStr for Answer { type Err = (); fn from_str(_: &str) -> Result<Self, ()> { Err(()) } }",
        Undeclared::default());
    concepts_ignore_comments: finds("// struct Stray;
        /// Says struct Documented;
        struct Answer;
        struct Request;
        const TEXT: &str = \"struct Quoted;\";", Undeclared::default());
    concepts_ignore_test_types: finds("struct Answer; struct Request;
        #[cfg(test)] struct Helper;
        #[cfg(test)] mod tests { struct Fixture; }
        #[cfg(test)] fn fixture() { struct Local; }", Undeclared::default());
    concepts_ignore_test_impls: finds("struct Answer; struct Request;
        #[cfg(test)] impl Answer { fn fixture() { struct Local; } }
        impl Request { #[cfg(test)] fn fixture() { struct Inner; } }", Undeclared::default());
    concepts_find_types_in_inline_modules: finds("struct Answer; mod inner { pub struct Request; type Stray = u8; }",
        Undeclared { types: names(&["Stray"]), ..Undeclared::default() });
    concepts_find_types_in_function_bodies: finds("struct Answer; struct Request; fn main() { struct Hidden; }",
        Undeclared { types: names(&["Hidden"]), ..Undeclared::default() });
}

/// What the check finds wrong in the repository, of which a source file was read.
fn checked() -> Undeclared {
    let (sources, concepts) = repository();
    assert!(!sources.is_empty(), "no source file was read");
    undeclared(&sources, &concepts)
}

#[test]
fn every_type_has_a_home() {
    let found = checked();
    assert!(found.types.is_empty(), "types with no home in docs/concepts.md: {:?}", found.types);
    assert!(found.duplicates.is_empty(), "type names defined twice: {:?}", found.duplicates);
}

cases! {
    every_home_names_a_type: {
        let found = checked();
        assert!(found.homes.is_empty(), "homes in docs/concepts.md that name no type: {:?}", found.homes);
    };
    every_operation_names_a_function: {
        let found = checked();
        assert!(found.operations.is_empty(),
            "operations in docs/concepts.md that name no function: {:?}", found.operations);
    };
    every_filling_has_its_shape: {
        let found = checked();
        assert!(found.malformed.is_empty(), "lines of docs/concepts.md out of their shape: {:?}", found.malformed);
    };
}

/// The lines of the files of `folder` whose names end with `ending`.
fn lines_of(folder: &Path, ending: &str) -> Vec<String> {
    let paths = std::fs::read_dir(folder).expect("a folder").map(|entry| entry.expect("an entry").path());
    let texts = paths.filter(|path| path.to_string_lossy().ends_with(ending));
    let texts = texts.map(|path| std::fs::read_to_string(path).expect("a text"));
    texts.flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>()).collect()
}

#[test]
fn every_claim_has_a_test() {
    // The claims of each concept's entry, or of the one proposed where there is none yet: each
    // `assert`, and each `run`, a story that must be able to happen. A test names those that it
    // holds.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = std::fs::read_dir(root.join("src")).expect("src/").map(|entry| entry.expect("an entry").path());
    let mut claims = BTreeSet::new();
    for folder in folders.filter(|path| path.is_dir()) {
        let accepted = lines_of(&folder, "CONCEPT.als");
        let lines = if accepted.is_empty() { lines_of(&folder, "CONCEPT.proposed.als") } else { accepted };
        let concept = folder.file_name().expect("a folder's name").to_string_lossy().into_owned();
        let named = lines.iter().filter_map(|line| line.strip_prefix("assert ").or(line.strip_prefix("run ")));
        claims.extend(named.filter_map(|claim| Some(format!("{concept}.{}", claim.split_whitespace().next()?))));
    }
    assert!(!claims.is_empty(), "no claim was read");
    let tests = lines_of(&root.join("tests/protocol"), ".rs");
    let held = tests.iter().filter_map(|line| line.trim_start().strip_prefix("// Claim: ").map(str::to_string));
    assert_eq!(held.collect::<BTreeSet<_>>(), claims, "the claims that the tests name, and those of the entries");
}

/// An entry that lists two operations: `Answer::of`, one of `Answer`'s, and `answer_all`,
/// a free function.
const OPERATIONS: &str = "\
## Answer

- home: `Answer`.
- operations:
  - `Answer::of`: builds one.
  - `answer_all`: answers every write.
";

fn operations_of(source: &str) -> BTreeSet<String> {
    undeclared(&[source.to_string()], OPERATIONS).operations
}

cases! {
    concepts_find_an_operation_in_an_impl: assert_eq!(
        operations_of("pub struct Answer; impl Answer { pub fn of() -> Self { Answer } }"),
        names(&["answer_all"])
    );
    concepts_find_a_free_function_operation:
        assert_eq!(operations_of("pub struct Answer; pub fn answer_all() {}"), names(&["Answer::of"]));
    concepts_report_an_operation_with_no_function:
        assert_eq!(operations_of("pub struct Answer;"), names(&["Answer::of", "answer_all"]));
    concepts_report_an_operation_of_another_type: assert_eq!(
        operations_of("pub struct Answer; pub struct Other; impl Other { pub fn of() {} } pub fn answer_all() {}"),
        names(&["Answer::of"])
    );
    concepts_report_a_method_named_as_a_free_function: assert_eq!(
        operations_of("pub struct Answer; impl Answer { pub fn of() {} pub fn answer_all() {} }"),
        names(&["answer_all"])
    );
    concepts_report_a_private_operation: assert_eq!(
        operations_of("pub struct Answer; impl Answer { fn of() {} } pub fn answer_all() {}"),
        names(&["Answer::of"])
    );
    concepts_report_a_test_only_operation: assert_eq!(
        operations_of("pub struct Answer; impl Answer { #[cfg(test)] pub fn of() {} } #[test] pub fn answer_all() {}"),
        names(&["Answer::of", "answer_all"])
    );
}

#[test]
fn concepts_report_a_malformed_filling() {
    let concepts = "\
## Answer

- home: `Answer`; and from now on a CTE is a relation.
- operations:
  - Answer::of builds one.
  - `answer_all`: answers every write.
    And it decides the dialect.
";
    let found = undeclared(&["pub struct Answer; pub fn answer_all() {}".to_string()], concepts);
    let malformed = names(&[
        "- home: `Answer`; and from now on a CTE is a relation.",
        "  - Answer::of builds one.",
        "    And it decides the dialect.",
    ]);
    assert_eq!(found.malformed, malformed);
}

#[test]
fn concepts_read_any_separator_row() {
    for separator in ["|---|---|---|", "| --- | --- | --- |", "|:--|:--|:--|"] {
        let concepts = format!("| Term | Defined as | Home |\n{separator}\n| answer | one per write | `Answer` |\n");
        let found = undeclared(&["struct Answer;".to_string()], &concepts);
        assert_eq!(found, Undeclared::default(), "with the separator {separator}");
    }
}
