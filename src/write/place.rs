// SPDX-License-Identifier: EUPL-1.2
//! Where a character of a text of SQL stands.

use std::fmt;

use serde::{Serialize, Serializer};

/// Where a character of a text of SQL stands: its offset, and its line and its column, both
/// from 1, counted in characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub offset: usize,
    line: usize,
    column: usize,
}

impl Place {
    /// The place of the character at `offset` in a text whose lines start at `starts`: 0,
    /// then the offset after each `\n`.
    pub fn at(starts: &[usize], offset: usize) -> Place {
        let line = starts.partition_point(|start| *start <= offset);
        Place { offset, line, column: offset - starts[line - 1] + 1 }
    }

    /// Where each line of `chars` starts, as [`Place::at`] reads them: a `\n` ends one, so a
    /// `\r` is its last column.
    pub fn starts(chars: &[char]) -> Vec<usize> {
        let ends = chars.iter().enumerate().filter(|(_, char)| **char == '\n');
        std::iter::once(0).chain(ends.map(|(at, _)| at + 1)).collect()
    }
}

impl fmt::Display for Place {
    /// `<line>:<column>`.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

impl Serialize for Place {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
