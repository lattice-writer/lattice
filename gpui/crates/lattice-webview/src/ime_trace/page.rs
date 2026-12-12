//! The page's own side of the trace: what an island page's editor did while
//! the input method composed (`gpui/islands/shared/ime-trace.ts`), its
//! composition and input events and each change to the editor's DOM, posted
//! as `island:ime-trace` records of lengths, offsets and node kinds.
//!
//! Each line is written here from a record's typed fields alone, so a field
//! this does not know never reaches the log, and a string does only when it
//! is shaped like a name the page's code gives (a tag, a class, an attribute
//! or an input type), else as `?`. A code block's `language-…` class is
//! named after what the writer typed after its fence, so it is logged as
//! `language-*`.

use std::fmt;

use serde::Deserialize;
use serde_json::Value;

use super::{emit, enabled};

/// The longest name logged as it is.
const MAX_NAME: usize = 48;
/// The most nodes on each side of one change, and classes of one node,
/// that are logged.
const MAX_LISTED: usize = 8;

/// Log the records the island named `island` posted, if the trace is on.
pub(crate) fn log(island: &str, payload: &Value) {
    if !enabled() {
        return;
    }
    for line in lines(island, payload) {
        emit(format_args!("{line}"));
    }
}

/// The lines `payload`'s records make, in order.
fn lines(island: &str, payload: &Value) -> Vec<String> {
    let island = name(island);
    let Some(records) = payload.get("records").and_then(Value::as_array) else {
        return Vec::new();
    };
    records
        .iter()
        .map(|record| match Record::deserialize(record) {
            Ok(record) => format!("page {island} {record}"),
            // Never the error: it can quote the value it could not read.
            Err(_) => format!("page {island} record not read"),
        })
        .collect()
}

/// One record: its number and time in the page (milliseconds since it
/// loaded), and what happened.
#[derive(Deserialize)]
struct Record {
    seq: u64,
    at: f64,
    #[serde(flatten)]
    event: Event,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum Event {
    Compositionstart(Composition),
    Compositionupdate(Composition),
    Compositionend(Composition),
    Beforeinput(Input),
    Input(Input),
    ChildList(ChildChange),
    CharacterData(TextChange),
    Attributes(AttributeChange),
    Settled(Settled),
    Cut { dropped: u32 },
}

#[derive(Deserialize)]
struct Composition {
    /// The event's `data`, as its length in UTF-16 units.
    data: u32,
    caret: Option<Caret>,
}

#[derive(Deserialize)]
struct Input {
    /// The event's `inputType`.
    input: String,
    /// The event's `data`, as its length in UTF-16 units.
    data: Option<u32>,
    composing: bool,
    caret: Option<Caret>,
}

/// Nodes taken out of and put into `target`.
#[derive(Deserialize)]
struct ChildChange {
    target: Node,
    depth: Option<u32>,
    #[serde(default)]
    removed: Vec<Node>,
    #[serde(default)]
    added: Vec<Node>,
    /// The nodes past the ones listed, on both sides.
    #[serde(default)]
    more: u32,
}

/// A text node changed from `old` UTF-16 units to the length its kind shows.
#[derive(Deserialize)]
struct TextChange {
    target: Node,
    depth: Option<u32>,
    old: u32,
}

#[derive(Deserialize)]
struct AttributeChange {
    target: Node,
    depth: Option<u32>,
    attribute: String,
}

/// A while after the commit: the caret, and whether the text node the
/// marked text was last seen in is still in the editor (`None`: it was
/// never seen in one).
#[derive(Deserialize)]
struct Settled {
    caret: Option<Caret>,
    kept: Option<bool>,
}

/// The selection's anchor: its node, its offset there, and the UTF-16 units
/// of the editor's text before it.
#[derive(Deserialize)]
struct Caret {
    node: Node,
    offset: u32,
    position: u32,
}

/// A node by its kind: `#text` with its length, or a tag with its classes.
#[derive(Deserialize)]
struct Node {
    node: String,
    #[serde(default)]
    classes: Vec<String>,
    length: Option<u32>,
    /// `contenteditable="false"`: a widget, not text.
    #[serde(default)]
    uneditable: bool,
    /// It is, or holds, the text node the marked text was last seen in.
    #[serde(default)]
    composing: bool,
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{} +{:.1}ms ", self.seq, self.at)?;
        match &self.event {
            Event::Compositionstart(event) => write!(f, "compositionstart {event}"),
            Event::Compositionupdate(event) => write!(f, "compositionupdate {event}"),
            Event::Compositionend(event) => write!(f, "compositionend {event}"),
            Event::Beforeinput(event) => write!(f, "beforeinput {event}"),
            Event::Input(event) => write!(f, "input {event}"),
            Event::ChildList(change) => write!(f, "childList {change}"),
            Event::CharacterData(change) => write!(f, "characterData {change}"),
            Event::Attributes(change) => write!(f, "attributes {change}"),
            Event::Settled(settled) => write!(f, "settled {settled}"),
            Event::Cut { dropped } => write!(f, "cut dropped={dropped}"),
        }
    }
}

