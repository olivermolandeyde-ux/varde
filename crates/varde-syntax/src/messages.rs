// SPDX-License-Identifier: Apache-2.0
//! The catalogue of diagnostics: a stable code and a Norwegian text for
//! every English message the compiler can produce.
//!
//! Messages are created in English where the error is found. This table
//! gives each its code and translation, so adding a diagnostic means adding
//! one line here; the test `diagnostics::every_message_is_in_the_catalogue`
//! and the fuzzer fail if one is missing.

/// `(code, English template, Norwegian template)`. `{}` stands for a part
/// that varies (a name, a character). Specific entries come before general
/// ones, because the first template that fits is used.
const CATALOGUE: &[(&str, &str, &str)] = &[
    // Lexer
    ("E0001", "unexpected character '{}'", "uventet tegn '{}'"),
    (
        "E0002",
        "comment is never closed; add '*/'",
        "kommentaren lukkes aldri; legg til '*/'",
    ),
    (
        "E0003",
        "a '#' directive must be the first line of the file, and there can be only one",
        "et '#'-direktiv må stå på første linje i fila, og det kan bare være ett",
    ),
    (
        "E0004",
        "unknown directive; write '#språk norsk' or '#lang en'",
        "ukjent direktiv; skriv '#språk norsk' eller '#lang en'",
    ),
    (
        "E0005",
        "a number cannot be followed directly by a letter",
        "et tall kan ikke ha en bokstav rett etter seg",
    ),
    (
        "E0006",
        "number is too large for a Float",
        "tallet er for stort for en Float",
    ),
    (
        "E0007",
        "expected digits after the number prefix",
        "forventet sifre etter tallprefikset",
    ),
    (
        "E0008",
        "number is too large for a 64-bit integer",
        "tallet er for stort for et 64-bits heltall",
    ),
    (
        "E0009",
        "strings are nested too deeply",
        "strenger er nøstet for dypt",
    ),
    (
        "E0010",
        "string is missing its closing quote (\")",
        "strengen mangler avsluttende anførselstegn (\")",
    ),
    (
        "E0011",
        "bad \\u{...} escape; write a Unicode code point in hex, like \\u{1F600}",
        "ugyldig \\u{...}; skriv et Unicode-kodepunkt i hex, som \\u{1F600}",
    ),
    (
        "E0012",
        "unknown escape in string; use \\n, \\t, \\r, \\0, \\\\, \\\", \\u{...} or \\(...)",
        "ukjent escape-tegn i strengen; bruk \\n, \\t, \\r, \\0, \\\\, \\\", \\u{...} eller \\(...)",
    ),
    (
        "E0013",
        "interpolation is never closed; add ')'",
        "interpolasjonen lukkes aldri; legg til ')'",
    ),
    (
        "E0014",
        "combining accent found; write accented letters as one character (Unicode NFC form), for example 'å' instead of 'a' + ring",
        "løst aksenttegn funnet; skriv bokstaver med aksent som ett tegn (Unicode NFC), for eksempel 'å' i stedet for 'a' + ring",
    ),
    // Parser
    (
        "E0101",
        "code is nested too deeply (limit 100)",
        "koden er nøstet for dypt (grense 100)",
    ),
    (
        "E0102",
        "expression is too long or too deeply nested (limit 1000); split it up",
        "uttrykket er for langt eller for dypt nøstet (grense 1000); del det opp",
    ),
    (
        "E0103",
        "too many '?' on one type (limit 8)",
        "for mange '?' på én type (grense 8)",
    ),
    (
        "E0104",
        "this modifier is written twice",
        "denne modifikatoren står to ganger",
    ),
    (
        "E0105",
        "comparison and range operators cannot be chained; use '&&' or parentheses",
        "sammenlignings- og områdeoperatorer kan ikke kjedes; bruk '&&' eller parenteser",
    ),
    (
        "E0106",
        "expected a line break or ';' before this",
        "forventet linjeskift eller ';' før dette",
    ),
    (
        "E0107",
        "expected a declaration: fn, struct, class, enum, protocol, extend, const, app, component or service",
        "forventet en deklarasjon: fn, struct, class, enum, protocol, extend, const, app, komponent eller tjeneste",
    ),
    ("E0108", "expected an expression", "forventet et uttrykk"),
    (
        "E0109",
        "expected a statement or '}'",
        "forventet en setning eller '}'",
    ),
    ("E0110", "expected a type", "forventet en type"),
    ("E0111", "expected a pattern", "forventet et mønster"),
    (
        "E0112",
        "expected a member (let, var, fn, const, ...) or '}'",
        "forventet et medlem (let, var, fn, const, ...) eller '}'",
    ),
    (
        "E0113",
        "expected ')' to end the interpolation",
        "forventet ')' for å avslutte interpolasjonen",
    ),
    (
        "E0114",
        "expected '->' and a result type",
        "forventet '->' og en resultattype",
    ),
    (
        "E0115",
        "expected 'in' after the loop variable",
        "forventet 'in' etter løkkevariabelen",
    ),
    (
        "E0116",
        "expected 'var' or 'let' after 'weak'",
        "forventet 'var' eller 'let' etter 'weak'",
    ),
    (
        "E0117",
        "expected '{' to start the function body",
        "forventet '{' for å starte funksjonskroppen",
    ),
    (
        "E0118",
        "expected a function requirement ('fn ...') or '}'",
        "forventet et funksjonskrav ('fn ...') eller '}'",
    ),
    ("E0119", "expected a number", "forventet et tall"),
    (
        "E0120",
        "expected a type parameter name between '<' and '>'",
        "forventet navn på en typeparameter mellom '<' og '>'",
    ),
    ("E0121", "expected 'if'", "forventet 'if'"),
    (
        "E0122",
        "'{}' is a Norwegian keyword, but this file is in English mode",
        "'{}' er et norsk nøkkelord, men denne fila er i engelsk modus",
    ),
    (
        "E0123",
        "unknown word '{}'; did you mean '{}'?",
        "ukjent ord '{}'; mente du '{}'?",
    ),
    (
        "E0124",
        "'=' assigns; to compare two values use '=='",
        "'=' tilordner; bruk '==' for å sammenligne to verdier",
    ),
    (
        "E0125",
        "this '{' is never closed; add '}' before the next declaration",
        "denne '{' lukkes aldri; legg til '}' før neste deklarasjon",
    ),
    (
        "E0127",
        "expected ':' between the name and its type",
        "forventet ':' mellom navnet og typen",
    ),
    (
        "E0128",
        "enum cases are written without 'case'",
        "tilfeller i en enum skrives uten 'case'",
    ),
    (
        "E0126",
        "too many errors; stopping after 50",
        "for mange feil; stopper etter 50",
    ),
    // Formatter
    (
        "E0501",
        "formatting would change the meaning of this file; the file was left as it is (this is a bug in varde fmt)",
        "formatering ville endret betydningen av fila; fila er ikke endret (dette er en feil i varde fmt)",
    ),
    (
        "E0502",
        "'{}' is a keyword in Norwegian mode; rename it before switching",
        "'{}' er et nøkkelord i norsk modus; gi det nytt navn før du bytter",
    ),
    // Contract files (.vapi)
    (
        "E0401",
        "expected a version number like 0.2",
        "forventet et versjonsnummer som 0.2",
    ),
    (
        "E0402",
        "expected a line break before this declaration",
        "forventet linjeskift før denne deklarasjonen",
    ),
    (
        "E0403",
        "handle '{}' is declared twice",
        "håndtaket '{}' er deklarert to ganger",
    ),
    (
        "E0404",
        "'{}' is declared twice",
        "'{}' er deklarert to ganger",
    ),
    (
        "E0405",
        "expected 'handle', 'fn', 'async fn', 'blocking fn' or 'event'",
        "forventet 'handle', 'fn', 'async fn', 'blocking fn' eller 'event'",
    ),
    (
        "E0406",
        "host function '{}' must take a handle as its first parameter",
        "vertsfunksjonen '{}' må ta et håndtak som første parameter",
    ),
    (
        "E0407",
        "unknown type '{}'; declare it with 'handle {}'",
        "ukjent type '{}'; deklarer den med 'handle {}'",
    ),
    // Checker
    (
        "E0201",
        "'print' is built in and cannot be redefined",
        "'print' er innebygd og kan ikke defineres på nytt",
    ),
    (
        "E0202",
        "function '{}' is defined more than once",
        "funksjonen '{}' er definert mer enn én gang",
    ),
    (
        "E0203",
        "no 'main' function; add: fn main() { }",
        "ingen 'main'-funksjon; legg til: fn main() { }",
    ),
    (
        "E0204",
        "'print' takes exactly one string",
        "'print' tar nøyaktig én streng",
    ),
    ("E0205", "unknown function '{}'", "ukjent funksjon '{}'"),
    (
        "E0206",
        "function '{}' takes no arguments",
        "funksjonen '{}' tar ingen argumenter",
    ),
    (
        "E0290",
        "'import' is valid Varde, but the compiler cannot generate code for it yet",
        "'import' er gyldig Varde, men kompilatoren kan ikke lage kode for det ennå",
    ),
    (
        "E0291",
        "this declaration is valid Varde, but the compiler cannot generate code for it yet",
        "denne deklarasjonen er gyldig Varde, men kompilatoren kan ikke lage kode for den ennå",
    ),
    (
        "E0292",
        "function '{}' has a statement that is valid Varde, but the compiler cannot generate code for it yet",
        "funksjonen '{}' har en setning som er gyldig Varde, men kompilatoren kan ikke lage kode for den ennå",
    ),
    (
        "E0293",
        "this argument to 'print' is valid Varde, but the compiler cannot generate code for it yet; use a plain string",
        "dette argumentet til 'print' er gyldig Varde, men kompilatoren kan ikke lage kode for det ennå; bruk en vanlig streng",
    ),
    // Lowering (only reachable if the checker was skipped)
    (
        "E0301",
        "file uses declarations that are not supported yet",
        "fila bruker deklarasjoner som ikke er støttet ennå",
    ),
    (
        "E0302",
        "statement is not supported yet",
        "setningen er ikke støttet ennå",
    ),
    ("E0303", "no 'main' function", "ingen 'main'-funksjon"),
    // Must be last: every other "expected ..." message.
    ("E0100", "expected {}", "forventet {}"),
];

