//! A served page as its elements, read with the HTML tokenizer, so a test asserts on an element's
//! attributes and text and never searches the markup. Character references arrive decoded: text
//! that was escaped is an element's text, and markup that was not is an element of its own.

use std::cell::RefCell;

use html5ever::tokenizer::BufferQueue;
use html5ever::tokenizer::CharacterTokens;
use html5ever::tokenizer::StartTag;
use html5ever::tokenizer::Tag;
use html5ever::tokenizer::TagToken;
use html5ever::tokenizer::Token;
use html5ever::tokenizer::TokenSink;
use html5ever::tokenizer::TokenSinkResult;
use html5ever::tokenizer::Tokenizer;
use html5ever::tokenizer::states::RawKind;

/// Elements that never have content or an end tag.
const VOID: [&str; 6] = ["meta", "link", "br", "hr", "img", "input"];

pub struct Element {
    pub name: String,
    /// The name of the element this one is directly inside, if any.
    pub parent: Option<String>,
    attrs: Vec<(String, String)>,
    /// Everything written inside the element, its descendants' text included.
    pub text: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
pub struct Page {
    elements: Vec<Element>,
    /// The elements still open, outermost first, as indexes into `elements`.
    open: Vec<usize>,
}

impl Page {
    pub fn parse(html: &str) -> Page {
        let queue = BufferQueue::default();
        queue.push_back(html.into());
        let tokenizer = Tokenizer::new(Sink(RefCell::new(Page::default())), Default::default());
        let _ = tokenizer.feed(&queue);
        tokenizer.end();
        tokenizer.sink.0.into_inner()
    }

    /// Every element with this tag name, in document order.
    pub fn named(&self, name: &str) -> Vec<&Element> {
        self.elements
            .iter()
            .filter(|element| element.name == name)
            .collect()
    }

    /// Every `name` element directly inside a `parent` element.
    pub fn inside(&self, parent: &str, name: &str) -> Vec<&Element> {
        self.named(name)
            .into_iter()
            .filter(|element| element.parent.as_deref() == Some(parent))
            .collect()
    }

    /// Every element whose attribute `attr` is exactly `value`.
    pub fn having(&self, attr: &str, value: &str) -> Vec<&Element> {
        self.elements
            .iter()
            .filter(|element| element.attr(attr) == Some(value))
            .collect()
    }

    fn start(&mut self, tag: Tag) -> TokenSinkResult<()> {
        let name = tag.name.to_string();
        let parent = self
            .open
            .last()
            .map(|open| self.elements[*open].name.clone());
        let attrs = tag
            .attrs
            .iter()
            .map(|attr| (attr.name.local.to_string(), attr.value.to_string()))
            .collect();
        if !tag.self_closing && !VOID.contains(&name.as_str()) {
            self.open.push(self.elements.len());
        }
        let raw = raw_text(&name);
        self.elements.push(Element {
            name,
            parent,
            attrs,
            text: String::new(),
        });
        raw.map_or(TokenSinkResult::Continue, TokenSinkResult::RawData)
    }

    /// Closes the innermost open element with this name, and those left open inside it.
    fn end(&mut self, name: &str) {
        let innermost = self
            .open
            .iter()
            .rposition(|open| self.elements[*open].name == name);
        if let Some(depth) = innermost {
            self.open.truncate(depth);
        }
    }

    fn text(&mut self, text: &str) {
        for open in &self.open {
            self.elements[*open].text.push_str(text);
        }
    }
}

/// The text of each element, in order.
pub fn texts<'a>(elements: &[&'a Element]) -> Vec<&'a str> {
    elements
        .iter()
        .map(|element| element.text.as_str())
        .collect()
}

/// How the tokenizer reads an element whose content is text, never markup.
fn raw_text(name: &str) -> Option<RawKind> {
    match name {
        "script" => Some(RawKind::ScriptData),
        "style" => Some(RawKind::Rawtext),
        "title" => Some(RawKind::Rcdata),
        _ => None,
    }
}

struct Sink(RefCell<Page>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut page = self.0.borrow_mut();
        match token {
            TagToken(tag) if tag.kind == StartTag => return page.start(tag),
            TagToken(tag) => page.end(&tag.name),
            CharacterTokens(text) => page.text(&text),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}
