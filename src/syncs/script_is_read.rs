// SPDX-License-Identifier: EUPL-1.2
//! A script is read: what it declares, and what it hides, is told to Catalog, and what Catalog says
//! of a declaration is told among the script's findings.

use crate::catalog::Catalog;
use crate::graph::Graph;
use crate::script::{Finding, Script};

/// The graph of `scripts`, as [`Graph::of`] gives it, and the catalog that their declarations give,
/// each declared in reading order by [`Catalog::declare`], its finding among its script's at its
/// place: a relation declared again, or one refused by the catalog's rule; and the targets of
/// replace writes that do not parse recorded by [`Catalog::untold`].
pub fn graph_and_catalog(mut scripts: Vec<Script>) -> (Graph, Catalog) {
    let mut catalog = Catalog::default();
    for script in &mut scripts {
        let mut found = 0;
        for (place, relation, columns, before) in std::mem::take(&mut script.declarations) {
            let finding = match catalog.declare(&relation, columns) {
                Ok(again) => again.then_some(Finding::DeclaredTwice { place, relation }),
                Err(detail) => Some(Finding::Refused { place, detail }),
            };
            if let Some(finding) = finding {
                script.findings.insert(before + found, finding);
                found += 1;
            }
        }
        catalog.untold(std::mem::take(&mut script.untold));
    }
    (Graph::of(scripts), catalog)
}
