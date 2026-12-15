// SPDX-License-Identifier: LicenseRef-VTL-1.0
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
    (
        "E0015",
        "unknown language version '{}'; this compiler knows versions 1 to 11",
        "ukjent språkversjon '{}'; denne kompilatoren kjenner versjon 1 til 11",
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
        "expected a declaration: fn, struct, class, enum, protocol, extend, const, app, component, service or kompilator",
        "forventet en deklarasjon: fn, struct, class, enum, protocol, extend, const, app, komponent, tjeneste eller kompilator",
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
        "E0294",
        "this is valid Varde, but the compiler cannot generate code for it yet",
        "dette er gyldig Varde, men kompilatoren kan ikke lage kode for det ennå",
    ),
    (
        "E0295",
        "this file has several units ({}); choose one with --unit",
        "denne filen har flere enheter ({}); velg én med --unit",
    ),
    (
        "E0296",
        "no app or service named '{}'",
        "ingen app eller tjeneste heter '{}'",
    ),
    (
        "E0297",
        "services are not compiled yet",
        "tjenester kompileres ikke ennå",
    ),
    (
        "E0310",
        "'comptime' code divided by zero when the compiler ran it",
        "'comptime'-kode delte på null da kompilatoren kjørte den",
    ),
    (
        "E0311",
        "'comptime' code ran for more than 10000000 steps or called itself more than 250 deep; is there an endless loop or endless recursion?",
        "'comptime'-kode kjørte mer enn 10000000 steg eller kalte seg selv mer enn 250 ganger i dybden; er det en uendelig løkke eller uendelig rekursjon?",
    ),
    (
        "E0312",
        "'comptime' code cannot use local variables or parameters; it runs before the program does",
        "'comptime'-kode kan ikke bruke lokale variabler eller parametere; den kjører før programmet gjør det",
    ),
    (
        "E0313",
        "'comptime' code overflowed a number when the compiler ran it",
        "'comptime'-kode ga talloverflyt da kompilatoren kjørte den",
    ),
    (
        "E0314",
        "'comptime' code failed a check when the compiler ran it (an index out of range, a nil that was unwrapped, or a number that does not fit its type)",
        "'comptime'-kode feilet en sjekk da kompilatoren kjørte den (en indeks utenfor listen, en nil som ble pakket ut, eller et tall som ikke passer i typen sin)",
    ),
    (
        "E0315",
        "'comptime' code threw an error when the compiler ran it",
        "'comptime'-kode kastet en feil da kompilatoren kjørte den",
    ),
    // Type checker (V3)
    (
        "E1000",
        "expected '{}', found '{}'",
        "forventet '{}', fant '{}'",
    ),
    (
        "E1001",
        "a 'let' or 'var' without a value needs a type",
        "en 'let' eller 'var' uten verdi trenger en type",
    ),
    (
        "E1002",
        "this expression has no value to store",
        "dette uttrykket har ingen verdi som kan lagres",
    ),
    (
        "E1003",
        "this function must return a value of type '{}'",
        "denne funksjonen må returnere en verdi av typen '{}'",
    ),
    (
        "E1004",
        "'break' and 'continue' can only be used inside a loop",
        "'break' og 'continue' kan bare brukes inne i en løkke",
    ),
    (
        "E1005",
        "'throw' needs a function marked 'throws' or a surrounding 'do' with 'catch'",
        "'throw' krever en funksjon merket 'throws' eller en omsluttende 'do' med 'catch'",
    ),
    (
        "E1006",
        "the 'else' of a 'guard' must leave the scope (return, throw, break or continue)",
        "'else' i en 'guard' må forlate skopet (return, throw, break eller continue)",
    ),
    (
        "E1007",
        "a 'vis' block can only contain views; this is '{}'",
        "en 'vis'-blokk kan bare inneholde visninger; dette er '{}'",
    ),
    (
        "E1008",
        "'{}' cannot be thrown; error types must conform to 'Error'",
        "'{}' kan ikke kastes; feiltyper må følge 'Error'",
    ),
    (
        "E1009",
        "'{}' cannot be used in a 'for' loop; it is not a sequence",
        "'{}' kan ikke brukes i en 'for'-løkke; det er ikke en sekvens",
    ),
    (
        "E1010",
        "a 'vis' block cannot change state; do it in an event closure such as Knapp(\"...\") { ... }",
        "en 'vis'-blokk kan ikke endre tilstand; gjør det i en hendelses-closure som Knapp(\"...\") { ... }",
    ),
    (
        "E1011",
        "'{}' is a 'let' constant and cannot be changed; declare it with 'var'",
        "'{}' er en 'let'-konstant og kan ikke endres; deklarer den med 'var'",
    ),
    (
        "E1012",
        "field '{}' is a 'let' and cannot be changed",
        "feltet '{}' er en 'let' og kan ikke endres",
    ),
    (
        "E1013",
        "'{}' cannot be changed here; mark the method 'mut fn'",
        "'{}' kan ikke endres her; merk metoden 'mut fn'",
    ),
    (
        "E1014",
        "'self' cannot be changed here; mark the method 'mut fn'",
        "'self' kan ikke endres her; merk metoden 'mut fn'",
    ),
    (
        "E1015",
        "this cannot be assigned to",
        "dette kan ikke tilordnes",
    ),
    (
        "E1016",
        "cannot tell the type of field '{}'; write it: var {}: Type",
        "kan ikke avgjøre typen til feltet '{}'; skriv den: var {}: Type",
    ),
    (
        "E1017",
        "'{}' must return a value of type '{}'; its last statement gives none",
        "'{}' må returnere en verdi av typen '{}'; den siste setningen gir ingen",
    ),
    (
        "E1018",
        "'uses {}' needs a capability handle or a service, not '{}'",
        "'uses {}' trenger et håndtak eller en tjeneste, ikke '{}'",
    ),
    (
        "E1019",
        "'@tilstand' is only for the fields of an app or a component",
        "'@tilstand' er bare for felt i en app eller en komponent",
    ),
    (
        "E1020",
        "message '{}' cannot send '{}'; messages carry values and handles, not class instances or closures",
        "meldingen '{}' kan ikke sende '{}'; meldinger bærer verdier og håndtak, ikke klasseinstanser eller closures",
    ),
    (
        "E1021",
        "'{}' is declared more than once in this type",
        "'{}' er deklarert mer enn én gang i denne typen",
    ),
    (
        "E1022",
        "'{}' is declared more than once",
        "'{}' er deklarert mer enn én gang",
    ),
    (
        "E1023",
        "module '{}' not found; only 'tindr' and 'varde' modules exist until packages arrive (V8)",
        "fant ikke modulen '{}'; bare 'tindr'- og 'varde'-moduler finnes før pakker kommer (V8)",
    ),
    (
        "E1024",
        "field '{}' needs a type or an initial value",
        "feltet '{}' trenger en type eller en startverdi",
    ),
    ("E1025", "cannot extend '{}'", "kan ikke utvide '{}'"),
    (
        "E1026",
        "an extension cannot add stored fields",
        "en utvidelse kan ikke legge til lagrede felt",
    ),
    (
        "E1027",
        "unknown module '{}'; import it first",
        "ukjent modul '{}'; importer den først",
    ),
    (
        "E1028",
        "type parameter '{}' takes no type arguments",
        "typeparameteren '{}' tar ingen typeargumenter",
    ),
    (
        "E1029",
        "wrong number of type arguments for '{}': expected {}, found {}",
        "feil antall typeargumenter for '{}': forventet {}, fant {}",
    ),
    (
        "E1030",
        "'{}' takes no type arguments",
        "'{}' tar ingen typeargumenter",
    ),
    ("E1031", "'{}' is not a type", "'{}' er ikke en type"),
    (
        "E1032",
        "unknown type '{}'; did you mean '{}'?",
        "ukjent type '{}'; mente du '{}'?",
    ),
    ("E1033", "unknown type '{}'", "ukjent type '{}'"),
    (
        "E1034",
        "'self' can only be used inside the methods of a type",
        "'self' kan bare brukes i metodene til en type",
    ),
    (
        "E1035",
        "'{}' cannot be a dictionary key; keys must conform to 'Hashable'",
        "'{}' kan ikke være nøkkel i en ordbok; nøkler må følge 'Hashable'",
    ),
    (
        "E1036",
        "'{}' cannot be indexed with [...]",
        "'{}' kan ikke indekseres med [...]",
    ),
    (
        "E1037",
        "'!' is only for optional values; this is '{}'",
        "'!' er bare for valgfrie verdier; dette er '{}'",
    ),
    (
        "E1038",
        "all elements must have the same type: expected '{}', found '{}'",
        "alle elementene må ha samme type: forventet '{}', fant '{}'",
    ),
    (
        "E1039",
        "'{}' cannot be shown as text",
        "'{}' kan ikke vises som tekst",
    ),
    (
        "E1040",
        "'{}' is a module; use a name from it, like {}.Navn",
        "'{}' er en modul; bruk et navn fra den, som {}.Navn",
    ),
    (
        "E1041",
        "unknown name '{}'; did you mean '{}'?",
        "ukjent navn '{}'; mente du '{}'?",
    ),
    ("E1042", "unknown name '{}'", "ukjent navn '{}'"),
    (
        "E1043",
        "'{}' is a message; call it: await {}(...)",
        "'{}' er en melding; kall den: await {}(...)",
    ),
    (
        "E1044",
        "'?.' is only for optional values; this is '{}', use '.'",
        "'?.' er bare for valgfrie verdier; dette er '{}', bruk '.'",
    ),
    (
        "E1045",
        "this value is optional ('{}'); use '?.' or unwrap it first",
        "denne verdien er valgfri ('{}'); bruk '?.' eller pakk den ut først",
    ),
    (
        "E1046",
        "this value is optional; use '?.' or unwrap it first",
        "denne verdien er valgfri; bruk '?.' eller pakk den ut først",
    ),
    (
        "E1047",
        "this tuple has {} items; '.{}' does not exist",
        "dette tuppelet har {} elementer; '.{}' finnes ikke",
    ),
    (
        "E1048",
        "'{}' has no member '{}'; did you mean '{}'?",
        "'{}' har ikke medlemmet '{}'; mente du '{}'?",
    ),
    (
        "E1049",
        "'{}' has no member '{}'",
        "'{}' har ikke medlemmet '{}'",
    ),
    (
        "E1050",
        "'{}' has no static member '{}'",
        "'{}' har ikke det statiske medlemmet '{}'",
    ),
    (
        "E1051",
        "'{}' is not static; call it on a value of the type",
        "'{}' er ikke statisk; kall den på en verdi av typen",
    ),
    (
        "E1052",
        "'{}' is a capability handle and cannot be created or reached from a type name; ask for it with 'uses' or take it as a parameter",
        "'{}' er et håndtak og kan ikke lages eller nås fra et typenavn; be om det med 'uses' eller ta det som parameter",
    ),
    (
        "E1053",
        "cannot tell which type '.{}' belongs to; write the type name first",
        "kan ikke avgjøre hvilken type '.{}' tilhører; skriv typenavnet først",
    ),
    (
        "E1054",
        "'~' needs an integer, found '{}'",
        "'~' trenger et heltall, fant '{}'",
    ),
    (
        "E1055",
        "'await' can only be used in an async function, a message handler or an event closure",
        "'await' kan bare brukes i en asynkron funksjon, en meldingsbehandler eller en hendelses-closure",
    ),
    (
        "E1056",
        "there is nothing to await here; 'await' is for calls to async functions",
        "det er ingenting å vente på her; 'await' er for kall til asynkrone funksjoner",
    ),
    (
        "E1057",
        "'try' needs a function marked 'throws' or a surrounding 'do' with 'catch'; or use 'try?'",
        "'try' krever en funksjon merket 'throws' eller en omsluttende 'do' med 'catch'; eller bruk 'try?'",
    ),
    (
        "E1058",
        "nothing here can throw; remove 'try'",
        "ingenting her kan kaste; fjern 'try'",
    ),
    (
        "E1059",
        "expected a number, found '{}'",
        "forventet et tall, fant '{}'",
    ),
    (
        "E1060",
        "'%' needs integers; for floats use a library function",
        "'%' trenger heltall; for flyttall, bruk en bibliotekfunksjon",
    ),
    (
        "E1061",
        "cannot mix '{}' and '{}' in arithmetic; convert one of them",
        "kan ikke blande '{}' og '{}' i regning; konverter den ene",
    ),
    (
        "E1062",
        "cannot add '{}' and '{}'",
        "kan ikke legge sammen '{}' og '{}'",
    ),
    (
        "E1063",
        "cannot do arithmetic on '{}' and '{}'",
        "kan ikke regne med '{}' og '{}'",
    ),
    (
        "E1064",
        "'??' needs an optional value on the left; this is '{}'",
        "'??' trenger en valgfri verdi til venstre; dette er '{}'",
    ),
    (
        "E1065",
        "cannot compare '{}' with '{}'",
        "kan ikke sammenligne '{}' med '{}'",
    ),
    (
        "E1066",
        "'{}' cannot be compared with this operator; it does not conform to '{}'",
        "'{}' kan ikke sammenlignes med denne operatoren; den følger ikke '{}'",
    ),
    (
        "E1067",
        "a range needs integers, found '{}'",
        "et område trenger heltall, fant '{}'",
    ),
    (
        "E1068",
        "bit operators need integers, found '{}'",
        "bitoperatorer trenger heltall, fant '{}'",
    ),
    (
        "E1069",
        "'{}' cannot be converted to '{}' with 'as'; use 'as?' to test at run time",
        "'{}' kan ikke konverteres til '{}' med 'as'; bruk 'as?' for å teste mens programmet kjører",
    ),
    (
        "E1070",
        "'comptime' code cannot print or start tasks",
        "'comptime'-kode kan ikke skrive ut eller starte oppgaver",
    ),
    (
        "E1071",
        "'{}' is async, so the call must be awaited",
        "'{}' er asynkron, så kallet må ha 'await'",
    ),
    (
        "E1072",
        "'{}' can throw, so the call must be marked with 'try'",
        "'{}' kan kaste, så kallet må merkes med 'try'",
    ),
    (
        "E1073",
        "'{}' may block, so it can only be called from a 'blocking fn' or from service code; use an async variant, or move the work into a 'tjeneste'",
        "'{}' kan blokkere, så den kan bare kalles fra en 'blocking fn' eller fra tjenestekode; bruk en asynkron variant, eller flytt arbeidet til en 'tjeneste'",
    ),
    (
        "E1074",
        "'{}' is '{}', which cannot be called",
        "'{}' er '{}', som ikke kan kalles",
    ),
    (
        "E1075",
        "'{}' is a protocol and has no values of its own; create a type that conforms to it",
        "'{}' er en protokoll og har ingen egne verdier; lag en type som følger den",
    ),
    (
        "E1076",
        "enum values are made from their cases, like {}.case or .case",
        "enum-verdier lages av tilfellene sine, som {}.tilfelle eller .tilfelle",
    ),
    (
        "E1077",
        "'{}' is an app; Tindr starts it, it cannot be created with ()",
        "'{}' er en app; Tindr starter den, den kan ikke lages med ()",
    ),
    (
        "E1078",
        "'{}' is a service; Tindr starts it, it cannot be created with ()",
        "'{}' er en tjeneste; Tindr starter den, den kan ikke lages med ()",
    ),
    (
        "E1079",
        "case '{}' has no fields; write it without ()",
        "tilfellet '{}' har ingen felt; skriv det uten ()",
    ),
    (
        "E1080",
        "too many arguments for '{}': it takes {}",
        "for mange argumenter til '{}': den tar {}",
    ),
    (
        "E1081",
        "argument '{}' is missing before '{}'",
        "argumentet '{}' mangler før '{}'",
    ),
    (
        "E1082",
        "argument '{}' is in the wrong place; arguments keep the order of the parameters",
        "argumentet '{}' står på feil plass; argumentene følger rekkefølgen til parametrene",
    ),
    (
        "E1083",
        "'{}' takes no named argument '{}'",
        "'{}' tar ikke det navngitte argumentet '{}'",
    ),
    (
        "E1084",
        "'{}' has no parameter named '{}'; it has: {}",
        "'{}' har ingen parameter som heter '{}'; den har: {}",
    ),
    (
        "E1085",
        "'{}' does not take a trailing closure here",
        "'{}' tar ikke en avsluttende closure her",
    ),
    (
        "E1086",
        "missing arguments for '{}': {}",
        "mangler argumenter til '{}': {}",
    ),
    (
        "E1087",
        "'{}' does not conform to '{}', which '{}' requires here",
        "'{}' følger ikke '{}', som '{}' krever her",
    ),
    (
        "E1088",
        "'if let' and 'guard let' need an optional value; this is '{}'",
        "'if let' og 'guard let' trenger en valgfri verdi; dette er '{}'",
    ),
    (
        "E1089",
        "the branches of this 'if' have different types: '{}' and '{}'",
        "grenene i denne 'if' har ulike typer: '{}' og '{}'",
    ),
    (
        "E1090",
        "errors that no 'catch' matches would escape; add a final 'catch { ... }' or mark the function 'throws'",
        "feil som ingen 'catch' fanger, ville sluppet ut; legg til en siste 'catch { ... }' eller merk funksjonen 'throws'",
    ),
    (
        "E1091",
        "no error type has a case '{}'",
        "ingen feiltype har tilfellet '{}'",
    ),
    (
        "E1126",
        "'{}' is not an error type",
        "'{}' er ikke en feiltype",
    ),
    (
        "E1127",
        "a 'defer' block cannot 'return'; it runs while the scope is being left",
        "en 'defer'-blokk kan ikke bruke 'return'; den kjører mens skopet forlates",
    ),
    (
        "E1128",
        "a 'defer' block cannot 'break' or 'continue' out of its scope",
        "en 'defer'-blokk kan ikke bruke 'break' eller 'continue' ut av skopet sitt",
    ),
    (
        "E1129",
        "'nil' only matches an optional value; this is '{}'",
        "'nil' passer bare til en valgfri verdi; dette er '{}'",
    ),
    (
        "E1130",
        "'{}' is not a protocol, so it cannot be a bound",
        "'{}' er ikke en protokoll, så den kan ikke være en grense",
    ),
    (
        "E1092",
        "'.{}' is a case of several error types; write one of: {}",
        "'.{}' er et tilfelle i flere feiltyper; skriv én av: {}",
    ),
    (
        "E1093",
        "the arms of this 'match' have different types: '{}' and '{}'",
        "armene i denne 'match' har ulike typer: '{}' og '{}'",
    ),
    (
        "E1094",
        "this 'match' does not cover every value; missing: {}",
        "denne 'match' dekker ikke alle verdier; mangler: {}",
    ),
    (
        "E1095",
        "a literal can only be matched in 'match' or 'catch', not bound with 'let'",
        "en literal kan bare matches i 'match' eller 'catch', ikke bindes med 'let'",
    ),
    (
        "E1096",
        "this pattern is '{}', but the value is '{}'",
        "dette mønsteret er '{}', men verdien er '{}'",
    ),
    (
        "E1097",
        "a tuple pattern with {} items cannot match '{}'",
        "et tuppelmønster med {} elementer kan ikke matche '{}'",
    ),
    (
        "E1098",
        "a '{}' pattern cannot match a '{}' value",
        "et '{}'-mønster kan ikke matche en '{}'-verdi",
    ),
    (
        "E1099",
        "'{}' has no cases to match",
        "'{}' har ingen tilfeller å matche",
    ),
    (
        "E1100",
        "'{}' is not an enum; '.{}' cannot match it",
        "'{}' er ikke en enum; '.{}' kan ikke matche den",
    ),
    (
        "E1101",
        "'{}' has no case '{}'; its cases are: {}",
        "'{}' har ikke tilfellet '{}'; tilfellene er: {}",
    ),
    (
        "E1102",
        "wrong number of fields in the pattern for case '{}': expected {}, found {}",
        "feil antall felt i mønsteret for tilfellet '{}': forventet {}, fant {}",
    ),
    (
        "E1103",
        "case '{}' has no field named '{}'",
        "tilfellet '{}' har ikke et felt som heter '{}'",
    ),
    (
        "E1104",
        "a view block takes no parameters",
        "en visningsblokk tar ingen parametre",
    ),
    (
        "E1105",
        "wrong number of closure parameters: expected {}, found {}",
        "feil antall parametre i closure: forventet {}, fant {}",
    ),
    (
        "E1106",
        "internal compiler error in the standard library: {}",
        "intern kompilatorfeil i standardbiblioteket: {}",
    ),
    (
        "E1107",
        "'{}' is static; call it on the type: {}.{}()",
        "'{}' er statisk; kall den på typen: {}.{}()",
    ),
    (
        "E1108",
        "'{}' says it conforms to '{}', but has no function '{}'",
        "'{}' sier den følger '{}', men har ingen funksjon '{}'",
    ),
    (
        "E1109",
        "'{}' in '{}' does not match the requirement in '{}': expected '{}', found '{}'",
        "'{}' i '{}' passer ikke med kravet i '{}': forventet '{}', fant '{}'",
    ),
    (
        "E1110",
        "'{}' can only conform to protocols; '{}' is not one",
        "'{}' kan bare følge protokoller; '{}' er ikke en",
    ),
    (
        "E1111",
        "'@{}' is only for the standard library",
        "'@{}' er bare for standardbiblioteket",
    ),
    (
        "E1112",
        "'{}' is private to the service '{}'; from outside, only its messages can be used",
        "'{}' er privat for tjenesten '{}'; utenfra kan bare meldingene brukes",
    ),
    (
        "E1113",
        "'comptime' code cannot use capability handles",
        "'comptime'-kode kan ikke bruke håndtak",
    ),
    (
        "E1114",
        "'comptime' code cannot call '{}': it prints, starts tasks, uses a handle, or may block or wait",
        "'comptime'-kode kan ikke kalle '{}': den skriver ut, starter oppgaver, bruker et håndtak, eller kan blokkere eller vente",
    ),
    (
        "E1115",
        "cannot tell the type of this value; write it: let name: Type = ...",
        "kan ikke avgjøre typen til denne verdien; skriv den: let navn: Type = ...",
    ),
    (
        "E1116",
        "cannot tell what '{}' is in this call to '{}'; give it more to go on, such as a type on the variable",
        "kan ikke avgjøre hva '{}' er i dette kallet til '{}'; gi mer å gå på, som en type på variabelen",
    ),
    (
        "E1117",
        "'{}' is already declared in this block",
        "'{}' er allerede deklarert i denne blokken",
    ),
    (
        "E1118",
        "'{}' contains itself, so it would never end; use a class, an array or an optional class reference",
        "'{}' inneholder seg selv og ville aldri ta slutt; bruk en klasse, en liste eller en valgfri klassereferanse",
    ),
    (
        "E1119",
        "protocol '{}' cannot conform to itself",
        "protokollen '{}' kan ikke følge seg selv",
    ),
    (
        "E1120",
        "the value of '{}' is not known here: it depends on itself or comes later; give it a type: const {}: Type = ...",
        "verdien av '{}' er ikke kjent her: den avhenger av seg selv eller kommer senere; gi den en type: const {}: Type = ...",
    ),
    (
        "E1121",
        "a program has one entry: one 'fn main' or one 'app'; this file has {}",
        "et program har ett inngangspunkt: én 'fn main' eller én 'app'; denne fila har {}",
    ),
    (
        "E1122",
        "the number {} does not fit in '{}'",
        "tallet {} får ikke plass i '{}'",
    ),
    (
        "E1123",
        "'{}' cannot be negative",
        "'{}' kan ikke være negativ",
    ),
    (
        "E1124",
        "app '{}' has no 'vis' block",
        "appen '{}' har ingen 'vis'-blokk",
    ),
    (
        "E1125",
        "a '{}' can never be a '{}'; 'as?' and 'is' test protocol values and numbers",
        "en '{}' kan aldri være en '{}'; 'as?' og 'is' tester protokollverdier og tall",
    ),
    (
        "E1131",
        "'{}' cannot be weak: only a reference to a class can be weak",
        "'{}' kan ikke være weak: bare en referanse til en klasse kan være weak",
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

/// Every entry: `(code, English template, Norwegian template)`, with `{}`
/// for the parts that vary.
pub fn catalogue() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    CATALOGUE.iter().copied()
}

/// Every phrase that may follow "expected" in E0100: `(English, Norwegian)`.
/// Quoted symbols such as `')'` are not listed; they read the same in both
/// languages.
pub fn phrases() -> impl Iterator<Item = (&'static str, &'static str)> {
    PHRASES.iter().copied()
}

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
