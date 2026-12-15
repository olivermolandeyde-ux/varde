// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The Varde language server (V8, D62).
//!
//! It speaks JSON-RPC over stdin/stdout with `Content-Length` framing, keeps
//! the text of every open file, publishes the compiler's diagnostics and
//! answers completion and definition from the syntax tree. Positions are
//! UTF-16 code units, as the protocol requires.

use std::collections::HashMap;
use std::io::{Read, Write};

use varde_syntax::{
    Block, Cond, Expr, ExprKind, File, FnDecl, ItemKind, Lang, Member, MemberKind, Pattern,
    PatternKind, Span, Stmt, StrPart, TypeKind,
};

use crate::json::Json;

/// Words offered by completion even when the file does not use them yet.
const KEYWORDS: &[&str] = &[
    "app",
    "async",
    "await",
    "blocking",
    "break",
    "case",
    "catch",
    "class",
    "comptime",
    "const",
    "continue",
    "defer",
    "do",
    "else",
    "ellers",
    "enum",
    "extend",
    "fn",
    "for",
    "func",
    "funksjon",
    "guard",
    "hvis",
    "if",
    "import",
    "in",
    "is",
    "komponent",
    "let",
    "match",
    "melding",
    "message",
    "mut",
    "nil",
    "protocol",
    "pub",
    "restart",
    "return",
    "self",
    "spawn",
    "static",
    "struct",
    "tjeneste",
    "throw",
    "throws",
    "try",
    "type",
    "uses",
    "var",
    "view",
    "vis",
    "weak",
    "while",
];

struct Document {
    text: String,
    version: Option<i64>,
}

/// The server state: one document per open file.
pub struct Server {
    documents: HashMap<String, Document>,
    lang: Lang,
    /// Set by the `exit` notification; the transport stops after it.
    pub exit: bool,
}

impl Server {
    pub fn new(lang: Lang) -> Server {
        Server {
            documents: HashMap::new(),
            lang,
            exit: false,
        }
    }

