//! Tokenize locally. No DOM, JavaScript, stylesheets or external entities.
use super::{Document, MAX_TEXT};
use crate::document::{check, decode};
use html5ever::tokenizer::{
    states::RawKind, BufferQueue, CharacterTokens, StartTag, TagToken, Token, TokenSink,
    TokenSinkResult, Tokenizer,
};
use quick_xml::{escape::resolve_xml_entity, events::Event, Reader};
use std::{cell::RefCell, sync::atomic::AtomicBool};

#[derive(Default)]
struct Html {
    ignored: RefCell<Option<String>>,
    text: RefCell<String>,
}

impl TokenSink for Html {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut ignored = self.ignored.borrow_mut();
        let mut text = self.text.borrow_mut();
        match token {
            CharacterTokens(s) if ignored.is_none() => text.push_str(&s),
            TagToken(tag) => {
                let name: &str = &tag.name;
                if let Some(skip) = ignored.as_deref() {
                    if tag.kind != StartTag && skip == name {
                        *ignored = None;
                    }
                } else if tag.kind == StartTag
                    && matches!(name, "script" | "style" | "template" | "noscript")
                {
                    *ignored = Some(name.to_owned());
                    return TokenSinkResult::RawData(if name == "script" {
                        RawKind::ScriptData
                    } else {
                        RawKind::Rawtext
                    });
                } else if matches!(
                    name,
                    "p" | "br"
                        | "div"
                        | "section"
                        | "tr"
                        | "li"
                        | "td"
                        | "th"
                        | "title"
                        | "hr"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "article"
                        | "header"
                        | "footer"
                ) && !text.is_empty()
                    && !text.ends_with('\n')
                {
                    text.push('\n');
                }
            }
            _ => (),
        }
        TokenSinkResult::Continue
    }
}

pub(super) fn extract(
    data: &[u8],
    ext: &str,
    cancel: &AtomicBool,
) -> Result<Document, &'static str> {
    let src = decode(data, cancel)?;
    let mut doc = Document::empty();
    if ext == "xml" {
        xml(&src, cancel, |event| {
            if matches!(event, Event::End(_)) && !doc.text.ends_with(char::is_whitespace) {
                doc.text.push(' ');
            }
            append(&mut doc.text, event)
        })?;
    } else {
        let tokenizer = Tokenizer::new(Html::default(), Default::default());
        let queue = BufferQueue::default();
        let mut remaining = src.as_ref();
        while !remaining.is_empty() {
            check(cancel)?;
            let (chunk, rest) = remaining.split_at(remaining.floor_char_boundary(65536));
            queue.push_back(chunk.into());
            let _ = tokenizer.feed(&queue);
            if tokenizer.sink.text.borrow().len() > MAX_TEXT {
                return Err("too large");
            }
            remaining = rest;
        }
        tokenizer.end();
        doc.text = tokenizer.sink.text.into_inner();
        doc.locations.paragraphs = true;
    }
    doc.finish()
}

pub(super) fn xml(
    src: &str,
    cancel: &AtomicBool,
    mut visit: impl FnMut(Event<'_>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let mut reader = Reader::from_str(src);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut root = false;
    loop {
        check(cancel)?;
        let event = reader.read_event().map_err(|_| "unreadable")?;
        match &event {
            Event::Start(_) => {
                if root && depth == 0 {
                    return Err("unreadable");
                }
                depth += 1;
                if depth > 512 {
                    return Err("too large");
                }
                root = true;
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or("unreadable")?,
            Event::Text(s) if depth == 0 && !s.trim().is_empty() => return Err("unreadable"),
            Event::GeneralRef(_) | Event::CData(_) if depth == 0 => return Err("unreadable"),
            Event::DocType(_) => return Err("unreadable"),
            Event::Eof if depth != 0 || !root => return Err("unreadable"),
            Event::Eof => return Ok(()),
            _ => (),
        }
        visit(event)?;
    }
}

pub(super) fn append(out: &mut String, event: Event<'_>) -> Result<(), &'static str> {
    match event {
        Event::Text(s) => out.push_str(&s.xml10_content()),
        Event::CData(s) => out.push_str(&s.xml10_content()),
        Event::GeneralRef(r) => match r.resolve_char_ref().map_err(|_| "unreadable")? {
            Some(c) => out.push(c),
            None => out.push_str(resolve_xml_entity(&r).ok_or("unreadable")?),
        },
        _ => (),
    }
    if out.len() > MAX_TEXT {
        return Err("too large");
    }
    Ok(())
}
