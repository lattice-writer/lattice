//! Whether a place in a Typst source is markup, code or maths, as Typst
//! reads it, and which binding each name there reads: markup at a file's
//! top level and in a content block `[…]`; code after a `#` in markup, and
//! inside the parentheses and braces code opens; maths between `$`s. A word
//! of prose is no name, so a ⌘-click on one adds a cursor and a ⌘-hold
//! leaves it plain (`super::names`).
//!
//! This is a scan, not a parse: it follows what moves between those modes
//! (brackets, strings, comments, raw text and escapes) and what binds a name
//! (`let`, a function's or closure's parameters, a `for` loop's pattern and
//! an `import`'s list), which is enough to say what a name is and which
//! binding it reads. A binding lasts to the end of the block that holds it
//! (a content block, a code block or the file), a later one of the same name
//! hiding it; parameters last to the end of their statement. Only `let`,
//! `set`, `show`, `import`, `include` and `return` run to the end of their
//! line in markup; `#if`, `#for` and `#while` end with their body, and
//! `#context` with the expression after it.

use std::ops::Range;

mod lex;

use lex::{block_comment_end, find, name_end, raw_end, skip_blank, skip_spaces, string_end};
pub(crate) use lex::{content, is_field, is_name_continue, is_name_start};

/// What Typst reads the byte at an offset as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Markup,
    Code,
    Math,
    /// A string, a comment or raw text, where no name is.
    Text,
}

/// A name a source binds, by the bytes that spell it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub name: Range<usize>,
    pub kind: Bound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    /// Defined where it is spelled: by `let`, or as a parameter or a loop's
    /// variable.
    Here,
    /// Imported from the file the string content `path` names, where it is
    /// called `original` (an `as` renames it).
    Import {
        path: Range<usize>,
        original: Range<usize>,
    },
    /// Every name the file `path` names defines (`: *`); `name` is the `*`.
    Everything { path: Range<usize> },
}

/// Typst's keywords, which name nothing.
const KEYWORDS: &[&str] = &[
    "none", "auto", "true", "false", "not", "and", "or", "let", "set", "show", "context", "if",
    "else", "for", "in", "while", "break", "continue", "return", "import", "include", "as",
];

/// The functions whose first argument, a string, names a project file.
const PATH_CALLS: &[&str] = &[
    "image",
    "bibliography",
    "read",
    "json",
    "csv",
    "yaml",
    "toml",
    "xml",
];

/// The keywords that start a statement: in markup it runs to its line's end.
const STATEMENTS: &[&str] = &["let", "set", "show", "import", "include", "return"];

pub(crate) fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
}

#[derive(Clone)]
struct Frame {
    kind: Kind,
    /// What is bound in it so far, seen to its end.
    names: Vec<Binding>,
}

#[derive(Clone)]
enum Kind {
    /// The file's top level, or a content block (`block`, which `]` ends).
    /// A `[` in its prose is text, but Typst pairs it with the next `]`
    /// (`brackets` are open), so `[a [b] c]` is one block.
    Markup {
        block: bool,
        brackets: usize,
    },
    /// A code block `{…}`.
    Code,
    /// `(…)` in code.
    Group(Group),
    /// A statement, to its line's end, a `;` or a closer it did not open;
    /// what a `let` binds is `pending` until then.
    Statement {
        pending: Vec<Binding>,
    },
    /// What a `#` embeds that is no statement: a name with the `.field`s,
    /// `(…)` and `[…]` that go on with it; `first` until its first token.
    Embedded {
        first: bool,
    },
    /// An `#if`, `#for` or `#while` in markup up to its body, and after it
    /// (`body`) an `else` or the end.
    Header {
        body: bool,
    },
    Math,
}

/// The kind of the innermost frame, without what it holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Top {
    Markup(bool),
    Code,
    Group,
    Statement,
    Embedded(bool),
    Header(bool),
    Math,
}

#[derive(Clone, Default)]
struct Group {
    role: Role,
    /// The names that make an item alone, or start it before a `:`: the
    /// names a parameter list, a closure's or a pattern binds, if the group
    /// is one. In a pattern the name after a key is the item (`(key: name)`).
    items: Vec<Binding>,
    /// After `(`, `,` or `..`: a name here starts an item.
    item_start: bool,
    /// The name an item started with, while nothing else followed it.
    candidate: Option<Range<usize>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Role {
    #[default]
    Expression,
    Parameters,
    Destructuring,
    LoopPattern,
}

/// A walk through a source from its start.
pub(crate) struct Scan<'a> {
    text: &'a str,
    state: State,
}

