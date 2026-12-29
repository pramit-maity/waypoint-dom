//! Decode transport bytes before tokenization.
use crate::{Document, Kind, MAX_HTML_BYTES, Namespace, ParseError, ParseOptions, builder};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED};
use html5ever::tokenizer::{BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer};
use std::cell::Cell;

type Charset = &'static Encoding;

/// Supply the charset label from Content-Type if known.
pub fn parse_bytes(bytes: &[u8], charset: Option<&str>) -> Result<Document, ParseError> {
    ParseOptions::default().parse_bytes(bytes, charset)
}

fn label(value: &str) -> Result<Charset, ParseError> {
    Encoding::for_label_no_replacement(value.as_bytes()).ok_or(ParseError::Encoding)
}

impl ParseOptions {
    pub fn parse_bytes(&self, bytes: &[u8], charset: Option<&str>) -> Result<Document, ParseError> {
        if bytes.len() > MAX_HTML_BYTES {
            return Err(ParseError::InputSize);
        }
        if let Some((enc, skip)) = Encoding::for_bom(bytes) {
            return self.decode(&bytes[skip..], enc);
        }
        if let Some(hint) = charset {
            return self.decode(bytes, label(hint)?);
        }
        if self.context.is_none()
            && let Some(enc) = prescan(bytes)
        {
            return self.decode(bytes, enc);
        }
        let tentative = if let Some(fallback) = &self.fallback_encoding {
            label(fallback)?
        } else if std::str::from_utf8(bytes).is_ok() {
            UTF_8
        } else {
            WINDOWS_1252
        };
        let doc = self.decode(bytes, tentative)?;
        // A late meta declaration may require one restart. A fragment inherits
        // the outer document's encoding and must never switch itself.
        if self.context.is_none() {
            let declared = doc.by_tag("meta").find_map(|id| {
                let n = doc.node(id);
                if !matches!(
                    n.kind,
                    Kind::Element {
                        namespace: Namespace::Html,
                        ..
                    }
                ) {
                    return None;
                }
                meta(
                    n.attribute("charset"),
                    n.attribute("http-equiv"),
                    n.attribute("content"),
                )
            });
            if let Some(enc) = declared
                && enc != tentative
            {
                drop(doc);
                return self.decode(bytes, enc);
            }
        }
        Ok(doc)
    }

    fn decode(&self, bytes: &[u8], encoding: Charset) -> Result<Document, ParseError> {
        let (input, errors) = encoding.decode_without_bom_handling(bytes);
        let mut doc = builder::build(&input, self, false)?;
        doc.encoding = Some(encoding.name());
        doc.decoding_errors = errors;
        Ok(doc)
    }
}

fn content_charset(s: &str) -> Option<&str> {
    let mut rest = s;
    while let Some(pos) = rest
        .as_bytes()
        .windows(7)
        .position(|w| w.eq_ignore_ascii_case(b"charset"))
    {
        rest = rest[pos + 7..].trim_ascii_start();
        if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_ascii_start();
            if let Some(q @ ('"' | '\'')) = value.chars().next() {
                return value[1..].split_once(q).map(|(v, _)| v);
            }
            return value
                .split(|c: char| c.is_ascii_whitespace() || c == ';')
                .next();
        }
    }
    None
}

fn meta(charset: Option<&str>, pragma: Option<&str>, content: Option<&str>) -> Option<Charset> {
    let value = if let Some(v) = charset {
        v
    } else if pragma?.eq_ignore_ascii_case("content-type") {
        content_charset(content?)?
    } else {
        return None;
    };
    let enc = label(value).ok()?;
    Some(if enc == X_USER_DEFINED {
        WINDOWS_1252
    } else if enc == UTF_16BE || enc == UTF_16LE {
        UTF_8
    } else {
        enc
    })
}

// Inspect early tag boundaries independently of the tree builder. This
// preliminary pass handles comments, quoting and truncated declarations.
struct Probe(Cell<Option<Charset>>);
impl TokenSink for Probe {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        if let Token::TagToken(t) = token
            && t.kind == StartTag
            && &*t.name == "meta"
            && self.0.get().is_none()
        {
            let attr = |key: &str| {
                t.attrs
                    .iter()
                    .find(|a| &*a.name.local == key)
                    .map(|a| &*a.value)
            };
            self.0
                .set(meta(attr("charset"), attr("http-equiv"), attr("content")));
        }
        TokenSinkResult::Continue
    }
}
fn prescan(bytes: &[u8]) -> Option<Charset> {
    let sample = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let tokenizer = Tokenizer::new(Probe(Cell::new(None)), Default::default());
    let input = BufferQueue::default();
    input.push_back(sample.as_ref().into());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.get()
}
