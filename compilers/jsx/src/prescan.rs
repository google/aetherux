// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A bounded look at the raw text before the parser sees it.
//!
//! `oxc_parser` recurses on every construct that nests and has no depth limit
//! of its own, so the compile thread's stack is all that stands between a
//! deeply nested file and a stack overflow -- which aborts the process, and
//! which nothing can catch. [`crate::limits`] measures the tree after the
//! parse and cannot help. This pass scans the bytes once, before
//! `Parser::new`, and refuses a file whose text is far deeper, by any of the
//! measures below, than any program the compiler accepts.
//!
//! The scan is deliberately unaware of context: it counts tokens wherever
//! they appear, inside strings, comments and JSX text included. That is a
//! choice about false negatives, not a shortcut. A scanner that tracked
//! lexical state would have to agree with the parser about regex literals,
//! template nesting and where JSX text starts and ends, and wherever it
//! disagreed a stretch of real code would go unmeasured. Counting everything
//! can only over-count, and the over-count real files produce -- a handful
//! of unbalanced brackets in prose -- is nothing against limits set this far
//! above real code.
//!
//! The limits come from measurement. On the 64 MiB compile thread, oxc
//! 0.144 overflows at roughly these depths (unoptimised build / `-c opt`):
//! `(` 8.3K / 5.8K, `[` 7.0K / 5.8K, `{a:` 6.3K / 4.9K, `` `${ `` 7.9K /
//! 4.9K, `<a b={` 5.9K / 6.0K, `<a>` 21K / 17.5K, `Array<` 6.4K / 5.5K, `!`
//! 35K / 88K, `typeof ` 35K / 88K, `a?` 38K / 11.5K, `a=>` 17.5K / 8.7K,
//! `x=` 28K / 14.9K, `2**` 28K / 41K, `if(a)` 31K / 21K, `for(;;)` 14.5K /
//! 14.5K, `else if` 31K / 21K, `class extends` 8.7K / 7.2K. The optimised
//! build is the shallower one for most families -- inlining folds several
//! parse functions into one frame, and every level of recursion then
//! carries the larger frame -- so each limit is set from the shallower of
//! the two: four to seventeen times below it, and four to sixteen times
//! above [`crate::limits::MAX_SYNTAX_DEPTH`], so nothing that would
//! otherwise compile is refused here. `tests/limits_test.rs` feeds the
//! lethal inputs to a child process to prove the point.
//!
//! What the scan cannot do is stop a crafted file. Nesting balanced by
//! closers inside string literals is invisible to it; a file that sits near
//! several limits at once adds their stack use together; and a context-aware
//! variant would have a desynchronisation of its own to exploit. Only the
//! parser can count exactly; until it does (refactor plan T3), this is a
//! guard against generated and fuzzed input, not against an adversary.

/// Open `(`, `[` and `{` without a closer.
pub const MAX_BRACKET_DEPTH: u32 = 1024;
/// Open JSX elements without a closer.
pub const MAX_JSX_DEPTH: u32 = 2048;
/// `<` after a name -- type arguments and comparisons -- without a `>`.
pub const MAX_ANGLE_DEPTH: u32 = 1024;
/// Consecutive prefix operators: `!`, `~`, `+`, `-`, `typeof`, `new`, ...
pub const MAX_PREFIX_RUN: u32 = 2048;
/// `?` open on the path from the file level: at each bracket level, those
/// since the last `,`, `;` or statement break.
pub const MAX_CONDITIONAL_CHAIN: u32 = 2048;
/// `=>` open on the path, counted like [`MAX_CONDITIONAL_CHAIN`].
pub const MAX_ARROW_CHAIN: u32 = 1024;
/// `=` open on the path, counted like [`MAX_CONDITIONAL_CHAIN`].
pub const MAX_ASSIGNMENT_CHAIN: u32 = 2048;
/// `**` open on the path, counted like [`MAX_CONDITIONAL_CHAIN`].
pub const MAX_EXPONENT_CHAIN: u32 = 2048;
/// `else` open on the path: at each bracket level, those of the current
/// if-else chain.
pub const MAX_ELSE_CHAIN: u32 = 4096;
/// `if`, `for`, `while`, `do` and `with` open on the path: at each bracket
/// level, those since the last `;`, closed block or statement break.
pub const MAX_STATEMENT_CHAIN: u32 = 2048;

/// Which measure of the text crossed its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLimitKind {
    Bracket,
    JsxElement,
    Angle,
    PrefixOperator,
    Conditional,
    Arrow,
    Assignment,
    Exponent,
    ElseChain,
    StatementChain,
}