impl fmt::Display for Composition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "data={} caret={}", self.data, caret(self.caret.as_ref()))
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "inputType={} data={} composing={} caret={}",
            name(&self.input),
            self.data
                .map_or_else(|| "none".to_string(), |data| data.to_string()),
            self.composing,
            caret(self.caret.as_ref())
        )
    }
}

impl fmt::Display for ChildChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "target={} depth={} removed=[{}] added=[{}]",
            self.target,
            depth(self.depth),
            listed(&self.removed),
            listed(&self.added)
        )?;
        if self.more > 0 {
            write!(f, " more={}", self.more)?;
        }
        Ok(())
    }
}

impl fmt::Display for TextChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "target={} depth={} old={}",
            self.target,
            depth(self.depth),
            self.old
        )
    }
}

impl fmt::Display for AttributeChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "target={} depth={} attribute={}",
            self.target,
            depth(self.depth),
            name(&self.attribute)
        )
    }
}

impl fmt::Display for Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let marked = match self.kept {
            Some(true) => "kept",
            Some(false) => "removed",
            None => "unseen",
        };
        write!(f, "caret={} marked={marked}", caret(self.caret.as_ref()))
    }
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(name(&self.node))?;
        if let Some(length) = self.length {
            write!(f, ":{length}")?;
        }
        for class in self.classes.iter().take(MAX_LISTED) {
            write!(f, ".{}", class_name(class))?;
        }
        if self.uneditable {
            f.write_str("[ce=false]")?;
        }
        if self.composing {
            f.write_str("*")?;
        }
        Ok(())
    }
}

fn caret(caret: Option<&Caret>) -> String {
    caret.map_or_else(
        || "none".to_string(),
        |caret| {
            format!(
                "{}@{} position={}",
                caret.node, caret.offset, caret.position
            )
        },
    )
}

/// How many levels under the editor a node is, or `detached` once it is out
/// of the editor.
fn depth(depth: Option<u32>) -> String {
    depth.map_or_else(|| "detached".to_string(), |depth| depth.to_string())
}

