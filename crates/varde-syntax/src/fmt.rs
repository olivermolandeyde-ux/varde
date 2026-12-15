// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `varde fmt`: reprints the tokens of a file with fixed rules for spaces
//! and indentation, keeping the author's line breaks and every comment
//! (docs/decisions.md D17).

use std::collections::{HashMap, HashSet};

use crate::lexer::{NORWEGIAN, StrPiece, Token, TokenKind, lex_range};
use crate::parser::parse_marked;
use crate::{Diagnostic, File, Span};

/// Which keywords to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keywords {
    /// As the file already has them.
    Keep,
    /// English keywords, no directive.
    English,
    /// Norwegian aliases and `#språk norsk` on the first line.
    Norwegian,
}

/// The number of `versjon N` or `version N` in a `#` directive.
fn directive_version(text: &str) -> Option<&str> {
    let line = text.split("//").next().unwrap_or(text);
    let words: Vec<&str> = line.trim_start_matches('#').split_whitespace().collect();
    words
        .windows(2)
        .find(|w| matches!(w[0], "versjon" | "version"))
        .map(|w| w[1])
}

/// Formats `src`. Fails if the file has syntax errors, if switching to
/// Norwegian would turn a name into a keyword, or if the result would not
/// mean the same as the input (a formatter bug; it never writes then).
pub fn format(src: &str, keywords: Keywords) -> Result<String, Vec<Diagnostic>> {
    let (file, errors, lexed, marks) = parse_marked(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    let norwegian = match keywords {
        Keywords::Keep => lexed.norwegian,
        Keywords::English => false,
        Keywords::Norwegian => true,
    };
    if norwegian && !lexed.norwegian {
        let mut clashes = Vec::new();
        for tokens in token_lists(src, &lexed.tokens, lexed.norwegian) {
            for (i, t) in tokens.iter().enumerate() {
                let TokenKind::Ident(word) = &t.kind else {
                    continue;
                };
                // A name after `.` stays a name in Norwegian mode (`klokke.vent`).
                let member = i > 0 && matches!(tokens[i - 1].kind, TokenKind::Sym("." | "?."));
                if !member && NORWEGIAN.iter().any(|(no, _)| no == word) {
                    let message = format!(
                        "'{word}' is a keyword in Norwegian mode; rename it before switching"
                    );
                    clashes.push(Diagnostic::new(t.span, message));
                }
            }
        }
        if !clashes.is_empty() {
            return Err(clashes);
        }
    }
    let mut printer = Printer {
        src,
        marks: Sets {
            angles: marks.angles.into_iter().collect(),
            prefix: marks.prefix.into_iter().collect(),
            leading_dots: marks.leading_dots.into_iter().collect(),
            for_in: marks.for_in.into_iter().collect(),
            type_marks: marks.type_marks.into_iter().collect(),
        },
        keywords,
        norwegian,
        source_norwegian: lexed.norwegian,
        strings: HashMap::new(),
    };
    printer.strings = printer.translate_strings(&lexed.tokens);
    let out = printer.print(&lexed.tokens, &lexed.comments);
    let (again, errors, ..) = parse_marked(&out);
    if !errors.is_empty() || shape(&again) != shape(&file) {
        let at = Span { start: 0, end: 0 };
        let message = "formatting would change the meaning of this file; the file was left as it is (this is a bug in varde fmt)";
        return Err(vec![Diagnostic::new(at, message)]);
    }
    Ok(out)
}

/// The tree without positions and without the keyword mode, for checking
/// that two sources mean the same.
pub fn shape(file: &File) -> String {
    let text = format!("{:?}", file.items) + &format!("{:?}", file.imports);
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("Span { start: ") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find('}').map_or(rest.len(), |i| i + 1);
        out.push('_');
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

struct Sets {
    angles: HashSet<usize>,
    prefix: HashSet<usize>,
    leading_dots: HashSet<usize>,
    for_in: HashSet<usize>,
    type_marks: HashSet<usize>,
}

struct Printer<'a> {
    src: &'a str,
    marks: Sets,
    keywords: Keywords,
    norwegian: bool,
    /// The mode the source file is in.
    source_norwegian: bool,
    /// Rewritten text of string literals whose interpolations contain
    /// keywords to translate, by start offset.
    strings: HashMap<usize, String>,
}

/// One thing to print: a token or a comment, with what the rules need.
#[derive(Clone, Copy)]
struct Piece<'a> {
    span: Span,
    /// Source text, or the canonical keyword for a keyword token.
    text: &'a str,
    kind: Kind,
    /// Directly after `.` or `?.` (a member name or tuple index).
    after_dot: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A name, literal or `self`/`true`/`false`/`nil`: something a call or
    /// index can follow.
    Word,
    /// A reserved word other than the ones above.
    Keyword,
    /// An operator or punctuation mark.
    Symbol,
    Comment,
    Directive,
}