/// What may follow "expected" in the general message E0100.
const PHRASES: &[(&str, &str)] = &[
    ("'(' after the function name", "'(' etter funksjonsnavnet"),
    (
        "'(' to start the component's parameters",
        "'(' for å starte komponentens parametre",
    ),
    (
        "'(' to start the parameter types of a function type",
        "'(' for å starte parametertypene i en funksjonstype",
    ),
    (
        "':' and a handle type after the name",
        "':' og en håndtak-type etter navnet",
    ),
    (
        "':' and a type after the parameter name",
        "':' og en type etter parameternavnet",
    ),
    ("':' between key and value", "':' mellom nøkkel og verdi"),
    (
        "'=' after the pattern in 'let'",
        "'=' etter mønsteret i 'let'",
    ),
    (
        "'=' and a value; a constant must have a value",
        "'=' og en verdi; en konstant må ha en verdi",
    ),
    ("'=>' after the pattern", "'=>' etter mønsteret"),
    (
        "'else' after the guard condition",
        "'else' etter betingelsen i guard",
    ),
    (
        "'{' after the value to match on",
        "'{' etter verdien det skal velges på",
    ),
    ("'{' to start the body", "'{' for å starte kroppen"),
    (
        "'{' to start the protocol body",
        "'{' for å starte protokollkroppen",
    ),
    ("a case name", "et navn på et tilfelle"),
    ("a case name after '.'", "et navn på et tilfelle etter '.'"),
    (
        "a constant name after 'const'",
        "et konstantnavn etter 'const'",
    ),
    ("a field name", "et feltnavn"),
    ("a function name", "et funksjonsnavn"),
    ("a function name after 'fn'", "et funksjonsnavn etter 'fn'"),
    ("a handle type name", "et navn på en håndtak-type"),
    ("a message name", "et meldingsnavn"),
    ("a module name", "et modulnavn"),
    (
        "a module name after 'import'",
        "et modulnavn etter 'import'",
    ),
    ("a name", "et navn"),
    ("a name after '.'", "et navn etter '.'"),
    ("a name after 'as'", "et navn etter 'as'"),
    ("a parameter name", "et parameternavn"),
    ("a protocol name", "et protokollnavn"),
    ("a type", "en type"),
    ("a type name", "et typenavn"),
    ("a type parameter name", "et navn på en typeparameter"),
    (
        "a type: i32, i64, f64 or a handle",
        "en type: i32, i64, f64 eller et håndtak",
    ),
    ("an attribute name after '@'", "et attributtnavn etter '@'"),
];