    /// Handles one message and returns the messages to send back.
    pub fn handle(&mut self, message: &Json) -> Vec<Json> {
        let Some(method) = message.get("method").and_then(Json::str) else {
            return match message.get("id") {
                Some(id) => vec![error_response(id.clone(), -32600, "invalid request")],
                None => Vec::new(),
            };
        };
        let method = method.to_string();
        let id = message.get("id").cloned();
        let params = message.get("params");
        match method.as_str() {
            "exit" => {
                self.exit = true;
                Vec::new()
            }
            "initialize" => vec![ok_response(id.unwrap_or(Json::Null), capabilities())],
            "shutdown" => vec![ok_response(id.unwrap_or(Json::Null), Json::Null)],
            "initialized" | "$/cancelRequest" => Vec::new(),
            "textDocument/didOpen" => params.map_or_else(Vec::new, |p| self.did_open(p)),
            "textDocument/didChange" => params.map_or_else(Vec::new, |p| self.did_change(p)),
            "textDocument/didSave" => params.map_or_else(Vec::new, |p| self.publish_document(p)),
            "textDocument/didClose" => params.map_or_else(Vec::new, |p| self.did_close(p)),
            "textDocument/completion" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.completion(params),
            )],
            "textDocument/definition" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.definition(params),
            )],
            "textDocument/hover" => vec![ok_response(id.unwrap_or(Json::Null), self.hover(params))],
            "textDocument/documentSymbol" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.document_symbols(params),
            )],
            "textDocument/references" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.references(params, true),
            )],
            "textDocument/documentHighlight" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.references(params, false),
            )],
            "textDocument/formatting" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.formatting(params),
            )],
            "textDocument/signatureHelp" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.signature_help(params),
            )],
            "textDocument/semanticTokens/full" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.semantic_tokens(params),
            )],
            "workspace/symbol" => vec![ok_response(
                id.unwrap_or(Json::Null),
                self.workspace_symbols(params),
            )],
            "textDocument/prepareRename" => vec![match self.prepare_rename(params) {
                Ok(result) => ok_response(id.unwrap_or(Json::Null), result),
                Err(message) => error_response(id.unwrap_or(Json::Null), -32602, &message),
            }],
            "textDocument/rename" => vec![match self.rename(params) {
                Ok(result) => ok_response(id.unwrap_or(Json::Null), result),
                Err(message) => error_response(id.unwrap_or(Json::Null), -32602, &message),
            }],
            _ => match id {
                Some(id) => vec![error_response(
                    id,
                    -32601,
                    &format!("unknown method '{method}'"),
                )],
                None => Vec::new(),
            },
        }
    }

    fn did_open(&mut self, params: &Json) -> Vec<Json> {
        let Some(document) = params.get("textDocument") else {
            return Vec::new();
        };
        let (Some(uri), Some(text)) = (
            document.get("uri").and_then(Json::str),
            document.get("text").and_then(Json::str),
        ) else {
            return Vec::new();
        };
        let version = document.get("version").and_then(Json::int);
        self.documents.insert(
            uri.to_string(),
            Document {
                text: text.to_string(),
                version,
            },
        );
        self.publish(uri)
    }

    fn did_change(&mut self, params: &Json) -> Vec<Json> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
        else {
            return Vec::new();
        };
        let Some(text) = params
            .get("contentChanges")
            .and_then(Json::arr)
            .and_then(|changes| changes.first())
            .and_then(|change| change.get("text"))
            .and_then(Json::str)
        else {
            return Vec::new();
        };
        let version = params
            .get("textDocument")
            .and_then(|d| d.get("version"))
            .and_then(Json::int);
        if let Some(document) = self.documents.get_mut(uri) {
            document.text = text.to_string();
            document.version = version;
        }
        self.publish(uri)
    }

    fn did_close(&mut self, params: &Json) -> Vec<Json> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
        else {
            return Vec::new();
        };
        self.documents.remove(uri);
        vec![publish_notification(uri, None, Vec::new())]
    }

    fn publish_document(&mut self, params: &Json) -> Vec<Json> {
        match params
            .get("textDocument")
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
        {
            Some(uri) => self.publish(uri),
            None => Vec::new(),
        }
    }

    fn publish(&self, uri: &str) -> Vec<Json> {
        let document = self.documents.get(uri);
        let diagnostics = document
            .map(|d| self.diagnostics(&d.text))
            .unwrap_or_default();
        vec![publish_notification(
            uri,
            document.and_then(|d| d.version),
            diagnostics,
        )]
    }

    fn diagnostics(&self, src: &str) -> Vec<Json> {
        let errors = crate::check(src).err().unwrap_or_default();
        errors
            .iter()
            .map(|d| {
                Json::Obj(vec![
                    ("range".into(), range_json(src, d.span)),
                    ("severity".into(), Json::from(1i64)),
                    ("code".into(), Json::from(d.code())),
                    ("source".into(), Json::from("varde")),
                    ("message".into(), Json::from(d.text(self.lang))),
                ])
            })
            .collect()
    }

    fn completion(&self, params: Option<&Json>) -> Json {
        let Some((_, src, offset)) = self.document_and_offset(params) else {
            return Json::Null;
        };
        let prefix = word_prefix(src, offset);
        let (file, _) = varde_syntax::parse_all(src);
        let declarations = collect_file(&file, src);
        let mut items = match members_after_dot(src, offset, &declarations) {
            Some(members) => members,
            None => {
                let mut items: Vec<(String, u8)> = KEYWORDS
                    .iter()
                    .map(|word| ((*word).to_string(), 14))
                    .collect();
                for declaration in &declarations {
                    if !contains(declaration.scope, offset) {
                        continue;
                    }
                    // A local is only visible after its declaration.
                    if declaration.kind == DeclKind::Variable && declaration.span.start > offset {
                        continue;
                    }
                    items.push((declaration.name.clone(), declaration.kind.completion_kind()));
                }
                items
            }
        };
        items.retain(|(name, _)| name.starts_with(&prefix) && name != &prefix);
        items.sort();
        items.dedup_by(|a, b| a.0 == b.0);
        Json::Obj(vec![
            ("isIncomplete".into(), Json::Bool(false)),
            (
                "items".into(),
                Json::Arr(
                    items
                        .into_iter()
                        .map(|(label, kind)| {
                            Json::Obj(vec![
                                ("label".into(), Json::from(label)),
                                ("kind".into(), Json::from(kind as i64)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }

    fn definition(&self, params: Option<&Json>) -> Json {
        let Some((uri, src, offset)) = self.document_and_offset(params) else {
            return Json::Null;
        };
        let Some((word, at)) = word_at(src, offset) else {
            return Json::Null;
        };
        let (file, _) = varde_syntax::parse_all(src);
        let declarations = collect_file(&file, src);
        match resolve_at(&declarations, at.start, &word) {
            Some(declaration) => Json::Obj(vec![
                ("uri".into(), Json::from(uri)),
                ("range".into(), range_json(src, declaration.span)),
            ]),
            None => Json::Null,
        }
    }

    /// Describes the declaration under the cursor as `varde` code.
    fn hover(&self, params: Option<&Json>) -> Json {
        let Some((_, src, offset)) = self.document_and_offset(params) else {
            return Json::Null;
        };
        let Some((word, at)) = word_at(src, offset) else {
            return Json::Null;
        };
        let (file, _) = varde_syntax::parse_all(src);
        let declarations = collect_file(&file, src);
        let Some(declaration) = resolve_at(&declarations, at.start, &word) else {
            return Json::Null;
        };
        Json::Obj(vec![
            (
                "contents".into(),
                Json::Obj(vec![
                    ("kind".into(), Json::from("markdown")),
                    (
                        "value".into(),
                        Json::from(format!("```varde\n{}\n```", hover_line(declaration, src))),
                    ),
                ]),
            ),
            ("range".into(), range_json(src, declaration.span)),
        ])
    }

    /// Every place that names the declaration under the cursor, found with
    /// the same name resolution as `rename` (a shadowing name is a different
    /// declaration and is left out). `locations` gives `Location`s, otherwise
    /// `DocumentHighlight`s. `includeDeclaration: false` leaves out the
    /// declaration itself.
    fn references(&self, params: Option<&Json>, locations: bool) -> Json {
        let Some((uri, src, offset)) = self.document_and_offset(params) else {
            return Json::Arr(Vec::new());
        };
        let Some((word, at)) = word_at(src, offset) else {
            return Json::Arr(Vec::new());
        };
        let (file, _) = varde_syntax::parse_all(src);
        let declarations = collect_file(&file, src);
        let Some(target) = resolve_site(&declarations, at.start, &word) else {
            return Json::Arr(Vec::new());
        };
        let include_declaration = params
            .and_then(|p| p.get("context"))
            .and_then(|c| c.get("includeDeclaration"))
            .and_then(Json::as_bool)
            .unwrap_or(true);
        let mut found = Vec::new();
        for (name, span) in words(src) {
            if name != word {
                continue;
            }
            let Some(declaration) = resolve_site(&declarations, span.start, &name) else {
                continue;
            };
            if declaration.span.start != target.span.start {
                continue;
            }
            if locations && !include_declaration && span.start == target.span.start {
                continue;
            }
            found.push(if locations {
                Json::Obj(vec![
                    ("uri".into(), Json::from(uri)),
                    ("range".into(), range_json(src, span)),
                ])
            } else {
                Json::Obj(vec![
                    ("range".into(), range_json(src, span)),
                    ("kind".into(), Json::from(1i64)),
                ])
            });
        }
        Json::Arr(found)
    }

    /// The whole file as `varde fmt` would write it, as one edit; no edit
    /// when it is formatted already or does not parse.
    fn formatting(&self, params: Option<&Json>) -> Json {
        let Some(document) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
            .and_then(|uri| self.documents.get(uri))
        else {
            return Json::Arr(Vec::new());
        };
        let src = &document.text;
        match varde_syntax::fmt::format(src, varde_syntax::fmt::Keywords::Keep) {
            Ok(out) if out != *src => Json::Arr(vec![Json::Obj(vec![
                (
                    "range".into(),
                    range_json(
                        src,
                        Span {
                            start: 0,
                            end: src.len(),
                        },
                    ),
                ),
                ("newText".into(), Json::from(out)),
            ])]),
            _ => Json::Arr(Vec::new()),
        }
    }

    /// The signature of the function being called at the cursor and the
    /// parameter being written. Only functions declared in this file are
    /// known.
    fn signature_help(&self, params: Option<&Json>) -> Json {
        let Some((_, src, offset)) = self.document_and_offset(params) else {
            return Json::Null;
        };
        let Some((name, arguments)) = call_at(src, offset) else {
            return Json::Null;
        };
        let (file, _) = varde_syntax::parse_all(src);
        let Some(f) = find_fn(&file, &name) else {
            return Json::Null;
        };
        let labels: Vec<String> = f
            .params
            .iter()
            .map(|p| slice_text(src, p.name.span.start, p.ty.span.end).to_string())
            .collect();
        let mut active = arguments.len().saturating_sub(1);
        let labelled = arguments
            .last()
            .and_then(|a| argument_label(a))
            .and_then(|label| f.params.iter().position(|p| p.name.name == label));
        if let Some(index) = labelled {
            active = index;
        }
        Json::Obj(vec![
            (
                "signatures".into(),
                Json::Arr(vec![Json::Obj(vec![
                    ("label".into(), Json::from(signature(f, src))),
                    (
                        "parameters".into(),
                        Json::Arr(
                            labels
                                .iter()
                                .map(|l| Json::Obj(vec![("label".into(), Json::from(l.as_str()))]))
                                .collect(),
                        ),
                    ),
                ])]),
            ),
            ("activeSignature".into(), Json::from(0i64)),
            ("activeParameter".into(), Json::from(active as i64)),
        ])
    }

    /// Keywords, names, numbers, text and comments of the whole file, from
    /// the lexer (the legend is `TOKEN_TYPES`).
    fn semantic_tokens(&self, params: Option<&Json>) -> Json {
        let Some(document) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
            .and_then(|uri| self.documents.get(uri))
        else {
            return Json::Null;
        };
        let src = &document.text;
        let (lexed, _) = varde_syntax::lex_all(src);
        let mut spans: Vec<(usize, usize, u8)> = Vec::new();
        for (i, token) in lexed.tokens.iter().enumerate() {
            let kind = match &token.kind {
                varde_syntax::TokenKind::Sym(text) if text.starts_with(char::is_alphabetic) => {
                    TT_KEYWORD
                }
                varde_syntax::TokenKind::Ident(name) => {
                    let call = matches!(
                        lexed.tokens.get(i + 1).map(|t| &t.kind),
                        Some(varde_syntax::TokenKind::Sym("("))
                    );
                    if name.starts_with(char::is_uppercase) {
                        TT_TYPE
                    } else if call {
                        TT_FUNCTION
                    } else {
                        TT_VARIABLE
                    }
                }
                varde_syntax::TokenKind::Int(_) | varde_syntax::TokenKind::Float(_) => TT_NUMBER,
                varde_syntax::TokenKind::Str(_) => TT_STRING,
                _ => continue,
            };
            spans.push((token.span.start, token.span.end, kind));
        }
        for comment in &lexed.comments {
            spans.push((comment.start, comment.end, TT_COMMENT));
        }
        spans.sort();
        // A token that spans lines is cut into one piece per line.
        let mut data = Vec::new();
        let (mut last_line, mut last_start) = (0u32, 0u32);
        for (start, end, kind) in spans {
            let mut piece_start = start;
            while piece_start < end {
                let line_end = src[piece_start..end]
                    .find('\n')
                    .map_or(end, |i| piece_start + i);
                if line_end > piece_start {
                    let (line, character) = position_at(src, piece_start);
                    let length = src[piece_start..line_end].encode_utf16().count() as u32;
                    let delta_line = line - last_line;
                    let delta_start = if delta_line == 0 {
                        character - last_start
                    } else {
                        character
                    };
                    for value in [delta_line, delta_start, length, u32::from(kind), 0] {
                        data.push(Json::from(i64::from(value)));
                    }
                    last_line = line;
                    last_start = character;
                }
                piece_start = line_end + 1;
            }
        }
        Json::Obj(vec![("data".into(), Json::Arr(data))])
    }

    /// The outline of one file: declarations with their members as children.
    fn document_symbols(&self, params: Option<&Json>) -> Json {
        let Some(document) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|d| d.get("uri"))
            .and_then(Json::str)
            .and_then(|uri| self.documents.get(uri))
        else {
            return Json::Arr(Vec::new());
        };
        let (file, _) = varde_syntax::parse_all(&document.text);
        Json::Arr(
            outline(&file, &document.text)
                .iter()
                .map(|symbol| symbol.to_json(&document.text))
                .collect(),
        )
    }

    /// Declarations of all open files whose name contains the query, ignoring
    /// case. An empty query lists everything.
    fn workspace_symbols(&self, params: Option<&Json>) -> Json {
        let query = params
            .and_then(|p| p.get("query"))
            .and_then(Json::str)
            .unwrap_or("")
            .to_lowercase();
        let mut uris: Vec<&String> = self.documents.keys().collect();
        uris.sort();
        let mut found = Vec::new();
        for uri in uris {
            let text = &self.documents[uri].text;
            let (file, _) = varde_syntax::parse_all(text);
            let tree = outline(&file, text);
            let mut flat = Vec::new();
            for symbol in &tree {
                symbol.flatten(None, &mut flat);
            }
            for (symbol, container) in flat {
                if !symbol.name.to_lowercase().contains(&query) {
                    continue;
                }
                let mut fields = vec![
                    ("name".to_string(), Json::from(symbol.name.as_str())),
                    ("kind".to_string(), Json::from(i64::from(symbol.kind))),
                    (
                        "location".to_string(),
                        Json::Obj(vec![
                            ("uri".into(), Json::from(uri.as_str())),
                            ("range".into(), range_json(text, symbol.selection)),
                        ]),
                    ),
                ];
                if let Some(container) = container {
                    fields.push(("containerName".to_string(), Json::from(container)));
                }
                found.push(Json::Obj(fields));
            }
        }
        Json::Arr(found)
    }

    /// The range a rename would replace, or an error when the name does not
    /// name one declaration.
    fn prepare_rename(&self, params: Option<&Json>) -> Result<Json, String> {
        let (word, at, src, _declarations) = self.rename_target(params)?;
        Ok(Json::Obj(vec![
            ("range".into(), range_json(&src, at)),
            ("placeholder".into(), Json::from(word)),
        ]))
    }

    /// Renames every use of the declaration under the cursor. A name that
    /// also resolves to another declaration is refused rather than half
    /// renamed, which keeps shadowing honest.
    fn rename(&self, params: Option<&Json>) -> Result<Json, String> {
        let (uri, _src, _) = self
            .document_and_offset(params)
            .ok_or("no document at this position")?;
        let new_name = params
            .and_then(|p| p.get("newName"))
            .and_then(Json::str)
            .ok_or("rename needs a newName")?;
        let mut chars = new_name.chars();
        let valid = chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && new_name.chars().all(is_word);
        if !valid {
            return Err(format!("'{new_name}' is not a name"));
        }
        let (word, at, src, declarations) = self.rename_target(params)?;
        let target = resolve_at(&declarations, at.start, &word).ok_or("nothing to rename")?;
        let mut edits = Vec::new();
        for (name, span) in words(&src) {
            if name != word {
                continue;
            }
            match resolve_at(&declarations, span.start, &name) {
                Some(declaration) if declaration.span.start == target.span.start => {
                    edits.push(Json::Obj(vec![
                        ("range".into(), range_json(&src, span)),
                        ("newText".into(), Json::from(new_name)),
                    ]));
                }
                _ => {
                    return Err(format!(
                        "cannot rename '{word}': the name is also used for another declaration"
                    ));
                }
            }
        }
        Ok(Json::Obj(vec![(
            "changes".into(),
            Json::Obj(vec![(uri.to_string(), Json::Arr(edits))]),
        )]))
    }

    fn rename_target<'a>(
        &'a self,
        params: Option<&'a Json>,
    ) -> Result<(String, Span, String, Vec<Declaration>), String> {
        let (src, offset) = match self.document_and_offset(params) {
            Some((_, src, offset)) => (src, offset),
            None => return Err("no document at this position".into()),
        };
        let (word, at) = word_at(src, offset).ok_or("there is no name here")?;
        let (file, _) = varde_syntax::parse_all(src);
        let declarations = collect_file(&file, src);
        match resolve_at(&declarations, at.start, &word) {
            Some(declaration) if declaration.name == word => {
                Ok((word, at, src.to_string(), declarations))
            }
            _ => Err(format!(
                "cannot rename '{word}': it does not name a declaration"
            )),
        }
    }

    fn document_and_offset<'a>(
        &'a self,
        params: Option<&'a Json>,
    ) -> Option<(&'a str, &'a str, usize)> {
        let params = params?;
        let uri = params.get("textDocument")?.get("uri")?.str()?;
        let position = params.get("position")?;
        let line = position.get("line")?.int()?;
        let character = position.get("character")?.int()?;
        let document = self.documents.get(uri)?;
        let offset = offset_at(
            &document.text,
            u32::try_from(line).ok()?,
            u32::try_from(character).ok()?,
        );
        Some((uri, &document.text, offset))
    }
}

/// Runs the server until stdin ends or the client sends `exit`.
pub fn serve_stdio(lang: Lang) -> Result<(), String> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    let mut server = Server::new(lang);
    while let Some(text) = read_message(&mut input)? {
        let message = match Json::parse(&text) {
            Ok(message) => message,
            Err(e) => {
                let reply = error_response(Json::Null, -32700, &format!("parse error: {e}"));
                write_message(&mut output, &reply.write())?;
                continue;
            }
        };
        for reply in server.handle(&message) {
            write_message(&mut output, &reply.write())?;
        }
        if server.exit {
            break;
        }
    }
    output.flush().map_err(|e| e.to_string())
}

pub(crate) fn read_message(input: &mut impl Read) -> Result<Option<String>, String> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte) {
            Ok(0) if header.is_empty() => return Ok(None),
            Ok(0) => return Err("the input ended inside a header".into()),
            Ok(_) => {
                header.push(byte[0]);
                if header.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let header = String::from_utf8(header).map_err(|_| "header is not UTF-8".to_string())?;
    let length = header
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length:"))
        .ok_or("missing Content-Length")?
        .trim()
        .parse::<usize>()
        .map_err(|_| "bad Content-Length".to_string())?;
    let mut body = vec![0u8; length];
    input
        .read_exact(&mut body)
        .map_err(|e| format!("missing message body: {e}"))?;
    String::from_utf8(body)
        .map(Some)
        .map_err(|_| "message is not UTF-8".to_string())
}

pub(crate) fn write_message(output: &mut impl Write, body: &str) -> Result<(), String> {
    write!(output, "Content-Length: {}\r\n\r\n{}", body.len(), body).map_err(|e| e.to_string())?;
    output.flush().map_err(|e| e.to_string())
}

fn capabilities() -> Json {
    Json::Obj(vec![
        (
            "capabilities".into(),
            Json::Obj(vec![
                (
                    "textDocumentSync".into(),
                    Json::Obj(vec![
                        ("openClose".into(), Json::Bool(true)),
                        // 1 = full: every change carries the whole text.
                        ("change".into(), Json::from(1i64)),
                        ("save".into(), Json::Bool(true)),
                    ]),
                ),
                (
                    "completionProvider".into(),
                    Json::Obj(vec![
                        ("resolveProvider".into(), Json::Bool(false)),
                        (
                            "triggerCharacters".into(),
                            Json::Arr(vec![Json::from("."), Json::from(":")]),
                        ),
                    ]),
                ),
                ("definitionProvider".into(), Json::Bool(true)),
                ("hoverProvider".into(), Json::Bool(true)),
                ("documentSymbolProvider".into(), Json::Bool(true)),
                ("workspaceSymbolProvider".into(), Json::Bool(true)),
                ("referencesProvider".into(), Json::Bool(true)),
                ("documentFormattingProvider".into(), Json::Bool(true)),
                (
                    "signatureHelpProvider".into(),
                    Json::Obj(vec![(
                        "triggerCharacters".into(),
                        Json::Arr(vec![Json::from("("), Json::from(",")]),
                    )]),
                ),
                (
                    "semanticTokensProvider".into(),
                    Json::Obj(vec![
                        (
                            "legend".into(),
                            Json::Obj(vec![
                                (
                                    "tokenTypes".into(),
                                    Json::Arr(TOKEN_TYPES.iter().map(|t| Json::from(*t)).collect()),
                                ),
                                ("tokenModifiers".into(), Json::Arr(Vec::new())),
                            ]),
                        ),
                        ("full".into(), Json::Bool(true)),
                    ]),
                ),
                ("documentHighlightProvider".into(), Json::Bool(true)),
                (
                    "renameProvider".into(),
                    Json::Obj(vec![("prepareProvider".into(), Json::Bool(true))]),
                ),
            ]),
        ),
        (
            "serverInfo".into(),
            Json::Obj(vec![
                ("name".into(), Json::from("varde-lsp")),
                ("version".into(), Json::from(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
    ])
}

fn ok_response(id: Json, result: Json) -> Json {
    Json::Obj(vec![
        ("jsonrpc".into(), Json::from("2.0")),
        ("id".into(), id),
        ("result".into(), result),
    ])
}

fn error_response(id: Json, code: i64, message: &str) -> Json {
    Json::Obj(vec![
        ("jsonrpc".into(), Json::from("2.0")),
        ("id".into(), id),
        (
            "error".into(),
            Json::Obj(vec![
                ("code".into(), Json::from(code)),
                ("message".into(), Json::from(message)),
            ]),
        ),
    ])
}

fn publish_notification(uri: &str, version: Option<i64>, diagnostics: Vec<Json>) -> Json {
    let mut params = vec![
        ("uri".to_string(), Json::from(uri)),
        ("diagnostics".to_string(), Json::Arr(diagnostics)),
    ];
    if let Some(version) = version {
        params.push(("version".to_string(), Json::from(version)));
    }
    Json::Obj(vec![
        ("jsonrpc".into(), Json::from("2.0")),
        (
            "method".into(),
            Json::from("textDocument/publishDiagnostics"),
        ),
        ("params".into(), Json::Obj(params)),
    ])
}

fn position(line: u32, character: u32) -> Json {
    Json::Obj(vec![
        ("line".into(), Json::from(line)),
        ("character".into(), Json::from(character)),
    ])
}

fn range_json(src: &str, span: Span) -> Json {
    let start = span.start.min(src.len());
    let end = span.end.max(start).min(src.len());
    let (start_line, start_character) = position_at(src, start);
    let (end_line, end_character) = position_at(src, end);
    Json::Obj(vec![
        ("start".into(), position(start_line, start_character)),
        ("end".into(), position(end_line, end_character)),
    ])
}

/// The 0-based line and UTF-16 column of a byte offset.
pub fn position_at(src: &str, offset: usize) -> (u32, u32) {
    let mut end = offset.min(src.len());
    while !src.is_char_boundary(end) {
        end -= 1;
    }
    let before = &src[..end];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character: usize = src[line_start..end].chars().map(char::len_utf16).sum();
    (line as u32, character as u32)
}

/// The byte offset of a 0-based line and UTF-16 column.
pub fn offset_at(src: &str, line: u32, character: u32) -> usize {
    let mut start = 0;
    let mut current = 0;
    for (i, c) in src.char_indices() {
        if current == line {
            start = i;
            break;
        }
        if c == '\n' {
            current += 1;
            start = i + 1;
        }
    }
    if current < line {
        return src.len();
    }
    let mut units = 0;
    for (i, c) in src[start..].char_indices() {
        if units >= character || c == '\n' {
            return start + i;
        }
        units += c.len_utf16() as u32;
    }
    src.len()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The declaration the name at `at` resolves to: the innermost scope, then
/// the latest declaration before the use.
/// Like `resolve_at`, but a name that is itself a declaration (a parameter
/// before its function's body, say) resolves to that declaration.
fn resolve_site<'a>(
    declarations: &'a [Declaration],
    at: usize,
    name: &str,
) -> Option<&'a Declaration> {
    declarations
        .iter()
        .find(|d| d.span.start == at && d.name == name)
        .or_else(|| resolve_at(declarations, at, name))
}

fn resolve_at<'a>(
    declarations: &'a [Declaration],
    at: usize,
    name: &str,
) -> Option<&'a Declaration> {
    let mut best: Option<&Declaration> = None;
    for declaration in declarations
        .iter()
        .filter(|d| d.name == name && d.scope.start <= at && at <= d.scope.end)
    {
        let key = (
            declaration.scope.end - declaration.scope.start,
            if declaration.span.start <= at {
                declaration.span.start
            } else {
                0
            },
        );
        let better = match best {
            None => true,
            Some(current) => {
                let current_key = (
                    current.scope.end - current.scope.start,
                    if current.span.start <= at {
                        current.span.start
                    } else {
                        0
                    },
                );
                key.0 < current_key.0 || (key.0 == current_key.0 && key.1 > current_key.1)
            }
        };
        if better {
            best = Some(declaration);
        }
    }
    best
}

/// Every name in the document, in order.
fn words(src: &str) -> Vec<(String, Span)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in src.char_indices() {
        if is_word(c) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            out.push((src[s..i].to_string(), Span { start: s, end: i }));
        }
    }
    if let Some(s) = start {
        out.push((
            src[s..].to_string(),
            Span {
                start: s,
                end: src.len(),
            },
        ));
    }
    out
}

/// The type written after a declaration (`let p: Punkt`), if it is a plain
/// name. A missing annotation means no member completion.
fn declared_type_name(src: &str, declaration: &Declaration) -> Option<String> {
    let after = src.get(declaration.span.end..)?;
    let after = after.split(['\n', '=', ',', ')']).next()?;
    let ty = after.trim_start().strip_prefix(':')?.trim_start();
    let name: String = ty.chars().take_while(|c| is_word(*c)).collect();
    (!name.is_empty()).then_some(name)
}

fn hover_line(declaration: &Declaration, src: &str) -> String {
    if !declaration.detail.is_empty() {
        return declaration.detail.clone();
    }
    let kind = match declaration.kind {
        DeclKind::Function => "fn",
        DeclKind::Variable => "var",
        DeclKind::Field => "field",
        DeclKind::Type => "type",
        DeclKind::Class => "class",
        DeclKind::Enum => "enum",
        DeclKind::Case => "case",
        DeclKind::Constant => "const",
        DeclKind::Module => "module",
    };
    match declared_type_name(src, declaration) {
        Some(ty) => format!("{kind} {}: {ty}", declaration.name),
        None => format!("{kind} {}", declaration.name),
    }
}

/// Members of the receiver before a `.`, when the receiver's declared type
/// is known. `None` means ordinary completion.
fn members_after_dot(
    src: &str,
    offset: usize,
    declarations: &[Declaration],
) -> Option<Vec<(String, u8)>> {
    let typed = word_prefix(src, offset);
    let dot = offset.checked_sub(typed.len())?;
    if dot == 0 || !src.get(..dot)?.ends_with('.') {
        return None;
    }
    let receiver_end = dot - 1;
    let receiver = word_prefix(src, receiver_end);
    if receiver.is_empty() {
        return None;
    }
    let start = receiver_end - receiver.len();
    let declaration = resolve_at(declarations, start, &receiver)?;
    let ty = declared_type_name(src, declaration)?;
    let container = declarations
        .iter()
        .find(|d| {
            d.name == ty && matches!(d.kind, DeclKind::Type | DeclKind::Class | DeclKind::Enum)
        })?
        .container?;
    let mut members: Vec<(String, u8)> = declarations
        .iter()
        .filter(|d| d.container == Some(container) && d.name != ty && d.kind != DeclKind::Variable)
        .map(|d| (d.name.clone(), d.kind.completion_kind()))
        .collect();
    members.sort();
    members.dedup_by(|a, b| a.0 == b.0);
    Some(members)
}

/// The word under the cursor, if any.
fn word_at(src: &str, offset: usize) -> Option<(String, Span)> {
    let mut offset = offset.min(src.len());
    while offset > 0 && !src.is_char_boundary(offset) {
        offset -= 1;
    }
    let start = src[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let mut end = offset;
    for (i, c) in src[offset..].char_indices() {
        if !is_word(c) {
            break;
        }
        end = offset + i + c.len_utf8();
    }
    if start == end {
        return None;
    }
    Some((src[start..end].to_string(), Span { start, end }))
}

/// The word characters immediately before the cursor, for completion.
fn word_prefix(src: &str, offset: usize) -> String {
    let offset = offset.min(src.len());
    let start = src[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map(|(i, _)| i)
        .unwrap_or(offset);
    src[start..offset].to_string()
}

fn contains(scope: Span, offset: usize) -> bool {
    scope.start <= offset && offset <= scope.end
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Function,
    Variable,
    Field,
    Type,
    Class,
    Enum,
    Case,
    Constant,
    Module,
}

impl DeclKind {
    /// LSP `CompletionItemKind`.
    fn completion_kind(self) -> u8 {
        match self {
            DeclKind::Function => 3,
            DeclKind::Variable => 6,
            DeclKind::Field => 5,
            DeclKind::Type => 22,
            DeclKind::Class => 7,
            DeclKind::Enum => 13,
            DeclKind::Case => 20,
            DeclKind::Constant => 21,
            DeclKind::Module => 9,
        }
    }
}

struct Declaration {
    name: String,
    span: Span,
    /// The region where the name is visible.
    scope: Span,
    kind: DeclKind,
    /// The item this declaration is a member of (fields, methods, cases).
    container: Option<Span>,
    /// A one-line signature from the source, for hover.
    detail: String,
}

fn push(out: &mut Vec<Declaration>, name: &str, span: Span, scope: Span, kind: DeclKind) {
    if !name.is_empty() {
        out.push(Declaration {
            name: name.to_string(),
            span,
            scope,
            kind,
            container: None,
            detail: String::new(),
        });
    }
}

/// Marks the newly pushed declarations as members of `owner`.
fn mark_container(out: &mut [Declaration], owner: Span) {
    for declaration in out.iter_mut() {
        declaration.container = Some(owner);
    }
}

/// The source text between two byte offsets, trimmed.
fn slice_text(src: &str, start: usize, end: usize) -> &str {
    let start = start.min(src.len());
    let end = end.max(start).min(src.len());
    src.get(start..end).unwrap_or("").trim()
}

/// The signature of a function as written, for hover.
fn signature(f: &FnDecl, src: &str) -> String {
    match &f.body {
        Some(body) => format!("fn {}", slice_text(src, f.name.span.start, body.span.start)),
        None => format!("fn {}", f.name.name),
    }
}

fn collect_file(file: &File, src: &str) -> Vec<Declaration> {
    let len = src.len();
    let all = Span { start: 0, end: len };
    let mut out = Vec::new();
    for import in &file.imports {
        if let Some(ident) = import.alias.as_ref().or_else(|| import.path.last()) {
            push(&mut out, &ident.name, ident.span, all, DeclKind::Module);
        }
    }
    for item in &file.items {
        match &item.kind {
            ItemKind::Fn(f) => {
                push(&mut out, &f.name.name, f.name.span, all, DeclKind::Function);
                if let Some(declaration) = out.last_mut() {
                    declaration.detail = signature(f, src);
                }
                fn_parts(f, all, &mut out);
            }
            ItemKind::Type(t) => {
                let kind = match t.kind {
                    TypeKind::Struct => DeclKind::Type,
                    TypeKind::Class => DeclKind::Class,
                    TypeKind::Enum => DeclKind::Enum,
                };
                push(&mut out, &t.name.name, t.name.span, all, kind);
                if let Some(declaration) = out.last_mut() {
                    declaration.container = Some(item.span);
                }
                for case in &t.cases {
                    let before = out.len();
                    push(
                        &mut out,
                        &case.name.name,
                        case.name.span,
                        item.span,
                        DeclKind::Case,
                    );
                    for field in &case.fields {
                        if let Some(name) = &field.name {
                            push(&mut out, &name.name, name.span, item.span, DeclKind::Field);
                        }
                    }
                    mark_container(&mut out[before..], item.span);
                }
                members(&t.members, item.span, &mut out, src);
            }
            ItemKind::Protocol(p) => {
                push(&mut out, &p.name.name, p.name.span, all, DeclKind::Type);
                for f in &p.fns {
                    push(
                        &mut out,
                        &f.name.name,
                        f.name.span,
                        item.span,
                        DeclKind::Function,
                    );
                    for param in &f.params {
                        push(
                            &mut out,
                            &param.name.name,
                            param.name.span,
                            item.span,
                            DeclKind::Variable,
                        );
                    }
                }
            }
            ItemKind::Extend(e) => members(&e.members, item.span, &mut out, src),
            ItemKind::Const(c) => {
                push(&mut out, &c.name.name, c.name.span, all, DeclKind::Constant);
                walk_expr(&c.value, all, &mut out);
            }
            ItemKind::App(unit)
            | ItemKind::Component(unit)
            | ItemKind::Service(unit)
            | ItemKind::Compiler(unit) => {
                push(
                    &mut out,
                    &unit.name.name,
                    unit.name.span,
                    all,
                    DeclKind::Type,
                );
                for param in &unit.params {
                    push(
                        &mut out,
                        &param.name.name,
                        param.name.span,
                        item.span,
                        DeclKind::Variable,
                    );
                    if let Some(default) = &param.default {
                        walk_expr(default, item.span, &mut out);
                    }
                }
                members(&unit.members, item.span, &mut out, src);
            }
        }
    }
    out
}

fn fn_parts(f: &FnDecl, owner: Span, out: &mut Vec<Declaration>) {
    let scope = f.body.as_ref().map_or(owner, |body| body.span);
    for param in &f.params {
        push(
            out,
            &param.name.name,
            param.name.span,
            scope,
            DeclKind::Variable,
        );
        if let Some(default) = &param.default {
            walk_expr(default, scope, out);
        }
    }
    if let Some(body) = &f.body {
        walk_block(body, out);
    }
}

fn members(members: &[Member], owner: Span, out: &mut Vec<Declaration>, src: &str) {
    for member in members {
        let before = out.len();
        match &member.kind {
            MemberKind::Field(field) => {
                push(
                    out,
                    &field.name.name,
                    field.name.span,
                    owner,
                    DeclKind::Field,
                );
                if let Some(init) = &field.init {
                    walk_expr(init, owner, out);
                }
            }
            MemberKind::Fn(f) => {
                push(out, &f.name.name, f.name.span, owner, DeclKind::Function);
                if let Some(declaration) = out.last_mut() {
                    declaration.detail = signature(f, src);
                }
                fn_parts(f, owner, out);
            }
            MemberKind::Const(c) => {
                push(out, &c.name.name, c.name.span, owner, DeclKind::Constant);
                walk_expr(&c.value, owner, out);
            }
            MemberKind::Uses(name, _) => {
                push(out, &name.name, name.span, owner, DeclKind::Variable);
            }
            MemberKind::View(block) => walk_block(block, out),
            MemberKind::Message(f) => {
                push(out, &f.name.name, f.name.span, owner, DeclKind::Function);
                if let Some(declaration) = out.last_mut() {
                    declaration.detail = signature(f, src);
                }
                fn_parts(f, owner, out);
            }
            MemberKind::Restart(expr) => walk_expr(expr, owner, out),
        }
        // Direct members carry the item they belong to; locals and
        // parameters pushed inside a method do not count as members.
        for declaration in &mut out[before..] {
            if matches!(
                declaration.kind,
                DeclKind::Field | DeclKind::Function | DeclKind::Constant | DeclKind::Case
            ) {
                declaration.container = Some(owner);
            }
        }
    }
}

fn walk_block(block: &Block, out: &mut Vec<Declaration>) {
    for statement in &block.stmts {
        walk_stmt(statement, block.span, out);
    }
}

fn walk_stmt(statement: &Stmt, scope: Span, out: &mut Vec<Declaration>) {
    match statement {
        Stmt::Let { pattern, init, .. } => {
            walk_pattern(pattern, scope, out);
            if let Some(init) = init {
                walk_expr(init, scope, out);
            }
        }
        Stmt::Return(Some(expr), _) | Stmt::Throw(expr) | Stmt::Expr(expr) => {
            walk_expr(expr, scope, out);
        }
        Stmt::While { conds, body } => {
            for cond in conds {
                walk_cond(cond, scope, out);
            }
            walk_block(body, out);
        }
        Stmt::For { pattern, seq, body } => {
            walk_pattern(pattern, scope, out);
            walk_expr(seq, scope, out);
            walk_block(body, out);
        }
        Stmt::Guard { conds, body } => {
            for cond in conds {
                walk_cond(cond, scope, out);
            }
            walk_block(body, out);
        }
        Stmt::Defer(body) => walk_block(body, out),
        Stmt::Assign { target, value, .. } => {
            walk_expr(target, scope, out);
            walk_expr(value, scope, out);
        }
        Stmt::Return(None, _) | Stmt::Break(_) | Stmt::Continue(_) => {}
    }
}

fn walk_cond(cond: &Cond, scope: Span, out: &mut Vec<Declaration>) {
    match cond {
        Cond::Let(pattern, expr) => {
            walk_pattern(pattern, scope, out);
            walk_expr(expr, scope, out);
        }
        Cond::Expr(expr) => walk_expr(expr, scope, out),
    }
}

fn walk_pattern(pattern: &Pattern, scope: Span, out: &mut Vec<Declaration>) {
    match &pattern.kind {
        PatternKind::Bind(name) => push(out, name, pattern.span, scope, DeclKind::Variable),
        PatternKind::Literal(expr) => walk_expr(expr, scope, out),
        PatternKind::Range { low, high, .. } => {
            walk_expr(low, scope, out);
            walk_expr(high, scope, out);
        }
        PatternKind::Case { args, .. } => {
            for arg in args {
                walk_pattern(&arg.pattern, scope, out);
            }
        }
        PatternKind::Tuple(patterns) => {
            for pattern in patterns {
                walk_pattern(pattern, scope, out);
            }
        }
        PatternKind::Wildcard | PatternKind::Is(_) => {}
    }
}

fn walk_expr(expr: &Expr, scope: Span, out: &mut Vec<Declaration>) {
    match &expr.kind {
        ExprKind::Paren(inner) | ExprKind::Unary(_, inner) | ExprKind::Force(inner) => {
            walk_expr(inner, scope, out);
        }
        ExprKind::Tuple(items) | ExprKind::Array(items) => {
            for item in items {
                walk_expr(item, scope, out);
            }
        }
        ExprKind::Dict(pairs) => {
            for (key, value) in pairs {
                walk_expr(key, scope, out);
                walk_expr(value, scope, out);
            }
        }
        ExprKind::Binary(_, left, right) => {
            walk_expr(left, scope, out);
            walk_expr(right, scope, out);
        }
        ExprKind::Cast { expr, .. } | ExprKind::Is(expr, _) => walk_expr(expr, scope, out),
        ExprKind::Call {
            callee,
            args,
            trailing,
        } => {
            walk_expr(callee, scope, out);
            for arg in args {
                walk_expr(&arg.value, scope, out);
            }
            if let Some(closure) = trailing {
                walk_closure(closure, out);
            }
        }
        ExprKind::Index(base, index) => {
            walk_expr(base, scope, out);
            walk_expr(index, scope, out);
        }
        ExprKind::Member(base, _) | ExprKind::OptMember(base, _) => {
            walk_expr(base, scope, out);
        }
        ExprKind::If { conds, then, els } => {
            for cond in conds {
                walk_cond(cond, scope, out);
            }
            walk_block(then, out);
            if let Some(els) = els {
                walk_expr(els, scope, out);
            }
        }
        ExprKind::Block(block) => walk_block(block, out),
        ExprKind::Match { subject, arms } => {
            walk_expr(subject, scope, out);
            for arm in arms {
                for pattern in &arm.patterns {
                    walk_pattern(pattern, scope, out);
                }
                if let Some(guard) = &arm.guard {
                    walk_expr(guard, scope, out);
                }
                walk_expr(&arm.body, scope, out);
            }
        }
        ExprKind::Do { body, catches } => {
            walk_block(body, out);
            for (pattern, block) in catches {
                if let Some(pattern) = pattern {
                    walk_pattern(pattern, block.span, out);
                }
                walk_block(block, out);
            }
        }
        ExprKind::Closure(closure) => walk_closure(closure, out),
        ExprKind::Str(parts) => {
            for part in parts {
                if let StrPart::Expr(expr) = part {
                    walk_expr(expr, scope, out);
                }
            }
        }
        ExprKind::Error
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Nil
        | ExprKind::SelfRef
        | ExprKind::Ident(_)
        | ExprKind::ImplicitMember(_) => {}
    }
}

fn walk_closure(closure: &varde_syntax::Closure, out: &mut Vec<Declaration>) {
    let scope = closure.body.span;
    for param in &closure.params {
        push(
            out,
            &param.name.name,
            param.name.span,
            scope,
            DeclKind::Variable,
        );
    }
    walk_block(&closure.body, out);
}

/// One entry of the outline of a file (LSP `DocumentSymbol`).
struct Symbol {
    name: String,
    /// LSP `SymbolKind`.
    kind: u8,
    /// The whole declaration.
    range: Span,
    /// The name inside it.
    selection: Span,
    children: Vec<Symbol>,
}

impl Symbol {
    fn to_json(&self, src: &str) -> Json {
        let mut fields = vec![
            ("name".to_string(), Json::from(self.name.as_str())),
            ("kind".to_string(), Json::from(i64::from(self.kind))),
            ("range".to_string(), range_json(src, self.range)),
            (
                "selectionRange".to_string(),
                range_json(src, self.selection),
            ),
        ];
        if !self.children.is_empty() {
            fields.push((
                "children".to_string(),
                Json::Arr(self.children.iter().map(|c| c.to_json(src)).collect()),
            ));
        }
        Json::Obj(fields)
    }

    /// Appends this symbol and its children, each with its container's name.
    fn flatten<'a>(
        &'a self,
        container: Option<&'a str>,
        out: &mut Vec<(&'a Symbol, Option<&'a str>)>,
    ) {
        out.push((self, container));
        for child in &self.children {
            child.flatten(Some(&self.name), out);
        }
    }
}

const SK_CLASS: u8 = 5;
const SK_METHOD: u8 = 6;
const SK_FIELD: u8 = 8;
const SK_ENUM: u8 = 10;
const SK_INTERFACE: u8 = 11;
const SK_FUNCTION: u8 = 12;
const SK_VARIABLE: u8 = 13;
const SK_CONSTANT: u8 = 14;
const SK_ENUM_MEMBER: u8 = 22;
const SK_STRUCT: u8 = 23;

fn fn_symbol(f: &FnDecl, kind: u8, start: usize) -> Symbol {
    let end = f.body.as_ref().map_or(f.name.span.end, |b| b.span.end);
    Symbol {
        name: f.name.name.clone(),
        kind,
        range: Span {
            start: start.min(f.name.span.start),
            end: end.max(f.name.span.end),
        },
        selection: f.name.span,
        children: Vec::new(),
    }
}

fn member_symbols(members: &[Member]) -> Vec<Symbol> {
    let mut out = Vec::new();
    for member in members {
        let leaf = |name: &varde_syntax::Ident, kind: u8, end: usize| Symbol {
            name: name.name.clone(),
            kind,
            range: Span {
                start: name.span.start,
                end: end.max(name.span.end),
            },
            selection: name.span,
            children: Vec::new(),
        };
        match &member.kind {
            MemberKind::Field(field) => {
                let end = field
                    .init
                    .as_ref()
                    .map_or(field.name.span.end, |e| e.span.end);
                out.push(leaf(&field.name, SK_FIELD, end));
            }
            MemberKind::Fn(f) | MemberKind::Message(f) => {
                out.push(fn_symbol(f, SK_METHOD, f.name.span.start));
            }
            MemberKind::Const(c) => out.push(leaf(&c.name, SK_CONSTANT, c.value.span.end)),
            MemberKind::Uses(name, ty) => out.push(leaf(name, SK_VARIABLE, ty.span.end)),
            MemberKind::View(_) | MemberKind::Restart(_) => {}
        }
    }
    out
}

fn outline(file: &File, _src: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for item in &file.items {
        let whole = item.span;
        let named = |name: &varde_syntax::Ident, kind: u8, children: Vec<Symbol>| Symbol {
            name: name.name.clone(),
            kind,
            range: whole,
            selection: name.span,
            children,
        };
        match &item.kind {
            ItemKind::Fn(f) => {
                let mut symbol = fn_symbol(f, SK_FUNCTION, whole.start);
                symbol.range = whole;
                out.push(symbol);
            }
            ItemKind::Type(t) => {
                let kind = match t.kind {
                    TypeKind::Struct => SK_STRUCT,
                    TypeKind::Class => SK_CLASS,
                    TypeKind::Enum => SK_ENUM,
                };
                let mut children: Vec<Symbol> = t
                    .cases
                    .iter()
                    .map(|case| Symbol {
                        name: case.name.name.clone(),
                        kind: SK_ENUM_MEMBER,
                        range: case.name.span,
                        selection: case.name.span,
                        children: Vec::new(),
                    })
                    .collect();
                children.extend(member_symbols(&t.members));
                out.push(named(&t.name, kind, children));
            }
            ItemKind::Protocol(p) => {
                let children = p
                    .fns
                    .iter()
                    .map(|f| fn_symbol(f, SK_METHOD, f.name.span.start))
                    .collect();
                out.push(named(&p.name, SK_INTERFACE, children));
            }
            ItemKind::Const(c) => out.push(named(&c.name, SK_CONSTANT, Vec::new())),
            ItemKind::App(unit)
            | ItemKind::Component(unit)
            | ItemKind::Service(unit)
            | ItemKind::Compiler(unit) => {
                out.push(named(&unit.name, SK_CLASS, member_symbols(&unit.members)));
            }
            ItemKind::Extend(_) => {}
        }
    }
    out
}

const TOKEN_TYPES: &[&str] = &[
    "keyword", "type", "function", "variable", "number", "string", "comment",
];
const TT_KEYWORD: u8 = 0;
const TT_TYPE: u8 = 1;
const TT_FUNCTION: u8 = 2;
const TT_VARIABLE: u8 = 3;
const TT_NUMBER: u8 = 4;
const TT_STRING: u8 = 5;
const TT_COMMENT: u8 = 6;

/// The name of the call whose argument list holds `offset`, and the
/// arguments written so far (the last one may be empty).
fn call_at(src: &str, offset: usize) -> Option<(String, Vec<String>)> {
    let offset = offset.min(src.len());
    // The nearest unclosed `(` before the cursor.
    let mut depth = 0usize;
    let mut open = None;
    for (i, c) in src[..offset].char_indices().rev() {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '(' => {
                open = Some(i);
                break;
            }
            '[' | '{' => return None,
            _ => {}
        }
    }
    let open = open?;
    let before = src[..open].trim_end();
    let name: String = before
        .chars()
        .rev()
        .take_while(|c| is_word(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if name.is_empty() {
        return None;
    }
    // Split what follows the `(` into arguments, outside nested brackets and
    // text.
    let mut arguments = vec![String::new()];
    let mut depth = 0usize;
    let mut in_text = false;
    let mut escaped = false;
    for c in src[open + 1..offset].chars() {
        if in_text {
            arguments.last_mut()?.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_text = false;
            }
            continue;
        }
        match c {
            '"' => in_text = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.push(String::new());
                continue;
            }
            _ => {}
        }
        arguments.last_mut()?.push(c);
    }
    Some((name, arguments))
}

/// `name` when the argument starts `name:`.
fn argument_label(argument: &str) -> Option<String> {
    let text = argument.trim_start();
    let word: String = text.chars().take_while(|c| is_word(*c)).collect();
    let rest = text[word.len()..].trim_start();
    (!word.is_empty() && rest.starts_with(':')).then_some(word)
}

/// A function or method of the file with this name.
fn find_fn<'a>(file: &'a File, name: &str) -> Option<&'a FnDecl> {
    for item in &file.items {
        match &item.kind {
            ItemKind::Fn(f) if f.name.name == name => return Some(f),
            ItemKind::Type(t) => {
                if let Some(f) = member_fn(&t.members, name) {
                    return Some(f);
                }
            }
            ItemKind::Extend(e) => {
                if let Some(f) = member_fn(&e.members, name) {
                    return Some(f);
                }
            }
            ItemKind::Protocol(p) => {
                if let Some(f) = p.fns.iter().find(|f| f.name.name == name) {
                    return Some(f);
                }
            }
            ItemKind::App(u)
            | ItemKind::Component(u)
            | ItemKind::Service(u)
            | ItemKind::Compiler(u) => {
                if let Some(f) = member_fn(&u.members, name) {
                    return Some(f);
                }
            }
            _ => {}
        }
    }
    None
}

fn member_fn<'a>(members: &'a [Member], name: &str) -> Option<&'a FnDecl> {
    members.iter().find_map(|m| match &m.kind {
        MemberKind::Fn(f) | MemberKind::Message(f) if f.name.name == name => Some(f),
        _ => None,
    })
}
