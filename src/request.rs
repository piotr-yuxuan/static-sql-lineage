// SPDX-License-Identifier: EUPL-1.2
//! The request read from standard input, refused as a whole at its boundary, and the
//! response that answers each of its writes.

use std::io::Read;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::Catalog;
use crate::dialect::{Defaults, Dialect};
use crate::engine::grammar::Grammar;
use crate::engine::sql::Sql;
use crate::engine::words::Words;
use crate::shared::name::{Name, RelationName};
use crate::shared::parallel::in_parallel;
use crate::shared::text::repeated;
use crate::syncs::write_is_answered::{Answered, Given};
use crate::write::{Mode, Unread, UnreadReason, Write};

/// The number of the request's and the response's format.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Protocol(u32);

impl Protocol {
    /// The protocols that this build reads.
    pub const READ: [Protocol; 1] = [Protocol(1)];

    /// The protocol of `request`, one of [`Protocol::READ`]; or why it is refused.
    pub fn of(request: &Value) -> Result<Protocol, String> {
        let protocol = request.get("protocol").ok_or("the request has no protocol")?;
        let number = protocol.as_u64().ok_or_else(|| format!("the protocol {protocol} is not an integer"))?;
        let read = Protocol::READ.into_iter().find(|read| u64::from(read.0) == number);
        read.ok_or_else(|| format!("protocol {number} is not one that this build reads: {:?}", Protocol::READ))
    }
}

/// The request's form of a relation of its catalog: its name and its columns.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    relation: String,
    columns: Vec<String>,
}

impl Declared {
    /// The catalog that `declared`, the request's, make, or why the request is refused.
    pub fn catalog(declared: &[Declared], dialect: &dyn Grammar, defaults: &[Name]) -> Result<Catalog, String> {
        let mut catalog = Catalog::default();
        for entry in declared {
            let relation = dialect.relation_spelled(&entry.relation, defaults)?;
            let columns =
                (entry.columns.iter()).map(|column| dialect.name_spelled(column)).collect::<Result<Vec<_>, _>>()?;
            if catalog.declare(&relation, columns)? {
                return Err(format!("the catalog declares {relation} twice"));
            }
        }
        Ok(catalog)
    }
}

/// The request's form of a write: its id, its target and its SQL, a query or a statement.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    id: String,
    target: String,
    sql: String,
}

impl Asked {
    /// This write as it is read before it is answered, whose target is `target`, under
    /// `defaults`, its rank left to the request. One that does not parse hides the columns of its
    /// target, unless its first words make it a contribute write.
    pub fn read(&self, target: &RelationName, dialect: &dyn Grammar, defaults: &[Name]) -> Given {
        let read = Write::parsed(&self.sql, dialect).and_then(|(tree, text, _)| {
            Write::of(self.id.clone(), &tree, &Sql::of(&text, dialect, defaults, None), Some(target))
        });
        let hides = |unread: &Unread| {
            let mode = Write::mode_by_words(&Words::read(&self.sql, dialect));
            unread.reason == UnreadReason::Unparsed && mode != Some(Mode::Contribute)
        };
        let hides = read.as_ref().is_err_and(hides);
        let read = read.map(|write| Write { sql: self.sql.clone(), ..write });
        Given { id: self.id.clone(), target: target.clone(), read, hides }
    }
}

/// One request, as it is given.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    protocol: Protocol,
    dialect: String,
    #[serde(default)]
    defaults: Defaults,
    #[serde(default)]
    catalog: Vec<Declared>,
    writes: Vec<Asked>,
}

/// One answer per write of the request, in its order.
#[derive(Serialize)]
pub struct Response {
    protocol: Protocol,
    answers: Vec<Answered>,
}

impl Request {
    /// The request that `input` holds, read up to `limit` bytes, its protocol before any
    /// other field; or why it is refused.
    pub fn read(input: impl Read, limit: u64) -> Result<Request, String> {
        let mut bytes = Vec::new();
        input.take(limit + 1).read_to_end(&mut bytes).map_err(|error| format!("the request does not read: {error}"))?;
        if bytes.len() as u64 > limit {
            return Err(format!("the request is longer than {limit} bytes"));
        }
        let text = String::from_utf8(bytes).map_err(|error| format!("the request is not UTF-8: {error}"))?;
        let value: Value = serde_json::from_str(&text).map_err(|error| format!("the request is not JSON: {error}"))?;
        let protocol = Protocol::of(&value)?.0;
        serde_json::from_value(value).map_err(|error| format!("the request does not fit protocol {protocol}: {error}"))
    }

    /// The response to this request, or why it is refused as a whole.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect, writes = self.writes.len()))]
    pub fn respond(self) -> Result<Response, String> {
        let dialect = Dialect::named(&self.dialect)?;
        let defaults = self.defaults.read(dialect)?;
        let catalog = Declared::catalog(&self.catalog, &dialect, &defaults)?;
        let targets: Vec<RelationName> = (self.writes.iter())
            .map(|write| dialect.relation_spelled(&write.target, &defaults))
            .collect::<Result<_, _>>()?;
        if let Some(id) = repeated(self.writes.iter().map(|write| &write.id)) {
            return Err(format!("two writes have the id {id:?}"));
        }
        let asked: Vec<(Asked, RelationName)> = self.writes.into_iter().zip(targets).collect();
        let given = in_parallel(&asked, |(asked, target)| asked.read(target, &dialect, &defaults));
        let answers = Answered::given(given, catalog, &dialect);
        Ok(Response { protocol: self.protocol, answers })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST: &str = r#"{"protocol": 1, "dialect": "snowflake", "writes": []}"#;

    #[test]
    fn a_request_over_the_limit_is_refused() {
        let refused = Request::read(REQUEST.as_bytes(), REQUEST.len() as u64 - 1).err();
        assert!(refused.is_some_and(|reason| reason.contains(&(REQUEST.len() - 1).to_string())));
    }

    #[test]
    fn a_request_at_the_limit_is_read() {
        assert!(Request::read(REQUEST.as_bytes(), REQUEST.len() as u64).is_ok());
    }
}