/// Where a scan stands, without the text it reads: kept, it resumes there
/// (`Scan::resume`).
#[derive(Clone)]
pub(crate) struct State {
    at: usize,
    frames: Vec<Frame>,
    /// Every name a `let`, a lone `for` variable or an `import` binds, and
    /// each an `import` renames with `as`, by where it is spelled. A name a
    /// parameter list or a pattern binds is known by where it stands
    /// (`at_pattern_item`), as the scan reaches it before its group ends.
    sites: Vec<Binding>,
    /// The role of the group a `(` at this offset opens.
    next_group: Option<(usize, Role)>,
    /// A `for` loop's variables, for the next block opened at this depth.
    loop_body: Option<(usize, Vec<Binding>)>,
    /// Where the string an `#include`, an `#import` or a [`PATH_CALLS`]
    /// call names a file with starts.
    path_string: Option<usize>,
    /// The last `(…)` closed, by its end, and the last name read: a `=>`
    /// right after either makes them a closure's parameters.
    closed: Option<(usize, Vec<Binding>)>,
    last_name: Option<Range<usize>>,
    /// The string, comment or raw text the scan stopped in.
    inside: Option<Range<usize>>,
}

impl std::ops::Deref for Scan<'_> {
    type Target = State;

    fn deref(&self) -> &State {
        &self.state
    }
}