impl SourceLimitKind {
    /// The count this kind may reach.
    pub fn limit(self) -> u32 {
        match self {
            Self::Bracket => MAX_BRACKET_DEPTH,
            Self::JsxElement => MAX_JSX_DEPTH,
            Self::Angle => MAX_ANGLE_DEPTH,
            Self::PrefixOperator => MAX_PREFIX_RUN,
            Self::Conditional => MAX_CONDITIONAL_CHAIN,
            Self::Arrow => MAX_ARROW_CHAIN,
            Self::Assignment => MAX_ASSIGNMENT_CHAIN,
            Self::Exponent => MAX_EXPONENT_CHAIN,
            Self::ElseChain => MAX_ELSE_CHAIN,
            Self::StatementChain => MAX_STATEMENT_CHAIN,
        }
    }

    fn describe(self, count: u32) -> String {
        match self {
            Self::Bracket => format!("Brackets ('(', '[', '{{') are open {count} levels deep here"),
            Self::JsxElement => format!("JSX elements are open {count} levels deep here"),
            Self::Angle => {
                format!("'<' tokens following a name (type arguments or comparisons) are open {count} levels deep here")
            }
            Self::PrefixOperator => {
                format!("{count} prefix operators ('!', '-', 'typeof', 'new', ...) run in sequence here")
            }
            Self::Conditional => format!("{count} conditional operators ('?') are open here"),
            Self::Arrow => format!("{count} arrow functions ('=>') are open here"),
            Self::Assignment => format!("{count} assignments ('=') are open here"),
            Self::Exponent => format!("{count} exponent operators ('**') are open here"),
            Self::ElseChain => format!("{count} 'else' branches are open here"),
            Self::StatementChain => {
                format!(
                    "{count} statement keywords ('if', 'for', 'while', 'do', 'with') are open here"
                )
            }
        }
    }
}

/// The first token at which the text crossed a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceLimitViolation {
    pub kind: SourceLimitKind,
    /// The count at `offset`; always `kind.limit() + 1`.
    pub count: u32,
    /// Byte offset of the token that crossed the limit.
    pub offset: usize,
}

impl SourceLimitViolation {
    /// The one-line message for the diagnostic.
    pub fn message(&self) -> String {
        format!(
            "{}; the compiler accepts at most {}, counted in the raw text before parsing.",
            self.kind.describe(self.count),
            self.kind.limit()
        )
    }

    /// Why the limit exists, for the diagnostic's explanation.
    pub fn explanation(&self) -> String {
        format!(
            "Source files are checked for excessive delimiter and operator nesting before parsing to prevent call-stack overflow (accepted syntax nests at most {} levels). Simplify deeply nested expressions or split the file.",
            crate::limits::MAX_SYNTAX_DEPTH
        )
    }
}

/// Measures `source` against the limits; `Err` names the first token past one.
pub fn check_source(source: &str) -> Result<(), SourceLimitViolation> {
    Scanner::new(source.as_bytes()).run()
}