fn is_binary(text: &str) -> bool {
    matches!(
        text,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "=="
            | "!="
            | "<"
            | "<="
            | ">"
            | ">="
            | "&&"
            | "||"
            | "??"
            | "&"
            | "|"
            | "^"
            | "<<"
            | "->"
            | "=>"
            | "="
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
    )
}

impl<'a> Printer<'a> {
    fn pieces(&self, tokens: &[crate::Token], comments: &[Span]) -> Vec<Piece<'_>> {
        let mut pieces: Vec<Piece<'_>> = Vec::with_capacity(tokens.len() + comments.len());
        let mut after_dot = false;
        for token in tokens {
            let span = token.span;
            let source = &self.src[span.start..span.end];
            let (text, kind) = match &token.kind {
                TokenKind::Eof => continue,
                TokenKind::Sym(sym) if sym.starts_with(|c: char| c.is_alphabetic()) => {
                    let kind = if matches!(*sym, "self" | "true" | "false" | "nil") || after_dot {
                        Kind::Word
                    } else {
                        Kind::Keyword
                    };
                    (
                        if after_dot {
                            source
                        } else {
                            self.keyword(sym, span)
                        },
                        kind,
                    )
                }
                TokenKind::Sym(_) => (source, Kind::Symbol),
                // `i` is only a keyword as the `in` of a Norwegian `for`.
                TokenKind::Ident(_) if self.marks.for_in.contains(&span.start) => {
                    (self.keyword("in", span), Kind::Keyword)
                }
                TokenKind::Str(_) => {
                    let text = self.strings.get(&span.start).map_or(source, String::as_str);
                    (text, Kind::Word)
                }
                _ => (source, Kind::Word),
            };
            let piece = Piece {
                span,
                text,
                kind,
                after_dot,
            };
            after_dot = matches!(text, "." | "?.");
            pieces.push(piece);
        }
        for &span in comments {
            let text = self.src[span.start..span.end].trim_end();
            let kind = if text.starts_with('#') {
                Kind::Directive
            } else {
                Kind::Comment
            };
            pieces.push(Piece {
                span,
                text,
                kind,
                after_dot: false,
            });
        }
        pieces.sort_by_key(|p| p.span.start);
        pieces
    }

    /// How to write the keyword `english` (as the lexer reports it).
    fn keyword(&self, english: &'static str, span: Span) -> &'a str {
        let source = &self.src[span.start..span.end];
        if self.keywords == Keywords::Keep {
            return source;
        }
        if !self.norwegian {
            return english;
        }
        if english == "in" {
            return if self.marks.for_in.contains(&span.start) {
                "i"
            } else {
                "in"
            };
        }
        NORWEGIAN
            .iter()
            .find(|(_, en)| *en == english)
            .map_or(english, |(no, _)| no)
    }

    /// Rewrites every string literal that has interpolations, translating
    /// the keywords inside them. Empty when keywords are kept.
    fn translate_strings(&self, tokens: &[Token]) -> HashMap<usize, String> {
        let mut out = HashMap::new();
        if self.keywords == Keywords::Keep {
            return out;
        }
        for token in tokens {
            if let TokenKind::Str(pieces) = &token.kind
                && pieces.iter().any(|p| matches!(p, StrPiece::Interp(_)))
            {
                out.insert(token.span.start, self.translate_string(token.span, pieces));
            }
        }
        out
    }

    fn translate_string(&self, span: Span, pieces: &[StrPiece]) -> String {
        let mut out = String::new();
        let mut cursor = span.start;
        for piece in pieces {
            if let StrPiece::Interp(range) = piece {
                out.push_str(&self.src[cursor..range.start]);
                out.push_str(&self.translate_code(*range));
                cursor = range.end;
            }
        }
        out.push_str(&self.src[cursor..span.end]);
        out
    }

    /// The code inside an interpolation with its keywords translated and
    /// everything else, spacing included, as written.
    fn translate_code(&self, range: Span) -> String {
        let Ok(lexed) = lex_range(self.src, range, self.source_norwegian) else {
            return self.src[range.start..range.end].to_string();
        };
        let mut out = String::new();
        let mut cursor = range.start;
        let mut after_dot = false;
        for token in lexed.tokens.iter().filter(|t| t.kind != TokenKind::Eof) {
            let span = token.span;
            out.push_str(&self.src[cursor..span.start]);
            let source = &self.src[span.start..span.end];
            match &token.kind {
                TokenKind::Sym(sym)
                    if sym.starts_with(|c: char| c.is_alphabetic()) && !after_dot =>
                {
                    out.push_str(self.keyword(sym, span));
                }
                TokenKind::Ident(_) if self.marks.for_in.contains(&span.start) => {
                    out.push_str(self.keyword("in", span));
                }
                TokenKind::Str(pieces) => out.push_str(&self.translate_string(span, pieces)),
                _ => out.push_str(source),
            }
            after_dot = matches!(token.kind, TokenKind::Sym("." | "?."));
            cursor = span.end;
        }
        out.push_str(&self.src[cursor..range.end]);
        out
    }

    fn print(&self, tokens: &[crate::Token], comments: &[Span]) -> String {
        let pieces = self.pieces(tokens, comments);
        let mut out = String::with_capacity(self.src.len() + 64);
        // A language version in the directive stays (D166).
        let version = pieces
            .iter()
            .find(|p| p.kind == Kind::Directive)
            .and_then(|p| directive_version(p.text));
        match (self.keywords, version) {
            (Keywords::Norwegian, Some(v)) => out.push_str(&format!("#språk norsk versjon {v}\n")),
            (Keywords::Norwegian, None) => out.push_str("#språk norsk\n"),
            (Keywords::English, Some(v)) => out.push_str(&format!("#version {v}\n")),
            _ => {}
        }
        // Indentation of the line each open bracket started on.
        let mut open: Vec<usize> = Vec::new();
        let mut prev: Option<Piece> = None;
        let mut prev_token: Option<Piece> = None;
        let mut line_start = true;
        let mut line_level = 0;
        for piece in pieces {
            if piece.kind == Kind::Directive {
                // Replaced by the mode's own directive (or none).
                if self.keywords == Keywords::Keep {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str(piece.text);
                    out.push('\n');
                }
                prev = None;
                line_start = true;
                continue;
            }
            if let Some(p) = prev {
                let gap = &self.src[p.span.end..piece.span.start];
                let breaks = gap.matches('\n').count();
                if breaks > 0 {
                    out.push('\n');
                    if breaks > 1 {
                        out.push('\n');
                    }
                    line_start = true;
                }
            }
            if line_start {
                let closer = matches!(piece.text, "}" | ")" | "]") && piece.kind == Kind::Symbol;
                let mut level = match (open.last(), closer) {
                    (Some(&indent), true) => indent,
                    (Some(&indent), false) => indent + 1,
                    (None, _) => 0,
                };
                if piece.kind != Kind::Comment && self.continues(prev_token, piece) {
                    level += 1;
                }
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&"    ".repeat(level));
                line_start = false;
                if piece.kind == Kind::Symbol && matches!(piece.text, "{" | "(" | "[") {
                    open.push(level);
                } else if closer {
                    open.pop();
                }
                out.push_str(piece.text);
                line_level = level;
            } else {
                if let Some(p) = prev
                    && self.space(p, piece)
                {
                    out.push(' ');
                }
                out.push_str(piece.text);
                self.track(&mut open, piece, &mut line_level);
            }
            prev = Some(piece);
            if piece.kind != Kind::Comment {
                prev_token = Some(piece);
            }
        }
        let mut lines: Vec<&str> = out.lines().map(str::trim_end).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            return String::new();
        }
        lines.join("\n") + "\n"
    }

    /// Updates the bracket stack for a piece that was not first on its line.
    /// A bracket opened later on a line belongs to that line's level; once
    /// the line has closed a bracket from an earlier line, it belongs to the
    /// level that bracket was opened on (so `b: Int) {` after a long
    /// parameter list gives the body one indent, not two).
    fn track(&self, open: &mut Vec<usize>, piece: Piece, line_level: &mut usize) {
        if piece.kind != Kind::Symbol {
            return;
        }
        match piece.text {
            "{" | "(" | "[" => open.push(*line_level),
            "}" | ")" | "]" => {
                if let Some(level) = open.pop() {
                    *line_level = (*line_level).min(level);
                }
            }
            _ => {}
        }
    }

    /// The line starting with `next` continues the expression on the line
    /// before: that line ended with a binary operator, or this one starts
    /// a method chain.
    fn continues(&self, prev: Option<Piece>, next: Piece) -> bool {
        let Some(prev) = prev else { return false };
        let ends_with_operator = prev.kind == Kind::Symbol
            && is_binary(prev.text)
            && !self.marks.angles.contains(&prev.span.start)
            && !self.marks.prefix.contains(&prev.span.start);
        let chain = matches!(next.text, "." | "?.")
            && next.kind == Kind::Symbol
            && !self.marks.leading_dots.contains(&next.span.start);
        ends_with_operator || chain
    }

    /// Whether to write a space between two pieces on the same line.
    fn space(&self, a: Piece, b: Piece) -> bool {
        if a.kind == Kind::Comment && matches!(b.text, "," | ";" | ")" | "]") {
            return false;
        }
        if a.kind == Kind::Comment || b.kind == Kind::Comment {
            return true;
        }
        // `3 .25` is a member of 3; written `3.25` it would be a Float.
        if a.kind == Kind::Word
            && a.text.starts_with(|c: char| c.is_ascii_digit())
            && !a.after_dot
            && b.kind == Kind::Symbol
            && b.text == "."
        {
            return true;
        }
        let touched = a.span.end == b.span.start;
        let angle = |p: Piece| p.kind == Kind::Symbol && self.marks.angles.contains(&p.span.start);
        let prefix = |p: Piece| p.kind == Kind::Symbol && self.marks.prefix.contains(&p.span.start);
        let word_like = |p: Piece| {
            p.kind == Kind::Word || (p.kind == Kind::Symbol && matches!(p.text, ")" | "]" | "}"))
        };
        let (x, y) = (a.text, b.text);
        let sym = |p: Piece, t: &str| p.kind == Kind::Symbol && p.text == t;
        if b.kind == Kind::Symbol && matches!(y, "," | ";" | ")" | "]" | ":") {
            return false;
        }
        if a.kind == Kind::Symbol && matches!(x, "(" | "[" | "@" | "." | "?.") {
            return false;
        }
        let type_mark =
            |p: Piece| p.kind == Kind::Symbol && self.marks.type_marks.contains(&p.span.start);
        if sym(b, "?.") || sym(b, "?") || type_mark(b) {
            return false;
        }
        if sym(b, ".") {
            return self.marks.leading_dots.contains(&b.span.start);
        }
        if prefix(a) {
            return false;
        }
        if (angle(a) && sym(a, "<")) || angle(b) {
            return false;
        }
        if angle(a) && sym(a, ">") {
            return !matches!(y, "(" | "?" | "." | "!");
        }
        if sym(a, ">") && sym(b, ">") && touched {
            return false;
        }
        if sym(a, "?") || type_mark(a) {
            return !matches!(y, "?" | "??" | "!" | "(");
        }
        if sym(b, "!") && !prefix(b) {
            return false;
        }
        if sym(a, "!") {
            return !matches!(y, "(" | "[" | "!");
        }
        if sym(b, "(") {
            return if word_like(a) { !touched } else { true };
        }
        if sym(b, "[") {
            return !word_like(a);
        }
        if sym(a, "{") {
            return !sym(b, "}");
        }
        if sym(b, "{") || sym(b, "}") {
            return true;
        }
        if matches!(x, "..<" | "...") || matches!(y, "..<" | "...") {
            return false;
        }
        true
    }
}