impl std::ops::DerefMut for Scan<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl<'a> Scan<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let state = State {
            at: 0,
            frames: vec![Frame::new(Kind::Markup {
                block: false,
                brackets: 0,
            })],
            sites: Vec::new(),
            next_group: None,
            loop_body: None,
            path_string: None,
            closed: None,
            last_name: None,
            inside: None,
        };
        Self { text, state }
    }

    /// A scan of `text` that goes on from where `state` was taken.
    pub(crate) fn resume(text: &'a str, state: State) -> Self {
        Self { text, state }
    }

    pub(crate) fn state(&self) -> &State {
        &self.state
    }

    /// Read on up to `until`, or into the string, comment or raw text that
    /// holds it.
    pub(crate) fn run(&mut self, until: usize) {
        self.inside = None;
        let until = until.min(self.text.len());
        while self.at < until {
            match self.skipped() {
                Some((end, _)) if until < end => {
                    self.inside = Some(self.at..end);
                    return;
                }
                skipped => self.advance(skipped),
            }
        }
    }

    /// Read past what `skipped` found here, or one token.
    fn advance(&mut self, skipped: Option<(usize, bool)>) {
        match skipped {
            Some((end, comment)) => {
                self.at = end;
                if !comment {
                    self.token();
                }
            }
            None => self.step(),
        }
    }

    /// Read to the end and close what is still open, as the file's end does.
    pub(crate) fn finish(&mut self) {
        self.run(self.text.len());
        self.inside = None;
        while self.frames.len() > 1 {
            self.pop();
        }
    }

    pub(crate) fn mode(&self) -> Mode {
        match (self.inside.is_some(), self.top()) {
            (true, _) => Mode::Text,
            (_, Top::Markup(_)) => Mode::Markup,
            (_, Top::Math) => Mode::Math,
            _ => Mode::Code,
        }
    }

    /// The string, comment or raw text the scan stopped in, and whether it
    /// is the string a command names a file with.
    pub(crate) fn inside(&self) -> Option<(Range<usize>, bool)> {
        let inside = self.inside.clone()?;
        let path = self.path_string == Some(inside.start);
        Some((inside, path))
    }

    /// The binding a `let`, `for` or `import` spells at `name`.
    pub(crate) fn binding_at(&self, name: &Range<usize>) -> Option<&Binding> {
        self.sites.iter().rev().find(|site| site.name == *name)
    }

    /// Whether `name`, where the scan stands, is what a parameter list or a
    /// pattern binds: not a pattern's key, which only picks a value.
    pub(crate) fn at_pattern_item(&self, name: &Range<usize>) -> bool {
        let Kind::Group(group) = &self.frames.last().expect("the file").kind else {
            return false;
        };
        let key = group.role == Role::Destructuring && self.before_colon(name.end);
        group.role != Role::Expression && group.item_start && !key
    }

    /// Whether `name`, where the scan stands in code, is a closure's
    /// parameter: alone before a `=>`, or starting an item of a `(…)` that
    /// a `=>` follows. Only reading on to the group's end tells, as
    /// `(x) + 1` and `(x) => x` start alike.
    pub(crate) fn at_closure_parameter(&self, name: &Range<usize>) -> bool {
        let bytes = self.text.as_bytes();
        let arrow_at = |at: usize| {
            bytes
                .get(skip_spaces(bytes, at)..)
                .is_some_and(|rest| rest.starts_with(b"=>"))
        };
        if arrow_at(name.end) {
            return true;
        }
        let item = matches!(
            &self.frames.last().expect("the file").kind,
            Kind::Group(group) if group.role == Role::Expression && group.item_start
        );
        if !item {
            return false;
        }
        let depth = self.frames.len();
        let mut ahead = Scan::resume(self.text, self.state.clone());
        while ahead.frames.len() >= depth && ahead.at < bytes.len() {
            let skipped = ahead.skipped();
            ahead.advance(skipped);
        }
        ahead.frames.len() < depth && arrow_at(ahead.at)
    }

    /// Whether a `:` follows `at`, past spaces.
    fn before_colon(&self, at: usize) -> bool {
        self.text[at..]
            .trim_start_matches([' ', '\t'])
            .starts_with(':')
    }

    /// Whether the scan stands in `(…)`, where `name:` is a key.
    pub(crate) fn in_group(&self) -> bool {
        self.top() == Top::Group
    }

    /// The binding `name` reads here, if any, and the `*` imports that come
    /// before it, nearest first.
    pub(crate) fn lookup(&self, name: &str) -> (Option<&Binding>, Vec<&Binding>) {
        let mut everything = Vec::new();
        for binding in self
            .frames
            .iter()
            .rev()
            .flat_map(|frame| frame.names.iter().rev())
        {
            match binding.kind {
                Bound::Everything { .. } => everything.push(binding),
                _ if self.text[binding.name.clone()] == *name => {
                    return (Some(binding), everything);
                }
                _ => {}
            }
        }
        (None, everything)
    }

    fn top(&self) -> Top {
        match &self.frames.last().expect("the file").kind {
            Kind::Markup { block, .. } => Top::Markup(*block),
            Kind::Code => Top::Code,
            Kind::Group(_) => Top::Group,
            Kind::Statement { .. } => Top::Statement,
            Kind::Embedded { first } => Top::Embedded(*first),
            Kind::Header { body } => Top::Header(*body),
            Kind::Math => Top::Math,
        }
    }

    fn top_kind(&mut self) -> &mut Kind {
        &mut self.frames.last_mut().expect("the file").kind
    }

    /// What no mode reads into at the scan's place: a comment, a string or
    /// raw text, as where it ends and whether it is a comment.
    fn skipped(&self) -> Option<(usize, bool)> {
        let bytes = self.text.as_bytes();
        let at = self.at;
        let top = self.top();
        // A `//` after a `:` in markup is a link's (`https://…`).
        let link = matches!(top, Top::Markup(_)) && at > 0 && bytes[at - 1] == b':';
        // An expression a `#` embeds ends before a quote or a backtick,
        // which markup reads as text and raw text.
        let ended = matches!(top, Top::Embedded(false) | Top::Header(true));
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'/') && !link => {
                Some((find(bytes, at, b"\n").unwrap_or(bytes.len()), true))
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => Some((block_comment_end(bytes, at), true)),
            b'"' if !matches!(top, Top::Markup(_)) && !ended => {
                Some((string_end(bytes, at), false))
            }
            b'`' if top != Top::Math && !ended => Some((raw_end(bytes, at), false)),
            _ => None,
        }
    }

    fn step(&mut self) {
        let text = self.text;
        let bytes = text.as_bytes();
        let byte = bytes[self.at];
        match self.top() {
            Top::Markup(block) => match byte {
                b'\\' => self.at += 2,
                b'$' => {
                    self.push(Kind::Math);
                    self.at += 1;
                }
                b'[' | b']' => {
                    let Kind::Markup { brackets, .. } = self.top_kind() else {
                        unreachable!("the top is markup")
                    };
                    match (byte, *brackets) {
                        (b'[', _) => *brackets += 1,
                        (_, 0) if block => self.pop(),
                        (_, 0) => {}
                        _ => *brackets -= 1,
                    }
                    self.at += 1;
                }
                b'#' => {
                    self.at += 1;
                    self.embed();
                }
                _ => self.at += 1,
            },
            Top::Math => match byte {
                b'\\' => self.at += 2,
                b'$' => {
                    self.pop();
                    self.at += 1;
                }
                b'#' => {
                    self.at += 1;
                    self.embed();
                }
                _ => self.at += 1,
            },
            Top::Embedded(first) => {
                let after_dot = bytes[self.at - 1] == b'.';
                if (first || after_dot) && name_end(text, self.at).is_some() {
                    self.code(byte);
                } else if !first && byte == b'.' && name_end(text, self.at + 1).is_some() {
                    self.at += 1;
                } else if matches!(byte, b'(' | b'[') || (first && byte == b'{') {
                    self.open(byte);
                } else {
                    self.pop();
                }
            }
            Top::Header(true) => {
                let at = skip_spaces(bytes, self.at);
                if name_end(text, at) == Some(at + 4) && &text[at..at + 4] == "else" {
                    *self.top_kind() = Kind::Header { body: false };
                    self.at = at + 4;
                } else {
                    self.pop();
                }
            }
            Top::Header(false) => match byte {
                b'\n' => self.pop(),
                b'[' | b'{' => {
                    *self.top_kind() = Kind::Header { body: true };
                    self.open(byte);
                }
                _ => self.code(byte),
            },
            Top::Statement => match byte {
                b'\n' | b';' => {
                    self.pop();
                    self.at += 1;
                }
                // A closer it did not open ends the statement and closes
                // what holds it (`[#let x = 1]`).
                b')' | b'}' | b']' => self.pop(),
                _ => self.code(byte),
            },
            Top::Code => match byte {
                b'}' => {
                    self.pop();
                    self.at += 1;
                }
                _ => self.code(byte),
            },
            Top::Group => match byte {
                b')' => self.close_group(),
                b',' => {
                    self.confirm();
                    if let Kind::Group(group) = self.top_kind() {
                        group.item_start = true;
                    }
                    self.at += 1;
                }
                b':' => {
                    match self.top_kind() {
                        // A pattern's key picks a value; the name after it
                        // is what the item binds (`(key: name)`).
                        Kind::Group(group) if group.role == Role::Destructuring => {
                            group.candidate = None;
                            group.item_start = true;
                        }
                        _ => {
                            self.confirm();
                            self.token();
                        }
                    }
                    self.at += 1;
                }
                b'.' if bytes.get(self.at + 1) == Some(&b'.') => self.at += 2,
                _ => self.code(byte),
            },
        }
    }

    /// One token of code.
    fn code(&mut self, byte: u8) {
        let text = self.text;
        if let Some(end) = name_end(text, self.at) {
            let word = self.at..end;
            self.at = end;
            self.word(word);
            return;
        }
        let bytes = text.as_bytes();
        match byte {
            b'(' | b'[' | b'{' => self.open(byte),
            b'$' => {
                self.token();
                self.push(Kind::Math);
                self.at += 1;
            }
            b'=' if bytes.get(self.at + 1) == Some(&b'>') => self.arrow(),
            b' ' | b'\t' | b'\r' | b'\n' => self.at += 1,
            // A number and its unit (`1.5em`, `50%`) hold no name.
            b'0'..=b'9' => {
                self.token();
                self.at += bytes[self.at..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'%'))
                    .count();
            }
            _ => {
                self.token();
                self.at += 1;
            }
        }
    }

    /// A name read in code: what it binds, or the file it names.
    fn word(&mut self, word: Range<usize>) {
        let text = self.text;
        let bytes = text.as_bytes();
        let field = is_field(bytes, word.start);
        let name = &text[word.clone()];
        if let Kind::Group(group) = self.top_kind() {
            group.candidate =
                (group.item_start && !field && !is_keyword(name)).then(|| word.clone());
            group.item_start = false;
        }
        self.last_name = Some(word.clone());
        if field {
            return;
        }
        let statement = STATEMENTS.contains(&name);
        match self.top() {
            Top::Embedded(true) => match name {
                _ if statement => {
                    *self.top_kind() = Kind::Statement {
                        pending: Vec::new(),
                    }
                }
                "if" | "for" | "while" => *self.top_kind() = Kind::Header { body: false },
                // What `context` takes is read as the expression itself.
                "context" => self.at = skip_spaces(bytes, word.end),
                _ => *self.top_kind() = Kind::Embedded { first: false },
            },
            Top::Code if statement => self.push(Kind::Statement {
                pending: Vec::new(),
            }),
            _ => {}
        }
        match name {
            "let" => self.let_binding(word.end),
            "for" => self.loop_binding(word.end),
            "import" => self.import(word.end),
            "include" => {
                self.path_after(word.end, false);
            }
            _ if PATH_CALLS.contains(&name) && bytes.get(word.end) == Some(&b'(') => {
                self.path_after(word.end + 1, true);
            }
            _ => {}
        }
    }

    /// What a `let` at `after` binds: a function's name at once (its body
    /// may call it) and its parameters to the statement's end, or a value's
    /// name or pattern once the statement ends.
    fn let_binding(&mut self, after: usize) {
        let text = self.text;
        let bytes = text.as_bytes();
        let at = skip_spaces(bytes, after);
        if let Some(end) = name_end(text, at) {
            let binding = Binding {
                name: at..end,
                kind: Bound::Here,
            };
            if bytes.get(end) == Some(&b'(') {
                self.sites.push(binding.clone());
                self.scope().names.push(binding);
                self.next_group = Some((end, Role::Parameters));
            } else {
                self.bind_at_end(binding);
            }
        } else if bytes.get(at) == Some(&b'(') {
            self.next_group = Some((at, Role::Destructuring));
        }
    }

    /// A `for` at `after`: its pattern's names, for its body.
    fn loop_binding(&mut self, after: usize) {
        let text = self.text;
        let at = skip_spaces(text.as_bytes(), after);
        let mut names = Vec::new();
        if let Some(end) = name_end(text, at) {
            let binding = Binding {
                name: at..end,
                kind: Bound::Here,
            };
            self.sites.push(binding.clone());
            names.push(binding);
        } else if text.as_bytes().get(at) == Some(&b'(') {
            self.next_group = Some((at, Role::LoopPattern));
        }
        self.loop_body = Some((self.frames.len() - 1, names));
    }

    /// An `import` at `after`: the names its list binds, each from the file
    /// its path names.
    fn import(&mut self, after: usize) {
        let text = self.text;
        let bytes = text.as_bytes();
        let Some(string) = self.path_after(after, false) else {
            return;
        };
        let path = content(bytes, &string);
        let mut at = skip_spaces(bytes, string.end);
        if bytes.get(at) == Some(&b')') {
            at = skip_spaces(bytes, at + 1);
        }
        if bytes.get(at) != Some(&b':') {
            return;
        }
        at += 1;
        let mut parens = false;
        loop {
            at = if parens {
                skip_blank(bytes, at)
            } else {
                skip_spaces(bytes, at)
            };
            match bytes.get(at) {
                Some(b'(') if !parens => {
                    parens = true;
                    at += 1;
                    continue;
                }
                Some(b'*') => {
                    let binding = Binding {
                        name: at..at + 1,
                        kind: Bound::Everything { path },
                    };
                    self.scope().names.push(binding);
                    return;
                }
                _ => {}
            }
            let Some(end) = name_end(text, at) else {
                return;
            };
            let original = at..end;
            let mut name = original.clone();
            at = skip_spaces(bytes, end);
            if name_end(text, at) == Some(at + 2) && &text[at..at + 2] == "as" {
                at = skip_spaces(bytes, at + 2);
                let Some(end) = name_end(text, at) else {
                    return;
                };
                name = at..end;
                at = skip_spaces(bytes, end);
            }
            let kind = Bound::Import {
                path: path.clone(),
                original: original.clone(),
            };
            if name != original {
                // The name `as` renames opens where it is defined too, but
                // binds nothing here.
                self.sites.push(Binding {
                    name: original,
                    kind: kind.clone(),
                });
            }
            let binding = Binding { name, kind };
            self.sites.push(binding.clone());
            self.scope().names.push(binding);
            if bytes.get(at) != Some(&b',') {
                return;
            }
            at += 1;
        }
    }

    /// Note the string at `after` (past `(` when `in_call`, else past
    /// spaces and an optional `(`) as one naming a file; the string's bytes.
    fn path_after(&mut self, after: usize, in_call: bool) -> Option<Range<usize>> {
        let text = self.text;
        let bytes = text.as_bytes();
        let at = match in_call {
            true => skip_blank(bytes, after),
            false => {
                let at = skip_spaces(bytes, after);
                match bytes.get(at) {
                    Some(b'(') => skip_blank(bytes, at + 1),
                    _ => at,
                }
            }
        };
        (bytes.get(at) == Some(&b'"')).then(|| {
            self.path_string = Some(at);
            at..string_end(bytes, at)
        })
    }

    /// The `#` just read embeds code when a name or a bracket follows it;
    /// else it is a `#` in prose.
    fn embed(&mut self) {
        let embeds = matches!(
            self.text.as_bytes().get(self.at),
            Some(b'(' | b'{' | b'[' | b'"')
        ) || name_end(self.text, self.at).is_some();
        if embeds {
            self.push(Kind::Embedded { first: true });
        }
    }

    fn open(&mut self, byte: u8) {
        self.token();
        let depth = self.frames.len() - 1;
        let kind = match byte {
            b'(' => {
                let role = match self.next_group.take() {
                    Some((at, role)) if at == self.at => role,
                    _ => Role::Expression,
                };
                Kind::Group(Group {
                    role,
                    item_start: true,
                    ..Group::default()
                })
            }
            b'[' => Kind::Markup {
                block: true,
                brackets: 0,
            },
            _ => Kind::Code,
        };
        let names = match self.loop_body.take() {
            Some((at, names)) if at == depth && byte != b'(' => names,
            waiting => {
                self.loop_body = waiting;
                Vec::new()
            }
        };
        self.frames.push(Frame { kind, names });
        self.at += 1;
    }

    fn close_group(&mut self) {
        self.confirm();
        let frame = self.frames.pop().expect("a group is open");
        let Kind::Group(group) = frame.kind else {
            unreachable!("close_group closes a group")
        };
        match group.role {
            Role::Parameters => self
                .frames
                .last_mut()
                .expect("the file")
                .names
                .extend(group.items),
            Role::Destructuring => {
                for binding in group.items {
                    self.bind_at_end(binding);
                }
            }
            Role::LoopPattern => {
                if let Some((_, names)) = &mut self.loop_body {
                    names.extend(group.items);
                }
            }
            Role::Expression => self.closed = Some((self.at + 1, group.items)),
        }
        self.at += 1;
    }

    /// A `=>`: the group or name just before it is a closure's parameters,
    /// seen to the end of what holds the closure.
    fn arrow(&mut self) {
        let text = self.text;
        let bytes = text.as_bytes();
        let mut before = self.at;
        while before > 0 && matches!(bytes[before - 1], b' ' | b'\t') {
            before -= 1;
        }
        let parameters = match (&self.closed, &self.last_name) {
            (Some((end, items)), _) if *end == before => items.clone(),
            (_, Some(name)) if name.end == before => vec![Binding {
                name: name.clone(),
                kind: Bound::Here,
            }],
            _ => Vec::new(),
        };
        self.token();
        self.frames
            .last_mut()
            .expect("the file")
            .names
            .extend(parameters);
        self.at += 2;
    }

    /// The name an item of the group started with stands alone so far.
    fn confirm(&mut self) {
        if let Kind::Group(group) = self.top_kind()
            && let Some(name) = group.candidate.take()
        {
            group.items.push(Binding {
                name,
                kind: Bound::Here,
            });
        }
    }

    /// A token that is no name was read: an embedded expression is past its
    /// first, and a group's item is no lone name.
    fn token(&mut self) {
        match self.top_kind() {
            Kind::Embedded { first } => *first = false,
            Kind::Group(group) => {
                group.candidate = None;
                group.item_start = false;
            }
            _ => {}
        }
    }

    fn bind_at_end(&mut self, binding: Binding) {
        self.sites.push(binding.clone());
        match self.top_kind() {
            Kind::Statement { pending } => pending.push(binding),
            _ => self.scope().names.push(binding),
        }
    }

    /// The block whose end a `let` here lasts to.
    fn scope(&mut self) -> &mut Frame {
        self.frames
            .iter_mut()
            .rev()
            .find(|frame| matches!(frame.kind, Kind::Markup { .. } | Kind::Code))
            .expect("the file is a scope")
    }

    fn push(&mut self, kind: Kind) {
        self.frames.push(Frame::new(kind));
    }

    fn pop(&mut self) {
        if self.frames.len() == 1 {
            return;
        }
        let frame = self.frames.pop().expect("more than the file");
        if let Kind::Statement { pending } = frame.kind {
            self.scope().names.extend(pending);
        }
        if self
            .loop_body
            .as_ref()
            .is_some_and(|(depth, _)| *depth >= self.frames.len())
        {
            self.loop_body = None;
        }
    }
}

impl Frame {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            names: Vec::new(),
        }
    }
}

/// What Typst reads the byte at `offset` in `text` as.
#[cfg(test)]
pub(crate) fn mode_at(text: &str, offset: usize) -> Mode {
    let mut scan = Scan::new(text);
    scan.run(offset);
    scan.mode()
}

#[cfg(test)]
mod tests;