fn exceeds(kind: SourceLimitKind, count: u32, offset: usize) -> Result<(), SourceLimitViolation> {
    if count > kind.limit() {
        Err(SourceLimitViolation { kind, count, offset })
    } else {
        Ok(())
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80
}

fn is_ident_byte(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

/// A byte that ends an operand, after which `<` is a comparison or a type
/// argument list rather than a JSX element.
fn ends_operand(b: u8) -> bool {
    is_ident_byte(b) || b == b')' || b == b']'
}

/// The keywords the scan reacts to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keyword {
    If,
    For,
    While,
    Do,
    With,
    Else,
    Typeof,
    Void,
    Delete,
    Await,
    New,
    Yield,
    Keyof,
    Readonly,
    Class,
    Extends,
    Return,
    Case,
    Default,
    In,
    Of,
    Instanceof,
    Throw,
}

impl Keyword {
    /// The keyword `word` spells, if any. Ordinary identifiers leave through
    /// the integer match on length and end bytes; only a candidate is
    /// compared in full.
    fn of(word: &[u8]) -> Option<Self> {
        let (Some(&first), Some(&last)) = (word.first(), word.last()) else { return None };
        let candidate = match (word.len(), first, last) {
            (2, b'i', b'f') => Self::If,
            (3, b'f', b'r') => Self::For,
            (5, b'w', b'e') => Self::While,
            (2, b'd', b'o') => Self::Do,
            (4, b'w', b'h') => Self::With,
            (4, b'e', b'e') => Self::Else,
            (6, b't', b'f') => Self::Typeof,
            (4, b'v', b'd') => Self::Void,
            (6, b'd', b'e') => Self::Delete,
            (5, b'a', b't') => Self::Await,
            (3, b'n', b'w') => Self::New,
            (5, b'y', b'd') => Self::Yield,
            (5, b'k', b'f') => Self::Keyof,
            (8, b'r', b'y') => Self::Readonly,
            (5, b'c', b's') => Self::Class,
            (7, b'e', b's') => Self::Extends,
            (6, b'r', b'n') => Self::Return,
            (4, b'c', b'e') => Self::Case,
            (7, b'd', b't') => Self::Default,
            (2, b'i', b'n') => Self::In,
            (2, b'o', b'f') => Self::Of,
            (10, b'i', b'f') => Self::Instanceof,
            (5, b't', b'w') => Self::Throw,
            _ => return None,
        };
        (word == candidate.text()).then_some(candidate)
    }

    fn text(self) -> &'static [u8] {
        match self {
            Self::If => b"if",
            Self::For => b"for",
            Self::While => b"while",
            Self::Do => b"do",
            Self::With => b"with",
            Self::Else => b"else",
            Self::Typeof => b"typeof",
            Self::Void => b"void",
            Self::Delete => b"delete",
            Self::Await => b"await",
            Self::New => b"new",
            Self::Yield => b"yield",
            Self::Keyof => b"keyof",
            Self::Readonly => b"readonly",
            Self::Class => b"class",
            Self::Extends => b"extends",
            Self::Return => b"return",
            Self::Case => b"case",
            Self::Default => b"default",
            Self::In => b"in",
            Self::Of => b"of",
            Self::Instanceof => b"instanceof",
            Self::Throw => b"throw",
        }
    }

    /// Heads a statement that nests the one after it.
    fn heads_statement(self) -> bool {
        matches!(self, Self::If | Self::For | Self::While | Self::Do | Self::With)
    }

    /// Nests its operand the way a prefix operator does.
    fn is_prefix(self) -> bool {
        matches!(
            self,
            Self::Typeof
                | Self::Void
                | Self::Delete
                | Self::Await
                | Self::New
                | Self::Yield
                | Self::Keyof
                | Self::Readonly
                | Self::Class
                | Self::Extends
        )
    }

    /// An expression -- so a JSX element -- may follow.
    fn opens_expression(self) -> bool {
        matches!(
            self,
            Self::Return
                | Self::Case
                | Self::Default
                | Self::Do
                | Self::Else
                | Self::In
                | Self::Of
                | Self::Typeof
                | Self::Instanceof
                | Self::New
                | Self::Delete
                | Self::Void
                | Self::Throw
                | Self::Yield
                | Self::Await
                | Self::Extends
        )
    }
}

/// The chains open at one bracket level: tokens counted since the separator
/// that last closed them.
#[derive(Clone, Copy, Default)]
struct Chains {
    conditional: u32,
    arrow: u32,
    assignment: u32,
    exponent: u32,
    else_chain: u32,
    statement: u32,
}

impl Chains {
    fn plus(self, other: Chains) -> Chains {
        Chains {
            conditional: self.conditional + other.conditional,
            arrow: self.arrow + other.arrow,
            assignment: self.assignment + other.assignment,
            exponent: self.exponent + other.exponent,
            else_chain: self.else_chain + other.else_chain,
            statement: self.statement + other.statement,
        }
    }
}

/// One bracket level. A `(`, `[` or `{` starts a level and its closer
/// returns to the enclosing one, counts intact, so `a ? f(x, y) : b ? ...`
/// is measured as the chain it is. `own` is what the level itself has
/// opened; `base` is what every enclosing level had open when this one
/// started, so `base + own` is the count along the whole path from the file
/// level to here -- the depth the parser is at, not the depth since the last
/// bracket. A separator resets `own` only: what the enclosing levels opened
/// is still open.
#[derive(Clone, Copy, Default)]
struct Level {
    base: Chains,
    own: Chains,
    /// The level's `(` followed `if`, `for`, `while` or `with`: a statement
    /// header, whose `)` is followed by the statement it nests.
    header: bool,
}

impl Level {
    fn total(&self) -> Chains {
        self.base.plus(self.own)
    }
}

/// What one byte means to the scan. Identifier, whitespace and plain runs
/// are skipped in tight loops; only the punctuation the measures use goes
/// through the dispatch below, which keeps the cost near a memchr rather than
/// a jump table per byte.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Space, tab, carriage return, vertical tab, form feed.
    Space,
    Newline,
    /// Letters, digits, `_`, `$` and every non-ASCII byte.
    Ident,
    /// Punctuation the measures do not use: `.`, `:`, quotes, `&`, `|`, ...
    Plain,
    /// `( [ { ) ] } ; , < > / ? = * ! ~ + -`
    Punct,
}

const fn classify(b: u8) -> Class {
    match b {
        b' ' | b'\t' | b'\r' | 0x0B | 0x0C => Class::Space,
        b'\n' => Class::Newline,
        b'(' | b'[' | b'{' | b')' | b']' | b'}' | b';' | b',' | b'<' | b'>' | b'/' | b'?'
        | b'=' | b'*' | b'!' | b'~' | b'+' | b'-' => Class::Punct,
        _ if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80 => Class::Ident,
        _ => Class::Plain,
    }
}