/// The top-level tokens and, recursively, the tokens of every string
/// interpolation, each as its own list.
fn token_lists(src: &str, tokens: &[Token], norwegian: bool) -> Vec<Vec<Token>> {
    let mut lists = vec![tokens.to_vec()];
    let mut next = 0;
    while next < lists.len() {
        let mut found = Vec::new();
        for token in &lists[next] {
            if let TokenKind::Str(pieces) = &token.kind {
                for piece in pieces {
                    if let StrPiece::Interp(range) = piece
                        && let Ok(lexed) = lex_range(src, *range, norwegian)
                    {
                        found.push(lexed.tokens);
                    }
                }
            }
        }
        lists.extend(found);
        next += 1;
    }
    lists
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> String {
        format(src, Keywords::Keep).unwrap_or_else(|e| panic!("{e:?}"))
    }

    #[test]
    fn spacing_rules() {
        let src = "fn  f<T:P&Q>( a:[Int] ,b : S<S<Int>>?)->Int{\nlet x=-a[0]+b!.c?.d(1,2)*f (3)\nlet r=0 ..< 10\nlet k = Kolonne(avstand:.m){Tekst(\"a\")}\nif !ok&&x>>2>1{return}\nmatch v{.a(x)=>x\n-1...3=>0\n_ =>  1}\n}\n";
        assert_eq!(
            fmt(src),
            "fn f<T: P & Q>(a: [Int], b: S<S<Int>>?) -> Int {\n    let x = -a[0] + b!.c?.d(1, 2) * f (3)\n    let r = 0..<10\n    let k = Kolonne(avstand: .m) { Tekst(\"a\") }\n    if !ok && x >> 2 > 1 { return }\n    match v { .a(x) => x\n        -1...3 => 0\n        _ => 1 }\n}\n"
        );
    }

    #[test]
    fn indentation_and_blank_lines() {
        let src = "\n\nstruct S {\n      var a = 1\n\n\n\n  fn f() {\n if a {\n         g(1,\n   2)\n   }\n   }\n}\n\n\n";
        assert_eq!(
            fmt(src),
            "struct S {\n    var a = 1\n\n    fn f() {\n        if a {\n            g(1,\n                2)\n        }\n    }\n}\n"
        );
    }

    #[test]
    fn body_after_a_long_parameter_list_is_indented_once() {
        let src = "fn f(a: Int /* x */, // y\nb: Int) {\ng(a)\n}\n";
        assert_eq!(
            fmt(src),
            "fn f(a: Int /* x */, // y\n    b: Int) {\n    g(a)\n}\n"
        );
    }

    #[test]
    fn continuation_lines_are_indented_once() {
        let src =
            "fn f() {\nlet x = a +\nb +\nc\nlet y = liste\n.filter { v in v > 0 }\n?.first\n}\n";
        assert_eq!(
            fmt(src),
            "fn f() {\n    let x = a +\n        b +\n        c\n    let y = liste\n        .filter { v in v > 0 }\n        ?.first\n}\n"
        );
    }

    #[test]
    fn comments_stay_where_they_were() {
        let src = "// top\nfn f() { // after brace\n  /* block */ let a = 1 // end\n    // own line\n}\n/// doc\nfn g() {}";
        assert_eq!(
            fmt(src),
            "// top\nfn f() { // after brace\n    /* block */ let a = 1 // end\n    // own line\n}\n/// doc\nfn g() {}\n"
        );
    }

    #[test]
    fn keyword_modes() {
        let en = "fn f(tall: [Int]) -> Int {\n    for t in tall {\n        if t > 0 { return t }\n    }\n    let g = { x in x }\n    0\n}\n";
        let no = format(en, Keywords::Norwegian).unwrap();
        assert_eq!(
            no,
            "#språk norsk\nfunksjon f(tall: [Int]) -> Int {\n    for t i tall {\n        hvis t > 0 { returner t }\n    }\n    la g = { x in x }\n    0\n}\n"
        );
        assert_eq!(format(&no, Keywords::English).unwrap(), en);
        assert_eq!(format(&no, Keywords::Keep).unwrap(), no);
        // A member named like a keyword is a name, not a keyword.
        let member = "fn f() {\n    klokke.match(1)\n}\n";
        assert!(
            format(member, Keywords::Norwegian)
                .unwrap()
                .contains("klokke.match(1)")
        );
    }

    #[test]
    fn switching_refuses_names_that_would_become_keywords() {
        let errs = format("fn f() {\n    let la = 1\n}\n", Keywords::Norwegian).unwrap_err();
        assert_eq!(
            errs[0].message,
            "'la' is a keyword in Norwegian mode; rename it before switching"
        );
    }

    #[test]
    fn optional_marks_stay_on_the_type() {
        let src = "fn f(a: Int??, b: [Int?]?) {\n    let c: S<Int?>?? = a??b\n}\n";
        assert_eq!(
            fmt(src),
            "fn f(a: Int??, b: [Int?]?) {\n    let c: S<Int?>?? = a ?? b\n}\n"
        );
    }

    #[test]
    fn review_cases_format_and_switch_mode() {
        // Each must format in every mode and come back unchanged.
        for src in [
            "fn f() {\n    let d = 3 .25\n    let e = (3 .4)\n    let t = x.0.1\n}\n",
            "import a.hvis.c as d\n",
            "fn f() {\n    Kolonne(avstand: .hvis)\n    match v { .la => 1, _ => 2 }\n}\n",
            "fn f() {\n    print(\"v \\(if i > 1 { 1 } else { 2 }) \\(\"x \\(a.la)\")\")\n}\n",
        ] {
            assert_eq!(fmt(src), src, "{src:?}");
            let no = format(src, Keywords::Norwegian).unwrap_or_else(|e| panic!("{src:?}: {e:?}"));
            assert_eq!(format(&no, Keywords::English).unwrap(), src, "{no:?}");
        }
        let no = format(
            "fn f() {\n    print(\"\\(if a { 1 } else { 2 })\")\n}\n",
            Keywords::Norwegian,
        );
        assert!(no.unwrap().contains("\\(hvis a { 1 } ellers { 2 })"));
        assert_eq!(
            fmt("fn f(a: Int /* x */, b: Int) {}\n"),
            "fn f(a: Int /* x */, b: Int) {}\n"
        );
        // A member of a number keeps its space, whatever spacing it had.
        assert_eq!(
            fmt("fn f() {\n    g(3. 4, 2\t.0)\n}\n"),
            "fn f() {\n    g(3 .4, 2 .0)\n}\n"
        );
    }

    #[test]
    fn names_inside_interpolations_are_checked_before_switching() {
        let errs = format(
            "fn f() {\n    print(\"\\(sann)\")\n}\n",
            Keywords::Norwegian,
        )
        .unwrap_err();
        assert_eq!(
            errs[0].message,
            "'sann' is a keyword in Norwegian mode; rename it before switching"
        );
    }

    #[test]
    fn directive_after_a_comment_stays_a_directive() {
        let src = "// SPDX\n#språk norsk\nfunksjon f() {}\n";
        assert_eq!(fmt(src), src);
        let en = format(src, Keywords::English).unwrap();
        assert_eq!(en, "// SPDX\nfn f() {}\n");
    }

    #[test]
    fn the_language_version_survives_every_mode() {
        for src in [
            "#versjon 11\nfn f() {}\n",
            "#lang en version 11\nfn f() {}\n",
            "#språk norsk versjon 11 // note\nfunksjon f() {}\n",
        ] {
            let no = format(src, Keywords::Norwegian).unwrap();
            let en = format(src, Keywords::English).unwrap();
            assert!(no.starts_with("#språk norsk versjon 11\n"), "{no}");
            assert!(en.starts_with("#version 11\n"), "{en}");
            assert!(format(src, Keywords::Keep).unwrap().contains("11"));
        }
        // Without a version, as before.
        assert!(
            format("fn f() {}\n", Keywords::Norwegian)
                .unwrap()
                .starts_with("#språk norsk\nfunksjon")
        );
        assert_eq!(
            format("#språk norsk\nfunksjon f() {}\n", Keywords::English).unwrap(),
            "fn f() {}\n"
        );
    }

    #[test]
    fn files_with_errors_are_not_formatted() {
        assert!(format("fn f( {", Keywords::Keep).is_err());
        assert_eq!(fmt(""), "");
        assert_eq!(fmt("\n\n// only\n\n"), "// only\n");
    }
}