fn listed(nodes: &[Node]) -> String {
    nodes
        .iter()
        .take(MAX_LISTED)
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` when it is shaped like a name the page's code gives, else `?`:
/// never a space, a quote or a character past ASCII, nor a long run.
fn name(text: &str) -> &str {
    let shaped = (1..=MAX_NAME).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'#'));
    if shaped { text } else { "?" }
}

fn class_name(class: &str) -> &str {
    if class.starts_with("language-") {
        "language-*"
    } else {
        name(class)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;

    // The goal of this trace: name the node that replaced the marked text in
    // a list item three levels deep, by lengths, offsets and node kinds.
    #[test]
    fn a_composition_reads_as_lengths_offsets_and_node_kinds() {
        let marked = json!({ "node": "#text", "length": 1, "composing": true });
        let payload = json!({ "records": [
            { "seq": 7, "at": 1532.4, "event": "compositionupdate", "data": 1,
              "caret": { "node": marked, "offset": 1, "position": 57 } },
            { "seq": 8, "at": 1533.0, "event": "childList",
              "target": { "node": "p", "composing": true }, "depth": 7,
              "removed": [{ "node": "br", "classes": ["ProseMirror-trailingBreak"] }],
              "added": [marked], "more": 0 },
            { "seq": 9, "at": 1540.1, "event": "characterData",
              "target": { "node": "#text", "length": 3, "composing": true }, "depth": 8, "old": 1 },
            { "seq": 10, "at": 1540.2, "event": "attributes",
              "target": { "node": "li", "classes": ["lx-folded"] }, "depth": 4, "attribute": "data-lx-fold-n" },
            { "seq": 11, "at": 1541.0, "event": "childList",
              "target": { "node": "li" }, "depth": 6,
              "removed": [{ "node": "p", "composing": true }],
              "added": [{ "node": "p" }, { "node": "span", "classes": ["lx-fold-tag"], "uneditable": true }] },
            { "seq": 12, "at": 1602.7, "event": "beforeinput", "input": "insertFromComposition",
              "data": 3, "composing": false, "caret": null },
            { "seq": 13, "at": 2603.9, "event": "settled",
              "caret": { "node": { "node": "#text", "length": 6 }, "offset": 6, "position": 62 }, "kept": false },
        ]});
        assert_eq!(
            lines("markdown", &payload),
            [
                "page markdown #7 +1532.4ms compositionupdate data=1 caret=#text:1*@1 position=57",
                "page markdown #8 +1533.0ms childList target=p* depth=7 removed=[br.ProseMirror-trailingBreak] added=[#text:1*]",
                "page markdown #9 +1540.1ms characterData target=#text:3* depth=8 old=1",
                "page markdown #10 +1540.2ms attributes target=li.lx-folded depth=4 attribute=data-lx-fold-n",
                "page markdown #11 +1541.0ms childList target=li depth=6 removed=[p*] added=[p span.lx-fold-tag[ce=false]]",
                "page markdown #12 +1602.7ms beforeinput inputType=insertFromComposition data=3 composing=false caret=none",
                "page markdown #13 +2603.9ms settled caret=#text:6@6 position=62 marked=removed",
            ]
        );
    }

    // The trace's privacy rule: it logs no character the writer typed.
    #[test]
    fn a_string_not_shaped_like_a_name_is_logged_as_a_question_mark() {
        let payload = json!({ "records": [
            { "seq": 1, "at": 10.0, "event": "attributes",
              "target": { "node": "第三层", "classes": ["has space", "language-python", "cm-line"] },
              "depth": null, "attribute": "data-x=\"1\"" },
            { "seq": 2, "at": 11.0, "event": "input", "input": "insertText abc",
              "data": null, "composing": true, "caret": null },
            { "seq": 3, "at": 12.0, "event": "attributes", "target": { "node": "x".repeat(MAX_NAME + 1) },
              "depth": 0, "attribute": "x".repeat(MAX_NAME) },
        ]});
        assert_eq!(
            lines("latex", &payload),
            [
                "page latex #1 +10.0ms attributes target=?.?.language-*.cm-line depth=detached attribute=?",
                "page latex #2 +11.0ms input inputType=? data=none composing=true caret=none",
                format!(
                    "page latex #3 +12.0ms attributes target=? depth=0 attribute={}",
                    "x".repeat(MAX_NAME)
                )
                .as_str(),
            ]
        );
    }

    // The trace's privacy rule: it logs no character the writer typed.
    #[test]
    fn a_field_it_does_not_know_and_a_record_it_cannot_read_are_never_logged() {
        let payload = json!({ "records": [
            { "seq": 2, "at": 11.0, "event": "compositionend", "data": 2, "caret": null, "text": "你好" },
            { "seq": 3, "at": 12.0, "event": "compositionend", "data": "你好", "caret": null },
            { "seq": 4, "at": 13.0, "event": "keydown", "key": "a" },
        ]});
        assert_eq!(
            lines("markdown", &payload),
            [
                "page markdown #2 +11.0ms compositionend data=2 caret=none",
                "page markdown record not read",
                "page markdown record not read",
            ]
        );
    }

    /// A small xorshift generator: the cases are the same on every run.
    struct Cases(u64);

    impl Cases {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }

        fn chance(&mut self, one_in: u64) -> bool {
            self.below(one_in) == 0
        }

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[self.below(items.len() as u64) as usize]
        }
    }

    const NAME_BYTES: &[u8] = b"abcxyzABCXYZ0189-_:#";
    /// Each holds `~` or a character past ASCII, neither of which a line
    /// of the trace's own may hold.
    const TYPED: &[&str] = &[
        "第三层",
        "你好 abc",
        "abc~",
        "a b~",
        "data=\"1\"~",
        "é",
        "§",
        "\u{2028}",
        "x\ny~",
        "😀",
    ];

    /// A string a page could send: a name of the page's code's shape, one
    /// longer than the longest logged as it is (kept in `long`), or text
    /// the writer typed.
    fn any_text(cases: &mut Cases, long: &mut Vec<String>) -> String {
        match cases.below(3) {
            0 => {
                let length = 1 + cases.below(MAX_NAME as u64);
                (0..length)
                    .map(|_| char::from(*cases.pick(NAME_BYTES)))
                    .collect()
            }
            1 => {
                let length = MAX_NAME as u64 + 1 + cases.below(8);
                let text: String = (0..length)
                    .map(|_| char::from(*cases.pick(b"abcz019")))
                    .collect();
                long.push(text.clone());
                text
            }
            _ => (0..1 + cases.below(3))
                .map(|_| *cases.pick(TYPED))
                .collect(),
        }
    }

    fn any_string(cases: &mut Cases, long: &mut Vec<String>) -> Value {
        json!(any_text(cases, long))
    }

    fn any_number(cases: &mut Cases) -> Value {
        json!(cases.below(1 << 20))
    }

    fn any_depth(cases: &mut Cases) -> Value {
        if cases.chance(4) {
            Value::Null
        } else {
            json!(cases.below(16))
        }
    }

    fn any_node(cases: &mut Cases, long: &mut Vec<String>) -> Value {
        let classes: Vec<Value> = (0..cases.below(11))
            .map(|_| any_string(cases, long))
            .collect();
        let mut node = Map::new();
        node.insert("node".into(), any_string(cases, long));
        node.insert("classes".into(), json!(classes));
        if cases.chance(2) {
            node.insert("length".into(), any_number(cases));
        }
        node.insert("uneditable".into(), json!(cases.chance(2)));
        node.insert("composing".into(), json!(cases.chance(2)));
        Value::Object(node)
    }

    fn any_nodes(cases: &mut Cases, long: &mut Vec<String>) -> Value {
        let nodes: Vec<Value> = (0..cases.below(11))
            .map(|_| any_node(cases, long))
            .collect();
        json!(nodes)
    }

    fn any_caret(cases: &mut Cases, long: &mut Vec<String>) -> Value {
        if cases.chance(4) {
            return Value::Null;
        }
        let node = any_node(cases, long);
        json!({ "node": node, "offset": any_number(cases), "position": any_number(cases) })
    }

    /// A record of any event, each field of its own type nine times in ten
    /// and typed text the tenth, with up to three fields the host does not
    /// know, which carry typed text as a careless page might.
    fn any_record(cases: &mut Cases, long: &mut Vec<String>) -> Value {
        const EVENTS: &[&str] = &[
            "compositionstart",
            "compositionupdate",
            "compositionend",
            "beforeinput",
            "input",
            "childList",
            "characterData",
            "attributes",
            "settled",
            "cut",
        ];
        let event = *cases.pick(EVENTS);
        let mut fields = vec![
            ("event", json!(event)),
            ("seq", any_number(cases)),
            ("at", json!(cases.below(10_000_000) as f64 / 10.0)),
        ];
        match event {
            "compositionstart" | "compositionupdate" | "compositionend" => {
                fields.push(("data", any_number(cases)));
                fields.push(("caret", any_caret(cases, long)));
            }
            "beforeinput" | "input" => {
                let data = if cases.chance(4) {
                    Value::Null
                } else {
                    any_number(cases)
                };
                fields.push(("input", any_string(cases, long)));
                fields.push(("data", data));
                fields.push(("composing", json!(cases.chance(2))));
                fields.push(("caret", any_caret(cases, long)));
            }
            "childList" => {
                fields.push(("target", any_node(cases, long)));
                fields.push(("depth", any_depth(cases)));
                fields.push(("removed", any_nodes(cases, long)));
                fields.push(("added", any_nodes(cases, long)));
                fields.push(("more", any_number(cases)));
            }
            "characterData" => {
                fields.push(("target", any_node(cases, long)));
                fields.push(("depth", any_depth(cases)));
                fields.push(("old", any_number(cases)));
            }
            "attributes" => {
                fields.push(("target", any_node(cases, long)));
                fields.push(("depth", any_depth(cases)));
                fields.push(("attribute", any_string(cases, long)));
            }
            "settled" => {
                let kept = if cases.chance(4) {
                    Value::Null
                } else {
                    json!(cases.chance(2))
                };
                fields.push(("caret", any_caret(cases, long)));
                fields.push(("kept", kept));
            }
            _ => fields.push(("dropped", any_number(cases))),
        }
        for key in ["text", "oldValue", "key"]
            .into_iter()
            .take(cases.below(4) as usize)
        {
            fields.push((key, any_string(cases, long)));
        }
        let mut record = Map::new();
        for (key, value) in fields {
            let value = if cases.chance(10) {
                any_string(cases, long)
            } else {
                value
            };
            record.insert(key.into(), value);
        }
        Value::Object(record)
    }

    // The trace's privacy rule: whatever a page posts, each record makes one
    // line, and a line holds only the trace's own words, numbers and names
    // shaped like the page's code's, so no text the writer typed.
    #[test]
    fn no_page_text_reaches_a_line_whatever_the_page_posts() {
        let mut cases = Cases(0x9e37_79b9_7f4a_7c15);
        for _ in 0..2_000 {
            let mut long = Vec::new();
            let island = any_text(&mut cases, &mut long);
            let records: Vec<Value> = (0..1 + cases.below(4))
                .map(|_| any_record(&mut cases, &mut long))
                .collect();
            let count = records.len();
            let lines = lines(&island, &json!({ "records": records }));
            assert_eq!(lines.len(), count);
            for line in &lines {
                assert!(
                    line.chars().all(|c| (' '..'~').contains(&c)),
                    "a character past the trace's own in {line:?}"
                );
                for text in &long {
                    assert!(!line.contains(text.as_str()), "{text:?} in {line:?}");
                }
            }
        }
    }
}
