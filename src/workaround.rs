// SPDX-License-Identifier: EUPL-1.2
//! The workarounds written since R26 for polyglot-sql's faults: a function each, naming
//! its faults, their issues if any and their rows of `tests/engine.rs`, whose reasons name
//! it back. Each changes nothing where its faults do not occur and keeps every place; where
//! it cannot be exact, the answer keeps a gap, or the engine's refusal.

use polyglot_sql::{Token, TokenType};

use crate::script::blank;

/// Every comment of `chars`, whose tokens are `tokens`, as spaces by [`blank`]: the
/// characters between tokens and after the last, a text of no token left as it is, and
/// each `Hint` token, which polyglot-sql makes of every `/*+ ... */`. No comment bears on
/// lineage, and two faults go, in every dialect: a `/*+ ... */` in an expression or after
/// a column refused, "Unexpected token: Hint" (row `hint_in_an_expression`); a qualified
/// `*` on a line after a comment analysed as one projection `*`, which names no column
/// (row `qualified_star_after_a_comment`).
pub fn uncommented(chars: &mut [char], tokens: &[Token]) {
    let mut from = 0;
    for token in tokens {
        let hint = token.token_type == TokenType::Hint;
        blank(chars, from..if hint { token.span.end } else { token.span.start });
        from = token.span.end;
    }
    blank(chars, from..if tokens.is_empty() { 0 } else { chars.len() });
}
