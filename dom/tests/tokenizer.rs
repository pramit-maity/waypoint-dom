//! Token emissions only. The DOM exposes bounded diagnostics, not html5lib error codes.
use html5ever::tokenizer::{
    BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts, states::*,
};
use serde_json::{Value, json};
use std::{cell::RefCell, fs, path::Path};

#[derive(Default)]
struct Capture(RefCell<Vec<Value>>);
impl Capture {
    fn chars(&self, s: &str) {
        let mut out = self.0.borrow_mut();
        if let Some(last) = out.last_mut()
            && last[0] == "Character"
            && let Value::String(text) = &mut last[1]
        {
            text.push_str(s);
        } else if !s.is_empty() {
            out.push(json!(["Character", s]));
        }
    }
}

impl TokenSink for Capture {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let emit = |value| self.0.borrow_mut().push(value);
        match token {
            Token::CharacterTokens(s) => self.chars(&s),
            Token::NullCharacterToken => self.chars("\0"),
            Token::CommentToken(s) => emit(json!(["Comment", &*s])),
            Token::TagToken(t) if t.kind == StartTag => {
                let mut attrs = json!({});
                for attr in t.attrs {
                    attrs[&*attr.name.local] = json!(&*attr.value)
                }
                let mut tag = json!(["StartTag", &*t.name, attrs]);
                if t.self_closing {
                    tag.as_array_mut().unwrap().push(json!(true));
                }
                emit(tag)
            }
            Token::TagToken(t) => emit(json!(["EndTag", &*t.name])),
            Token::DoctypeToken(d) => emit(json!([
                "DOCTYPE",
                d.name.as_deref(),
                d.public_id.as_deref(),
                d.system_id.as_deref(),
                !d.force_quirks
            ])),
            Token::EOFToken | Token::ParseError(_) => {}
        }
        TokenSinkResult::Continue
    }
}

fn unescape(s: &str) -> Option<String> {
    let mut output = String::new();
    let mut remaining = s;
    while let Some((a, b)) = remaining.split_once("\\u") {
        output.push_str(a);
        output.push(char::from_u32(u32::from_str_radix(&b[..4], 16).unwrap())?);
        remaining = &b[4..];
    }
    output.push_str(remaining);
    Some(output)
}

#[test]
fn html5lib_tokens() {
    let (mut tests, mut invalid, mut failures) = (0, 0, 0);
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/html5lib/tokenizer");
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if !path.extension().is_some_and(|e| e == "test") {
            continue;
        }
        let fixture: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for case in fixture["tests"].as_array().unwrap() {
            let mut text = case["input"].as_str().unwrap().to_owned();
            let mut expected = case["output"].clone();
            if case["doubleEscaped"] == true {
                let Some(decoded) = unescape(&text) else {
                    // Rust strings cannot represent isolated UTF-16 surrogates.
                    assert!(text.contains("\\uD800") || text.contains("\\uDFFF"));
                    invalid += 1;
                    continue;
                };
                text = decoded;
                for token in expected.as_array_mut().unwrap() {
                    for value in token.as_array_mut().unwrap() {
                        if let Value::String(v) = value {
                            *v = unescape(v).unwrap();
                        }
                    }
                }
            }
            let defaults = vec![json!("Data state")];
            for state in case["initialStates"].as_array().unwrap_or(&defaults) {
                let initial = match state.as_str().unwrap() {
                    "Data state" => Data,
                    "RCDATA state" => RawData(Rcdata),
                    "RAWTEXT state" => RawData(Rawtext),
                    "PLAINTEXT state" => Plaintext,
                    "Script data state" => RawData(ScriptData),
                    "CDATA section state" => CdataSection,
                    s => panic!("unexpected state {s}"),
                };
                tests += 1;
                for split in [false, true] {
                    let opts = TokenizerOpts {
                        initial_state: Some(initial),
                        discard_bom: false,
                        last_start_tag_name: case["lastStartTag"].as_str().map(String::from),
                        ..Default::default()
                    };
                    let tok = Tokenizer::new(Capture::default(), opts);
                    let queue = BufferQueue::default();
                    let feed = |s: &str| {
                        queue.push_back(s.into());
                        let _ = tok.feed(&queue);
                    };
                    if split {
                        for ch in text.chars() {
                            feed(ch.encode_utf8(&mut [0; 4]))
                        }
                    } else {
                        feed(&text)
                    }
                    tok.end();
                    let got = Value::Array(tok.sink.0.into_inner());
                    if got != expected {
                        failures += 1;
                        eprintln!(
                            "Mismatch {} {:?} split={split} input={text:?} expected {expected} got {got}",
                            case["description"], initial
                        );
                    }
                }
            }
        }
    }
    eprintln!(
        "Ran {tests} tokenizer configurations with two feed patterns, {invalid} unrepresentable inputs, {failures} mismatches"
    );
    assert_eq!((tests, invalid, failures), (7028, 4, 0));
}
