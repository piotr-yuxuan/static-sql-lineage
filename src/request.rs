// SPDX-License-Identifier: EUPL-1.2
//! The request read from standard input, refused as a whole at its boundary, and the
//! response that answers each of its writes.

use std::io::Read;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::answer::{Answer, RefusalReason};
use crate::catalog::{Catalog, Declared};
use crate::dialect::Dialect;
use crate::relation::{Defaults, Name, RelationName, repeated};
use crate::write::Write;

/// The number of the request's and the response's format.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Protocol(u32);

impl Protocol {
    /// The protocols that this build reads.
    pub const READ: [Protocol; 1] = [Protocol(1)];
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
    /// The answer to this write, whose target is `target`, under `defaults`, against `catalog` as
    /// it stands, once what the write makes of its target is recorded; one that does not parse
    /// makes its target unknown, unless its first words make it a contribute write.
    pub fn answer(self, target: RelationName, catalog: &mut Catalog, dialect: Dialect, defaults: &[Name]) -> Answer {
        let write = Write::parsed(&self.sql, dialect).and_then(|(tree, text)| {
            Write::of(self.id.clone(), (&tree, &text), Some(&target), false, dialect, defaults.to_vec())
        });
        match write {
            Ok((write, _)) => catalog.answer(&Write { sql: self.sql, ..write }, dialect, true),
            Err(refusal) => {
                let mode = Write::mode_by_words(&dialect.tokens(&self.sql).unwrap_or_default());
                let unparsed = matches!(refusal.reason, RefusalReason::Unparsed);
                catalog.record(target, unparsed && mode != Some(false), None);
                Answer::unread(self.id, refusal)
            }
        }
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
    answers: Vec<Answer>,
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
        let protocol = value.get("protocol").ok_or("the request has no protocol")?;
        let number = protocol.as_u64().ok_or_else(|| format!("the protocol {protocol} is not an integer"))?;
        if !Protocol::READ.iter().any(|read| u64::from(read.0) == number) {
            return Err(format!("protocol {number} is not one that this build reads: {:?}", Protocol::READ));
        }
        serde_json::from_value(value).map_err(|error| format!("the request does not fit protocol {number}: {error}"))
    }

    /// The response to this request, or why it is refused as a whole.
    #[tracing::instrument(level = "info", skip_all, fields(dialect = %self.dialect, writes = self.writes.len()))]
    pub fn respond(self) -> Result<Response, String> {
        let dialect = Dialect::named(&self.dialect)?;
        let defaults = self.defaults.read(dialect)?;
        let mut catalog = Catalog::declared(&self.catalog, dialect, &defaults)?;
        let targets: Vec<RelationName> = (self.writes.iter())
            .map(|write| RelationName::read(&write.target, dialect, &defaults))
            .collect::<Result<_, _>>()?;
        if let Some(id) = repeated(self.writes.iter().map(|write| &write.id)) {
            return Err(format!("two writes have the id {id:?}"));
        }
        let answers = (self.writes.into_iter().zip(targets))
            .map(|(asked, target)| asked.answer(target, &mut catalog, dialect, &defaults))
            .collect();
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