/// A message's entry in the catalogue.
pub struct Entry {
    pub code: &'static str,
    pub norwegian: String,
    /// False if some part had no translation (a bug in the tables above).
    pub complete: bool,
}

/// Code used for messages that are missing from the catalogue.
pub const UNKNOWN: &str = "E0000";

/// The variable parts of `message` if it fits `template`.
fn fit<'a>(template: &str, message: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = template.split("{}");
    let mut rest = message.strip_prefix(parts.next()?)?;
    let mut args = Vec::new();
    let parts: Vec<&str> = parts.collect();
    for (i, part) in parts.iter().enumerate() {
        // The last literal part must end the message; earlier ones are
        // found from the left.
        let at = if i + 1 == parts.len() {
            rest.len()
                .checked_sub(part.len())
                .filter(|&at| rest.is_char_boundary(at) && rest[at..] == **part)?
        } else {
            rest.find(part)?
        };
        args.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(args)
}

/// Translates what follows "expected": a table phrase, or quoted symbols
/// such as `')'` and `',' or ']'`, which read the same in both languages.
fn phrase(english: &str) -> Option<String> {
    if let Some((_, norwegian)) = PHRASES.iter().find(|(en, _)| *en == english) {
        return Some(norwegian.to_string());
    }
    let symbols = english
        .split(" or ")
        .all(|s| s.len() >= 3 && s.starts_with('\'') && s.ends_with('\''));
    symbols.then(|| english.replace(" or ", " eller "))
}