const CLASS: [Class; 256] = {
    let mut table = [Class::Plain; 256];
    let mut b = 0;
    while b < 256 {
        table[b] = classify(b as u8);
        b += 1;
    }
    table
};

fn is_quote(b: u8) -> bool {
    matches!(b, b'"' | b'\'' | b'`')
}

struct Scanner<'a> {
    bytes: &'a [u8],
    /// Never empty; the first entry is the file level.
    levels: Vec<Level>,
    jsx_depth: u32,
    angle_depth: u32,
    prefix_run: u32,
    /// The previous byte outside whitespace; 0 at the start of the file.
    prev: u8,
    /// The keyword the previous token was, if it was one.
    prev_keyword: Option<Keyword>,
    /// Whether the previous token was the `)` of a statement header.
    prev_closed_header: bool,
    /// Whether a newline separates the previous token from the next.
    after_newline: bool,
}

impl<'a> Scanner<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            levels: vec![Level::default()],
            jsx_depth: 0,
            angle_depth: 0,
            prefix_run: 0,
            prev: 0,
            prev_keyword: None,
            prev_closed_header: false,
            after_newline: false,
        }
    }

    fn top(&mut self) -> &mut Level {
        if self.levels.is_empty() {
            self.levels.push(Level::default());
        }
        let last = self.levels.len() - 1;
        &mut self.levels[last]
    }

    /// One pass over the bytes. Every byte goes through the same straight
    /// line -- classify, note whether a word is open -- and the only branches
    /// that depend on the text are the two events, a word ending and a
    /// measured punctuation byte. (A version with an inner loop per run of
    /// spaces or letters spent most of its time on mispredicted loop exits;
    /// this shape is twice as fast on real routes.)
    fn run(mut self) -> Result<(), SourceLimitViolation> {
        let bytes = self.bytes;
        let n = bytes.len();
        // Start of the word being read, or `usize::MAX` outside one.
        let mut word_start = usize::MAX;
        let mut i = 0;
        while i < n {
            let b = bytes[i];
            let class = CLASS[b as usize];
            if class == Class::Ident {
                if word_start == usize::MAX {
                    word_start = i;
                }
            } else {
                if word_start != usize::MAX {
                    self.end_word(&bytes[word_start..i], word_start)?;
                    word_start = usize::MAX;
                }
                if class == Class::Punct {
                    let next = if i + 1 < n { bytes[i + 1] } else { 0 };
                    self.punct(b, next, i)?;
                    self.prev = b;
                    self.prev_keyword = None;
                    self.after_newline = false;
                } else if class == Class::Plain {
                    self.prev = b;
                    self.prev_keyword = None;
                    self.prev_closed_header = false;
                    self.after_newline = false;
                    self.prefix_run = 0;
                } else if class == Class::Newline {
                    self.newline(&bytes[i + 1..]);
                }
            }
            i += 1;
        }
        if word_start != usize::MAX {
            self.end_word(&bytes[word_start..], word_start)?;
        }
        Ok(())
    }

    /// The identifier-class run `word` (a name, a keyword or a number) at
    /// `start` has ended; `self.prev` is still the byte before it.
    fn end_word(&mut self, word: &[u8], start: usize) -> Result<(), SourceLimitViolation> {
        let keyword = Keyword::of(word);
        self.word(keyword, start)?;
        self.prev = word.last().copied().unwrap_or(self.prev);
        self.prev_keyword = keyword;
        self.prev_closed_header = false;
        self.after_newline = false;
        Ok(())
    }

    /// The keyword effects of one word at `start`.
    fn word(&mut self, keyword: Option<Keyword>, start: usize) -> Result<(), SourceLimitViolation> {
        use SourceLimitKind::*;
        match keyword {
            // In code `else` follows `}`, `;`, `)` or a line break; in prose
            // it follows a word on the same line, and a file's prose must not
            // add up.
            Some(Keyword::Else)
                if self.after_newline || matches!(self.prev, b'}' | b';' | b')') =>
            {
                let top = self.top();
                top.own.else_chain += 1;
                let count = top.total().else_chain;
                exceeds(ElseChain, count, start)?;
                self.prefix_run = 0;
            }
            Some(keyword) if keyword.heads_statement() => {
                // An `if` that does not continue an `else` starts a new chain
                // of them; the `else` keywords of separate statements in one
                // block are not nested in each other.
                if keyword == Keyword::If && self.prev_keyword != Some(Keyword::Else) {
                    self.top().own.else_chain = 0;
                }
                let top = self.top();
                top.own.statement += 1;
                let count = top.total().statement;
                exceeds(StatementChain, count, start)?;
                self.prefix_run = 0;
            }
            Some(keyword) if keyword.is_prefix() => {
                self.prefix_run += 1;
                exceeds(PrefixOperator, self.prefix_run, start)?;
            }
            _ => self.prefix_run = 0,
        }
        Ok(())
    }

    /// A newline. It ends a statement -- and so the chains open at this
    /// level -- when automatic semicolon insertion would: the token before it
    /// can end an expression and the token after it cannot continue one. A
    /// line break inside an expression, after a statement header or after a
    /// keyword changes nothing about the nesting, so an operator, an opener,
    /// a header's `)` or a keyword before the break keeps every count.
    /// `rest` is the text after the newline.
    fn newline(&mut self, rest: &[u8]) {
        let can_end = !self.prev_closed_header
            && self.prev_keyword.is_none()
            && (ends_operand(self.prev) || self.prev == b'}' || is_quote(self.prev));
        if can_end {
            let next = rest
                .iter()
                .copied()
                .find(|&b| !matches!(b, b' ' | b'\t' | b'\r' | 0x0B | 0x0C))
                .unwrap_or(0);
            if is_ident_byte(next) || is_quote(next) {
                let own = &mut self.top().own;
                own.conditional = 0;
                own.arrow = 0;
                own.assignment = 0;
                own.exponent = 0;
                own.statement = 0;
            }
        }
        self.after_newline = true;
    }

    /// One byte of measured punctuation at `i`, with the byte after it (0 at
    /// the end of the file).
    fn punct(&mut self, b: u8, next: u8, i: usize) -> Result<(), SourceLimitViolation> {
        use SourceLimitKind::*;
        self.prev_closed_header = false;
        match b {
            b'(' | b'[' | b'{' => {
                let header = b == b'('
                    && matches!(
                        self.prev_keyword,
                        Some(Keyword::If | Keyword::For | Keyword::While | Keyword::With)
                    );
                let base = self.top().total();
                self.levels.push(Level { base, own: Chains::default(), header });
                exceeds(Bracket, (self.levels.len() - 1) as u32, i)?;
                self.prefix_run = 0;
            }
            b')' | b']' | b'}' => {
                let closed = if self.levels.len() > 1 { self.levels.pop() } else { None };
                if b == b'}' {
                    // A block ended; the statement that owned it is complete.
                    self.top().own.statement = 0;
                }
                self.prefix_run = 0;
                self.prev_closed_header = b == b')' && closed.is_some_and(|level| level.header);
            }
            b';' => {
                let own = &mut self.top().own;
                // `else` survives: `if (a) x; else if (b) y; else ...` is one chain.
                *own = Chains { else_chain: own.else_chain, ..Chains::default() };
                self.prefix_run = 0;
            }
            b',' => {
                let own = &mut self.top().own;
                own.conditional = 0;
                own.arrow = 0;
                own.assignment = 0;
                own.exponent = 0;
                self.prefix_run = 0;
            }
            b'<' => {
                if next == b'/' {
                    self.jsx_depth = self.jsx_depth.saturating_sub(1);
                } else if next == b'>' || is_ident_start(next) {
                    let opens_expression = self.prev_keyword.is_some_and(Keyword::opens_expression);
                    if opens_expression || !ends_operand(self.prev) {
                        self.jsx_depth += 1;
                        exceeds(JsxElement, self.jsx_depth, i)?;
                    } else {
                        self.angle_depth += 1;
                        exceeds(Angle, self.angle_depth, i)?;
                    }
                }
                self.prefix_run = 0;
            }
            b'>' => {
                if self.prev != b'=' {
                    self.angle_depth = self.angle_depth.saturating_sub(1);
                }
                self.prefix_run = 0;
            }
            b'/' => {
                if next == b'>' {
                    self.jsx_depth = self.jsx_depth.saturating_sub(1);
                }
                self.prefix_run = 0;
            }
            b'?' => {
                // Not `?.`, not `??`.
                if next != b'.' && next != b'?' && self.prev != b'?' {
                    let top = self.top();
                    top.own.conditional += 1;
                    let count = top.total().conditional;
                    exceeds(Conditional, count, i)?;
                }
                self.prefix_run = 0;
            }
            b'=' => {
                if next == b'>' {
                    let top = self.top();
                    top.own.arrow += 1;
                    let count = top.total().arrow;
                    exceeds(Arrow, count, i)?;
                } else if next != b'='
                    && !matches!(self.prev, b'=' | b'!' | b'<' | b'>')
                    && !matches!(next, b'"' | b'\'' | b'{')
                {
                    // Not `==`, `!=`, `<=`, `>=`; not a JSX attribute value.
                    let top = self.top();
                    top.own.assignment += 1;
                    let count = top.total().assignment;
                    exceeds(Assignment, count, i)?;
                }
                self.prefix_run = 0;
            }
            b'*' => {
                if next == b'*' && self.prev != b'*' {
                    let top = self.top();
                    top.own.exponent += 1;
                    let count = top.total().exponent;
                    exceeds(Exponent, count, i)?;
                }
                self.prefix_run = 0;
            }
            b'!' | b'~' | b'+' | b'-' => {
                self.prefix_run += 1;
                exceeds(PrefixOperator, self.prefix_run, i)?;
            }
            _ => self.prefix_run = 0,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(source: &str) -> Option<SourceLimitKind> {
        check_source(source).err().map(|v| v.kind)
    }

    /// `unit` repeated `limit` times passes; once more fails as `expected`,
    /// with the count and the offset of the token that crossed, which sits
    /// `token_at` bytes into its unit.
    fn boundary(unit: &str, token_at: usize, expected: SourceLimitKind) {
        let limit = expected.limit() as usize;
        let inside = unit.repeat(limit);
        assert_eq!(check_source(&inside), Ok(()), "{expected:?}: {limit} x {unit:?} should pass");
        let outside = unit.repeat(limit + 1);
        let err = check_source(&outside).expect_err("one more should fail");
        assert_eq!(err.kind, expected, "{unit:?}");
        assert_eq!(err.count, expected.limit() + 1, "{unit:?}");
        assert_eq!(
            err.offset,
            unit.len() * limit + token_at,
            "{unit:?}: offset of the crossing token"
        );
    }

    #[test]
    fn every_measure_has_an_exact_boundary() {
        boundary("(", 0, SourceLimitKind::Bracket);
        boundary("[", 0, SourceLimitKind::Bracket);
        boundary("{a:", 0, SourceLimitKind::Bracket);
        boundary("<a>", 0, SourceLimitKind::JsxElement);
        boundary("<>", 0, SourceLimitKind::JsxElement);
        boundary("a<b ", 1, SourceLimitKind::Angle);
        boundary("!", 0, SourceLimitKind::PrefixOperator);
        boundary("- ", 0, SourceLimitKind::PrefixOperator);
        boundary("typeof ", 0, SourceLimitKind::PrefixOperator);
        boundary("a?", 1, SourceLimitKind::Conditional);
        boundary("a ? b : ", 2, SourceLimitKind::Conditional);
        boundary("()=>", 2, SourceLimitKind::Arrow);
        boundary("x=", 1, SourceLimitKind::Assignment);
        boundary("2**", 1, SourceLimitKind::Exponent);
        boundary("}else", 1, SourceLimitKind::ElseChain);
        boundary("if(a)", 0, SourceLimitKind::StatementChain);
        boundary("for(;;)", 0, SourceLimitKind::StatementChain);
    }

    #[test]
    fn the_message_names_the_count_and_the_limit() {
        let err = check_source(&"(".repeat(MAX_BRACKET_DEPTH as usize + 1)).expect_err("too deep");
        assert!(err.message().contains("1025 levels deep"), "{}", err.message());
        assert!(err.message().contains("at most 1024"), "{}", err.message());
        assert!(err.explanation().contains("256 levels"), "{}", err.explanation());
    }

    #[test]
    fn closers_return_to_the_enclosing_level() {
        // Balanced brackets never accumulate ...
        assert_eq!(kind(&"()".repeat(100_000)), None);
        assert_eq!(kind(&"[{()}]".repeat(100_000)), None);
        // ... and the chain counters of the enclosing level survive a child.
        let calls = "a?f(x, y):".repeat(MAX_CONDITIONAL_CHAIN as usize + 1);
        assert_eq!(kind(&calls), Some(SourceLimitKind::Conditional));
        let commas_inside = "a ? (b, c) : ".repeat(MAX_CONDITIONAL_CHAIN as usize + 1);
        assert_eq!(kind(&commas_inside), Some(SourceLimitKind::Conditional));
        // Stray closers at the file level are ignored rather than underflowing.
        assert_eq!(kind(&")))]]]}}}(".repeat(1000)), None);
    }

    #[test]
    fn separators_reset_the_chains_at_their_own_level() {
        assert_eq!(kind(&"a?b:c, ".repeat(100_000)), None);
        assert_eq!(kind(&"a?b:c; ".repeat(100_000)), None);
        assert_eq!(kind(&"x => 1, ".repeat(100_000)), None);
        assert_eq!(kind(&"const x = 1\n".repeat(100_000)), None);
        assert_eq!(kind(&"x = 2 ** 3;".repeat(100_000)), None);
        assert_eq!(kind(&"if (a) { b() }\n".repeat(100_000)), None);
        assert_eq!(kind(&"if (a) b();\n".repeat(100_000)), None);
        // A `;` does not end an else chain ...
        let chain = "if(a)x;".to_owned() + &"else if(a)x;".repeat(MAX_ELSE_CHAIN as usize + 1);
        assert_eq!(kind(&chain), Some(SourceLimitKind::ElseChain));
        // ... but a closing brace discards the chain of the block it closes.
        assert_eq!(kind(&"if(a){;else;else;else}".repeat(100_000)), None);
    }

    #[test]
    fn tokens_that_merely_resemble_the_measured_ones_are_not_counted() {
        assert_eq!(kind(&"a?.b".repeat(100_000)), None);
        assert_eq!(kind(&"a??b".repeat(100_000)), None);
        assert_eq!(kind(&"a==b".repeat(100_000)), None);
        assert_eq!(kind(&"a===b".repeat(100_000)), None);
        assert_eq!(kind(&"a!=b".repeat(100_000)), None);
        assert_eq!(kind(&"a<=b".repeat(100_000)), None);
        assert_eq!(kind(&"a>=b".repeat(100_000)), None);
        assert_eq!(kind(&"a*b".repeat(100_000)), None);
        // JSX attribute values are not assignments.
        assert_eq!(kind(&"<a b=\"1\" c='2' d={3} />".repeat(100_000)), None);
        // Type arguments close; comparisons come with their opposites.
        assert_eq!(kind(&"Array<Map<string, number>>".repeat(100_000)), None);
        assert_eq!(kind(&"a < b && c > d;".repeat(100_000)), None);
    }

    #[test]
    fn jsx_is_told_from_type_arguments_by_what_precedes_it() {
        // An element may follow a keyword, a punctuator or the start of the file.
        assert_eq!(
            kind(&"return <a>".repeat(MAX_JSX_DEPTH as usize + 1)),
            Some(SourceLimitKind::JsxElement)
        );
        assert_eq!(
            kind(&"(<a>)".repeat(MAX_JSX_DEPTH as usize + 1)),
            Some(SourceLimitKind::JsxElement)
        );
        assert_eq!(
            kind(&"&& <a>".repeat(MAX_JSX_DEPTH as usize + 1)),
            Some(SourceLimitKind::JsxElement)
        );
        // After a name it is a type argument list or a comparison, never JSX.
        assert_eq!(kind(&"foo<a>".repeat(MAX_JSX_DEPTH as usize + 1)), None);
        // Elements close by end tag and by self-closing.
        assert_eq!(kind(&"<a><b/></a>".repeat(100_000)), None);
        assert_eq!(kind(&"<a>text <b>x</b></a>".repeat(100_000)), None);
    }

    #[test]
    fn prefix_runs_end_at_the_first_operand() {
        assert_eq!(kind(&"!!x ".repeat(100_000)), None);
        assert_eq!(kind(&"typeof new x, ".repeat(100_000)), None);
        assert_eq!(
            kind(
                &"// ------------------------------------------------------------------------\n"
                    .repeat(10_000)
            ),
            None
        );
        assert_eq!(kind(&"class A extends B {}\n".repeat(100_000)), None);
        // `- - - 1` nests as deeply as `!!!!1`; whitespace does not end a run.
        assert_eq!(
            kind(&"- ".repeat(MAX_PREFIX_RUN as usize + 1)),
            Some(SourceLimitKind::PrefixOperator)
        );
        assert_eq!(
            kind(&"class extends ".repeat(MAX_PREFIX_RUN as usize / 2 + 1)),
            Some(SourceLimitKind::PrefixOperator)
        );
    }

    #[test]
    fn prose_and_string_contents_do_not_add_up() {
        // Every measured token appears in this prose; none of them accumulates
        // across lines, whatever the file's length.
        let prose = "<Text>Why? Because (as you know) it's a [very] {odd} thing -- if not else, then what? a => b, x = y ** 2</Text>\n";
        assert_eq!(kind(&prose.repeat(20_000)), None);
        let strings = "const s = \"(x) ?? => = ** if for while else x <a> typeof\";\n";
        assert_eq!(kind(&strings.repeat(20_000)), None);
        // Unbalanced brackets in strings do count -- that is the choice this
        // module makes -- so a file gets a few hundred of them, not thousands.
        assert_eq!(kind(&"const t = ':( :( :(';\n".repeat(300)), None);
        assert_eq!(kind(&"const t = ':( :( :(';\n".repeat(400)), Some(SourceLimitKind::Bracket));
    }

    #[test]
    fn non_ascii_is_identifier_text() {
        assert_eq!(kind(&"const ñame = '日本語'; <Text>{ñame}</Text>\n".repeat(20_000)), None);
        // A `<` after a non-ASCII name is a comparison, not JSX.
        assert_eq!(
            kind(&"ñ<b ".repeat(MAX_ANGLE_DEPTH as usize + 1)),
            Some(SourceLimitKind::Angle)
        );
    }

    #[test]
    fn chains_add_up_along_the_path_not_per_bracket_level() {
        // A bracket does not grant a fresh budget: what the enclosing levels
        // opened is still open. Four levels of a quarter each pass; a fifth
        // crosses, though no single level holds more than a quarter.
        let quarter = "a?".repeat(MAX_CONDITIONAL_CHAIN as usize / 4) + "f(x, ";
        assert_eq!(kind(&quarter.repeat(4)), None);
        assert_eq!(kind(&quarter.repeat(5)), Some(SourceLimitKind::Conditional));
        // Statements nested through blocks on one line ...
        let two_ifs_and_a_block = "if(a)if(a){";
        assert_eq!(kind(&two_ifs_and_a_block.repeat(MAX_STATEMENT_CHAIN as usize / 2)), None);
        assert_eq!(
            kind(&two_ifs_and_a_block.repeat(MAX_STATEMENT_CHAIN as usize / 2 + 1)),
            Some(SourceLimitKind::StatementChain)
        );
        // ... and else branches nested through blocks. Eight per block, so
        // the blocks stay below the bracket limit: the `(` of an `if` header
        // inside 1024 open braces would be the 1025th bracket.
        let eight_elses_and_a_block = "if(a)x;else if(a)x;else if(a)x;else if(a)x;else if(a)x;else if(a)x;else if(a)x;else if(a)x;else{";
        assert_eq!(kind(&eight_elses_and_a_block.repeat(MAX_ELSE_CHAIN as usize / 8)), None);
        assert_eq!(
            kind(&eight_elses_and_a_block.repeat(MAX_ELSE_CHAIN as usize / 8 + 1)),
            Some(SourceLimitKind::ElseChain)
        );
    }

    #[test]
    fn a_line_break_ends_a_statement_only_where_a_semicolon_would_be_inserted() {
        // Semicolon-less style: a line that ends in an operand followed by a
        // line that starts with one is a statement boundary ...
        assert_eq!(kind(&"x = 1\n".repeat(100_000)), None);
        assert_eq!(kind(&"export const A = 'a'\n".repeat(100_000)), None);
        assert_eq!(kind(&"if (a) f()\n".repeat(100_000)), None);
        assert_eq!(kind(&"a ? b : c\n".repeat(100_000)), None);
        assert_eq!(kind(&"x => y\n".repeat(100_000)), None);
        // ... but a break after an operator, a keyword or a statement header
        // continues the statement, whatever the indentation.
        assert_eq!(
            kind(&"x =\n  ".repeat(MAX_ASSIGNMENT_CHAIN as usize + 1)),
            Some(SourceLimitKind::Assignment)
        );
        assert_eq!(
            kind(&"x = y\n  = ".repeat(MAX_ASSIGNMENT_CHAIN as usize + 1)),
            Some(SourceLimitKind::Assignment)
        );
        assert_eq!(
            kind(&"2 **\n".repeat(MAX_EXPONENT_CHAIN as usize + 1)),
            Some(SourceLimitKind::Exponent)
        );
        assert_eq!(
            kind(&"a ?\n".repeat(MAX_CONDITIONAL_CHAIN as usize + 1)),
            Some(SourceLimitKind::Conditional)
        );
        assert_eq!(
            kind(&"if (a)\n".repeat(MAX_STATEMENT_CHAIN as usize + 1)),
            Some(SourceLimitKind::StatementChain)
        );
        assert_eq!(
            kind(&"while (a)\n  ".repeat(MAX_STATEMENT_CHAIN as usize + 1)),
            Some(SourceLimitKind::StatementChain)
        );
        assert_eq!(
            kind(&"typeof\n".repeat(MAX_PREFIX_RUN as usize + 1)),
            Some(SourceLimitKind::PrefixOperator)
        );
        // An else chain written one branch per line is one chain.
        let chain =
            "if (a) x\n".to_owned() + &"else if (a) x\n".repeat(MAX_ELSE_CHAIN as usize + 1);
        assert_eq!(kind(&chain), Some(SourceLimitKind::ElseChain));
    }

    #[test]
    fn separate_if_statements_do_not_add_up_as_one_else_chain() {
        assert_eq!(kind(&"if (a) x; else y; ".repeat(100_000)), None);
        assert_eq!(kind(&"if (a) { x } else { y }\n".repeat(100_000)), None);
        assert_eq!(kind(&"if (a) x\nelse y\n".repeat(100_000)), None);
    }

    #[test]
    fn the_empty_file_and_whitespace_pass() {
        assert_eq!(check_source(""), Ok(()));
        assert_eq!(check_source(" \n\t\r\n"), Ok(()));
    }
}
