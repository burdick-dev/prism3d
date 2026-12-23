//! Keep only text and structural separators from untrusted descriptions.

use std::cell::RefCell;

use html5ever::{
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, CharacterTokens, EndTag, StartTag, Tag, TagToken, Token, TokenSink,
        TokenSinkResult, Tokenizer, states::RawKind,
    },
};
use quick_xml::escape::unescape;

pub(crate) fn slicer_text(raw: &str) -> String {
    // MakerWorld descriptions can have one HTML-escape layer in addition to
    // XML escaping. Interpret it only if the text has escaped tag syntax and
    // isn't already HTML (which may use &lt; to show literal angle brackets).
    if !looks_like_markup(raw, "<") && looks_like_markup(raw, "&lt;") {
        plain_text(&unwrap_markup(raw))
    } else {
        plain_text(raw)
    }
}

pub(crate) fn plain_text(input: &str) -> String {
    let sink = Sink(RefCell::new(Text {
        markup: looks_like_markup(input, "<"),
        ..Text::default()
    }));
    let queue = BufferQueue::default();
    queue.push_back(input.into());
    let tokenizer = Tokenizer::new(sink, Default::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.0.into_inner().output
}

fn unwrap_markup(raw: &str) -> StrTendril {
    match unescape(raw) {
        Ok(markup) => markup.as_ref().into(),
        // Some exports mix escaped markup with bare ampersands or HTML-only
        // references. Leave those for the HTML tokenizer rather than failing.
        Err(_) => raw
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
            .into(),
    }
}

fn looks_like_markup(input: &str, delimiter: &str) -> bool {
    input.split(delimiter).skip(1).any(|tail| {
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        tail.bytes()
            .next()
            .is_some_and(|start| start.is_ascii_alphabetic() || start == b'!')
    })
}

struct Sink(RefCell<Text>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut text = self.0.borrow_mut();
        match token {
            TagToken(tag) => return text.tag(tag),
            CharacterTokens(chars) if !text.hidden => {
                for ch in chars.chars() {
                    text.append(ch);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

#[derive(Default)]
struct Text {
    output: String,
    pending: Separator,
    markup: bool,
    hidden: bool,
}

#[derive(Clone, Copy, Default, Eq, Ord, PartialEq, PartialOrd)]
enum Separator {
    #[default]
    None,
    Space,
    Line,
    Paragraph,
}

impl Separator {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Space => " ",
            Self::Line => "\n",
            Self::Paragraph => "\n\n",
        }
    }
}

impl Text {
    fn tag(&mut self, tag: Tag) -> TokenSinkResult<()> {
        let name: &str = &tag.name;
        if let Some(state) = hidden_state(name) {
            // Raw text mode ensures tag-like script/style content is ignored.
            self.hidden = tag.kind == StartTag;
            if self.hidden {
                return TokenSinkResult::RawData(state);
            }
        }
        let separator = match name {
            "br" if tag.kind == StartTag => Separator::Line,
            "li" | "tr" | "boosttitle" => Separator::Line,
            "td" | "th" if tag.kind == EndTag => Separator::Space,
            "address" | "article" | "aside" | "blockquote" | "div" | "dl" | "figure"
            | "figcaption" | "footer" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header"
            | "hr" | "ol" | "p" | "pre" | "section" | "table" | "ul" | "boostme" => {
                Separator::Paragraph
            }
            _ => Separator::None,
        };
        self.pending = self.pending.max(separator);
        TokenSinkResult::Continue
    }

    fn append(&mut self, ch: char) {
        if ch.is_whitespace() {
            self.defer_whitespace(ch);
        } else if !ch.is_control() {
            self.push_text(ch);
        }
    }

    fn defer_whitespace(&mut self, ch: char) {
        self.pending = if ch == '\n' && !self.markup {
            if self.pending >= Separator::Line {
                Separator::Paragraph
            } else {
                Separator::Line
            }
        } else {
            self.pending.max(Separator::Space)
        };
    }

    fn push_text(&mut self, ch: char) {
        if !self.output.is_empty() {
            self.output.push_str(self.pending.as_str());
        }
        self.output.push(ch);
        self.pending = Separator::None;
    }
}

fn hidden_state(name: &str) -> Option<RawKind> {
    match name {
        "script" => Some(RawKind::ScriptData),
        "style" | "iframe" => Some(RawKind::Rawtext),
        _ => None,
    }
}