/// Looks up the code and Norwegian text of an English message.
pub fn lookup(message: &str) -> Entry {
    for (code, english, norwegian) in CATALOGUE {
        let Some(args) = fit(english, message) else {
            continue;
        };
        let mut complete = true;
        let mut args = args.into_iter();
        let mut text = String::new();
        for (i, part) in norwegian.split("{}").enumerate() {
            if i > 0 {
                let arg = args.next().unwrap_or("");
                match phrase(arg).filter(|_| *code == "E0100") {
                    Some(translated) => text.push_str(&translated),
                    None => {
                        complete &= *code != "E0100";
                        text.push_str(arg);
                    }
                }
            }
            text.push_str(part);
        }
        return Entry {
            code,
            norwegian: text,
            complete,
        };
    }
    Entry {
        code: UNKNOWN,
        norwegian: message.to_string(),
        complete: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_fit_and_translate() {
        let e = lookup("unexpected character '§'");
        assert_eq!(
            (e.code, e.norwegian.as_str(), e.complete),
            ("E0001", "uventet tegn '§'", true)
        );
        let e = lookup("unknown type 'File'; declare it with 'handle File'");
        assert_eq!(
            e.norwegian,
            "ukjent type 'File'; deklarer den med 'handle File'"
        );
        let e = lookup("expected ',' or ')'");
        assert_eq!(
            (e.code, e.norwegian.as_str(), e.complete),
            ("E0100", "forventet ',' eller ')'", true)
        );
        let e = lookup("expected a function name after 'fn'");
        assert_eq!(e.norwegian, "forventet et funksjonsnavn etter 'fn'");
        assert_eq!(lookup("expected an expression").code, "E0108");
        assert_eq!(lookup("handle 'A' is declared twice").code, "E0403");
        assert_eq!(lookup("'f' is declared twice").code, "E0404");
    }

    #[test]
    fn missing_entries_are_visible() {
        assert_eq!(lookup("something nobody wrote down").code, UNKNOWN);
        assert!(!lookup("expected a banana").complete);
    }

    #[test]
    fn codes_are_unique_and_every_text_differs_by_language() {
        for (i, (code, english, norwegian)) in CATALOGUE.iter().enumerate() {
            assert!(
                CATALOGUE[..i].iter().all(|(c, _, _)| c != code),
                "{code} twice"
            );
            assert_ne!(english, norwegian, "{code} is not translated");
            assert_eq!(
                english.matches("{}").count(),
                norwegian.matches("{}").count(),
                "{code}"
            );
        }
        for (english, norwegian) in PHRASES {
            assert_ne!(english, norwegian);
        }
    }
}
