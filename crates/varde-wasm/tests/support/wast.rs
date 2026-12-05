// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A reader for the `.wast` syntax of the specification tests: comments,
//! strings with escapes, atoms and S-expressions. No third-party parser.

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    LParen,
    RParen,
    Atom(String),
    Str(Vec<u8>),
}

pub fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            b'(' if b.get(i + 1) == Some(&b';') => {
                // A block comment, which may nest.
                let mut depth = 1;
                i += 2;
                while depth > 0 {
                    if b.get(i) == Some(&b'(') && b.get(i + 1) == Some(&b';') {
                        depth += 1;
                        i += 2;
                    } else if b.get(i) == Some(&b';') && b.get(i + 1) == Some(&b')') {
                        depth -= 1;
                        i += 2;
                    } else if i >= b.len() {
                        return Err("unterminated block comment".into());
                    } else {
                        i += 1;
                    }
                }
            }
            b';' if b.get(i + 1) == Some(&b';') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut s = Vec::new();
                loop {
                    match b.get(i) {
                        None => return Err("unterminated string".into()),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => {
                            let c = *b.get(i + 1).ok_or("escape at end of file")?;
                            i += 2;
                            match c {
                                b'n' => s.push(b'\n'),
                                b't' => s.push(b'\t'),
                                b'r' => s.push(b'\r'),
                                b'\\' => s.push(b'\\'),
                                b'"' => s.push(b'"'),
                                b'\'' => s.push(b'\''),
                                b'u' => {
                                    // \u{...}
                                    if b.get(i) != Some(&b'{') {
                                        return Err("bad \\u escape".into());
                                    }
                                    i += 1;
                                    let start = i;
                                    while b.get(i).is_some_and(|c| *c != b'}') {
                                        i += 1;
                                    }
                                    let hex = std::str::from_utf8(&b[start..i])
                                        .map_err(|_| "bad \\u escape")?;
                                    i += 1; // }
                                    let c = u32::from_str_radix(hex, 16)
                                        .map_err(|_| "bad \\u escape")?;
                                    let c = char::from_u32(c).ok_or("bad \\u escape")?;
                                    let mut buf = [0; 4];
                                    s.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                                }
                                _ => {
                                    let hi = (c as char)
                                        .to_digit(16)
                                        .ok_or_else(|| format!("bad escape \\{c}"))?;
                                    let lo = (b.get(i).copied().ok_or("short hex escape")? as char)
                                        .to_digit(16)
                                        .ok_or("short hex escape")?;
                                    i += 1;
                                    s.push((hi * 16 + lo) as u8);
                                }
                            }
                        }
                        Some(c) => {
                            s.push(*c);
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Str(s));
            }
            _ => {
                let start = i;
                while i < b.len()
                    && !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | b'(' | b')' | b'"')
                {
                    i += 1;
                }
                out.push(Tok::Atom(src[start..i].to_string()));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
pub enum S {
    Atom(String),
    Str(Vec<u8>),
    List(Vec<S>),
}

pub fn parse(tokens: &[Tok]) -> Result<Vec<S>, String> {
    fn one(tokens: &[Tok], at: &mut usize) -> Result<S, String> {
        match tokens.get(*at).ok_or("unexpected end of file")? {
            Tok::Atom(a) => {
                *at += 1;
                Ok(S::Atom(a.clone()))
            }
            Tok::Str(s) => {
                *at += 1;
                Ok(S::Str(s.clone()))
            }
            Tok::RParen => Err("unexpected )".into()),
            Tok::LParen => {
                *at += 1;
                let mut items = Vec::new();
                loop {
                    match tokens.get(*at) {
                        Some(Tok::RParen) => {
                            *at += 1;
                            return Ok(S::List(items));
                        }
                        None => return Err("unexpected end of file in list".into()),
                        _ => items.push(one(tokens, at)?),
                    }
                }
            }
        }
    }
    let mut at = 0;
    let mut out = Vec::new();
    while at < tokens.len() {
        out.push(one(tokens, &mut at)?);
    }
    Ok(out)
}

pub fn atom(s: &S) -> Option<&str> {
    match s {
        S::Atom(a) => Some(a),
        _ => None,
    }
}

pub fn list(s: &S) -> Option<&[S]> {
    match s {
        S::List(items) => Some(items),
        _ => None,
    }
}

pub fn head(l: &[S]) -> Option<&str> {
    l.first().and_then(atom)
}

pub fn string(s: &S) -> Result<&[u8], String> {
    match s {
        S::Str(b) => Ok(b),
        _ => Err("expected a string".into()),
    }
}
