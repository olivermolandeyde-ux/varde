<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# The Varde Language Specification

Version 0.1 (milestone V1). This document is the source of truth for the language. Where the compiler and this text disagree, one of them has a bug.

Code blocks marked `varde` are complete source files and are parsed by the test `examples::spec_snippets_parse`.

## 1. Overview

Varde is the language for apps and system services on Tindr. A Varde program is compiled to one WebAssembly module. It can only affect the outside world by calling host functions, and every host function takes a *handle* that proves the program has the right to do so (section 7).

The six goals that shape the design:

| # | Goal | Where |
|---|---|---|
| 1 | Capabilities are types. Code without a handle does not compile. | §7 |
| 2 | One language for frontend (`app`, `vis`, `@tilstand`) and backend (`tjeneste`). | §9, §10 |
| 3 | No blocking calls in UI code. Blocking is a compile error. | §8 |
| 4 | Memory safe with value types and reference counting, no GC pauses. | §6 |
| 5 | UTF-8 everywhere, any letters in names, optional Norwegian keywords, errors in Norwegian and English. | §2, §14 |
| 6 | Fast: 100 000 lines compile in under 5 s; AOT code within 2x of Rust (a goal, not yet met for every program; measured ratios in `docs/reports/perf-baseline.md`). | §15 |

## 2. Lexical structure

Source files are UTF-8 and end in `.varde`. A byte order mark at the start is ignored.

**Whitespace and line breaks.** Spaces, tabs and line breaks separate tokens. A line break also ends a statement (§3.5).

**Comments.** `//` to the end of the line. `/* ... */` may span lines and may nest. `///` is a documentation comment for the declaration that follows.

**Identifiers** start with a letter (any Unicode letter) or `_`, followed by letters, digits or `_`. `blåbær`, `größe` and `名前` are valid names. Identifiers are compared exactly and no normalisation is applied, so source must use precomposed characters (Unicode NFC): `å` as one character, not `a` followed by a combining ring. A combining accent in a name is an error that says so.

**Reserved words:**

    as async await blocking break catch class comptime const continue defer do
    else enum extend false fn for guard if import in is let match mut nil
    protocol pub return self static struct throw throws true try var weak while

**Contextual words** are ordinary identifiers except where the grammar expects them: `app`, `vis`, `view`, `component`, `komponent`, `service`, `tjeneste`, `message`, `melding`, `uses`, `restart`.

**Literals.**

- Integers: `42`, `1_000_000`, `0xff`, `0b1010`, `0o17`.
- Floats: `3.14`, `1e9`, `2.5e-3`. A float needs a digit on both sides of the point.
- Booleans: `true`, `false`. The empty optional: `nil`.
- Strings: `"text"`. Escapes: `\n`, `\t`, `\r`, `\0`, `\\`, `\"`, `\u{1F600}`. A string cannot contain a raw line break.
- Interpolation: `"Trykk: \(antall)"` evaluates the expression in the parentheses and inserts its text form. Any expression is allowed, including nested strings, as long as it has a value that is not a function.

**Operators and punctuation:**

    + - * / % == != < <= > >= && || ! ?? ? ?. . ..< ... = += -= *= /= %=
    & | ^ ~ << >> -> => ( ) [ ] { } , : ; @ #

`>>` is read as two `>` that touch, so nested generic types need no space. `>=` is always one token: write `var s: A<B<Int>> = ...` with a space before `=`.

**Attributes** are written `@name` or `@name(arguments)` before a declaration, for example `@tilstand`. The compiler knows `@tilstand`/`@state` (§9) and, in the standard library, `@builtin` (implemented by the compiler or runtime; the body is ignored), `@handle` (a capability handle, §7), `@alias("name")` (a second spelling, §14) and `@property` (a function without parameters read without parentheses: `liste.antall`). Other attributes are ignored for now.

**Touching tokens.** In five places a token must directly follow the previous one, with no space: the `(` of attribute arguments, of an enum case's fields and of a case pattern's arguments; a postfix `!`; and the `?` of an optional type and of `as?`, `try?`, `try!`. This is what tells `a as? Int ?? 0` (a cast, then `??`) from `Int??` (an optional optional).

**Library names are not keywords.** `print`, `spawn`, `Task`, `Result`, `Error`, `Innhold` and the view names (`Kolonne`, `Tekst`, …) are ordinary names from the standard library, which is Varde source in `std/` of the compiler repository. A declaration in the user's file hides a library declaration with the same name.

## 3. Grammar

The notation is EBNF: `[ x ]` is optional, `{ x }` is zero or more, `|` separates alternatives, quoted text is literal. `sep` is a line break or `;`.

### 3.1 Files and items

    file        = [ directive ] { import sep } { item sep } ;
    directive   = "#" ( ident ident | "versjon" int | "version" int | ident ident "versjon" int | ident ident "version" int ) ;   (* before the first token, alone on its line; at most one; `#språk norsk`, `#versjon 11`, `#språk norsk versjon 11` *)
    import      = "import" path [ "as" ident ] ;
    path        = ident { "." ident } ;
    item        = { attribute } [ "pub" ]
                  ( fn_decl | struct_decl | class_decl | enum_decl | protocol_decl
                  | extend_decl | const_decl | app_decl | component_decl | service_decl
                  | compiler_decl ) ;
    attribute   = "@" ident [ "(" [ args ] ")" ] ;

### 3.2 Functions

    fn_decl     = fn_head block ;
    fn_head     = { fn_mod } "fn" ident [ generics ] "(" [ params ] ")"
                  [ "throws" ] [ "->" type ] ;
    fn_mod      = "async" | "blocking" | "mut" | "static" | "comptime" ;
    params      = param { "," param } [ "," ] ;
    param       = ident ":" type [ "=" expr ] ;
    generics    = "<" gparam { "," gparam } [ "," ] ">" ;
    gparam      = ident [ ":" type { "&" type } ] ;

### 3.3 Types and data declarations

    struct_decl   = "struct" ident [ generics ] [ conforms ] "{" { member sep } "}" ;
    class_decl    = "class" ident [ generics ] [ conforms ] "{" { member sep } "}" ;
    enum_decl     = "enum" ident [ generics ] [ conforms ] "{" { ( case | member ) sep } "}" ;
    protocol_decl = "protocol" ident [ generics ] [ conforms ] "{" { { attribute } fn_head [ block ] sep } "}" ;
    extend_decl   = "extend" type [ conforms ] "{" { member sep } "}" ;
    const_decl    = "const" ident [ ":" type ] "=" expr ;
    conforms      = ":" type { "," type } ;
    member        = { attribute } [ "pub" ] ( field | fn_decl | const_decl ) ;
    field         = [ "weak" ] ( "let" | "var" ) ident [ ":" type ] [ "=" expr ] ;
    case          = ident [ "(" case_field { "," case_field } ")" ] { "," case } ;
    case_field    = [ ident ":" ] type ;

    type        = type_atom { "?" } ;
    type_atom   = path [ "<" type { "," type } ">" ]
                | "[" type "]"
                | "[" type ":" type "]"
                | [ "async" | "blocking" ] "(" [ type { "," type } ] ")" [ [ "throws" ] "->" type ] ;

`[T]` is an array, `[K: V]` a dictionary, `T?` an optional, `(A, B)` a tuple, `()` the empty tuple (also called `Void`), and `(A) -> B` a function type. A function type with `async`, `blocking` or `throws` must have a result (`-> ()` if nothing).

### 3.4 Apps, components, services and compiler units

    app_decl       = "app" ident "{" { ( uses | member | view_block ) sep } "}" ;
    component_decl = ( "component" | "komponent" ) ident [ generics ] "(" [ params ] ")"
                     "{" { ( member | view_block ) sep } "}" ;
    service_decl   = ( "service" | "tjeneste" ) ident
                     "{" { ( uses | member | message | restart ) sep } "}" ;
    uses           = "uses" ident ":" type ;
    view_block     = ( "vis" | "view" ) block ;
    message        = ( "message" | "melding" ) ident "(" [ params ] ")"
                     [ "throws" ] [ "->" type ] block ;
    restart        = "restart" expr ;                (* a compile-time constant, §10 *)
    compiler_decl  = ( "compiler" | "kompilator" ) ident "{" { member sep } "}" ;

A compiler unit (V10.1) is a module with the compiler ABI: it holds ordinary members and must define `fn kompilere(kilde: String)` returning `Kompileringsresultat` (or the older `[UInt8]`, which is still accepted; D78, D141). The diagnostics of a failed compilation (status 1) are the compiler's full reports, one after the other: the code and message, `<input>:line:column`, the source line with a marker under the problem, and the suggested fix, in English (D165). The Varde compiler's `compile_source_lang` gives the same in Norwegian (`feil`, `forslag`). `compiler`, `kompilator` and the other unit words are contextual: they are names everywhere else.

### 3.5 Statements

    block       = "{" { stmt sep } "}" ;
    stmt        = ( "let" | "var" ) pattern [ ":" type ] [ "=" expr ]
                | "return" [ expr ]
                | "break" | "continue"
                | "throw" expr
                | "while" conds block
                | "for" pattern "in" expr block
                | "guard" conds "else" block
                | "defer" block
                | expr [ assign_op expr ] ;
    assign_op   = "=" | "+=" | "-=" | "*=" | "/=" | "%=" ;
    conds       = cond { "," cond } ;
    cond        = "let" pattern "=" expr | expr ;

**Line breaks.** A statement ends at a line break, a `;`, or the closing `}`. An expression continues onto the next line in exactly these cases: inside `(...)` or `[...]`; when the line ends with a binary operator, `=`, `,`, `->` or `=>`; and when the next line starts with `.` or `?.`. A `(`, `[` or `{` on a new line never continues the previous expression. `else` and `catch` may start a new line.

**Match arms.** In a `match` arm written without braces, a following line that starts with `.` begins the next arm (it is not a continuation).

**Trailing closures.** In the conditions of `if`, `while`, `guard`, the subject of `match` and the sequence of `for`, a `{` always starts the body; a trailing closure there must be put in parentheses.

### 3.6 Expressions

From lowest to highest precedence. All binary operators are left-associative except `??` (right) and the comparison and range operators (which do not chain).

| Level | Operators |
|---|---|
| 1 | `??` |
| 2 | `\|\|` |
| 3 | `&&` |
| 4 | `==` `!=` `<` `<=` `>` `>=` `is` |
| 5 | `..<` `...` |
| 6 | `\|` `^` |
| 7 | `&` |
| 8 | `<<` `>>` |
| 9 | `+` `-` |
| 10 | `*` `/` `%` |
| 11 | `as` `as?` |
| 12 | prefix `-` `!` `~` `await` `try` `try?` `try!` `comptime` |
| 13 | postfix: call, index, `.name`, `?.name`, `!` |

    expr        = binary ;                         (* by the table above *)
    unary       = prefix_op unary | postfix ;
    postfix     = primary { "(" [ args ] ")" [ closure ] | closure
                          | "[" expr "]" | "." name | "." integer | "?." name | "!" } ;
    name        = ident | reserved_word ;          (* `a.is` and `klokke.vent` are fine *)
    args        = arg { "," arg } [ "," ] ;
    arg         = [ ident ":" ] expr ;
    primary     = integer | float | string | "true" | "false" | "nil" | "self" | ident
                | "(" [ expr { "," expr } ] ")"
                | "[" [ expr { "," expr } [ "," ] ] "]"
                | "[" expr ":" expr { "," expr ":" expr } [ "," ] "]" | "[" ":" "]"
                | "." ident
                | if_expr | match_expr | do_expr | closure ;
    if_expr     = "if" conds block [ "else" ( if_expr | block ) ] ;
    match_expr  = "match" expr "{" { arm sep } "}" ;
    arm         = pattern { "|" pattern } [ "if" expr ] "=>" ( block | expr ) [ "," ] ;
    do_expr     = "do" block { "catch" [ pattern ] block } ;
    closure     = "{" [ closure_head "in" ] { stmt sep } "}" ;
    closure_head = ident { "," ident }
                 | "(" [ cparam { "," cparam } [ "," ] ] ")" [ "->" type ] ;
    cparam      = ident [ ":" type ] ;

A postfix `!` must touch the expression it follows (`verdi!`), which separates it from prefix `!`. An `else if` chain is one expression, not nesting.

### 3.7 Patterns

    pattern     = "_"
                | [ "-" ] ( integer | float ) [ ( "..<" | "..." ) [ "-" ] ( integer | float ) ]
                | string | "true" | "false" | "nil"
                | ident
                | [ path ] "." ident [ "(" parg { "," parg } ")" ]
                | "(" pattern { "," pattern } ")"
                | "is" type ;
    parg        = [ ident ":" ] pattern ;         (* the label must match the field name *)

A bare identifier in a pattern always introduces a new binding. Enum cases are written with a leading dot (`.sirkel(r)`) or with the type name (`Form.sirkel(r)`).

## 4. Types

**Built-in types.** `Int` (64-bit signed), `Int8`…`Int64`, `UInt8`…`UInt64`, `Float` (64-bit), `Float32`, `Bool`, `String` (UTF-8), `Char` (one Unicode scalar value), `Void`.

**Arithmetic.** Integer overflow, division by zero and out-of-range conversions trap; they never wrap silently. A literal that does not fit its type (`let a: Int8 = 300`, `let b: UInt8 = -1`) is a compile error. Wrapping arithmetic is available as methods (`a.wrappingAdd(b)`).

**Numbers and text.** `Float(text)` reads an optional `-`, digits with an optional fraction (`.5` and `5.` are accepted here, unlike in source code) and an optional exponent `e` or `E` that may have a `-` but not a `+` (`1e5`, `1e-2`), and gives the nearest `Float` (correctly rounded); empty text, text with a leading `+`, spaces, an exponent with `+` (`1e+5`), `inf`, `nan` or hexadecimal digits, and a number too large for a `Float`, give `nil`. `UInt64(text)` reads the whole range 0 to 18446744073709551615. A `Float32` is written with the fewest digits that read back as the same value, and `-0.0` keeps its sign. `==` on tuples, arrays and optionals compares element by element, for element types that can be compared; floats follow IEEE (`NaN != NaN`); dictionaries cannot be compared with `==` (E1066). `store()` and `små()` change the case of the letters of Basic Latin, Latin-1, Latin Extended-A, Greek and Cyrillic, one letter to one letter: `ß`, `İ`, `ŉ` and `ΐ`, which would need several letters, stay as they are; `ÿ` becomes `Ÿ` and `µ` becomes `Μ` (outside their blocks); a final sigma is not treated specially (`ς` becomes `Σ`, and `Σ` always becomes `σ`).

**Compound types.** Arrays `[T]`, dictionaries `[K: V]`, tuples, optionals `T?`, function types, and the user-defined `struct`, `class`, `enum`.

```varde
struct Punkt {
    var x: Float
    var y: Float

    fn avstand(til: Punkt) -> Float {
        let dx = x - til.x
        let dy = y - til.y
        (dx * dx + dy * dy).sqrt()
    }

    mut fn flytt(dx: Float, dy: Float) {
        x += dx
        y += dy
    }
}

enum Form {
    sirkel(radius: Float)
    rektangel(bredde: Float, høyde: Float)
    punkt
}

fn areal(form: Form) -> Float {
    match form {
        .sirkel(r) => 3.14159 * r * r
        .rektangel(b, h) => b * h
        .punkt => 0.0
    }
}
```

**Creating values.** A `struct` or `class` gets one constructor, called with the type's name. Its parameters are the stored fields in declaration order, with their names: `Punkt(x: 1.0, y: 2.0)`. A `var` field with a default value, and an optional field, may be left out (an optional field then starts as `nil`). A `let` field with a value is fixed and is not a parameter. Other ways to build a value are written as `static fn`; a `static fn` is called on the type (`Punkt.null()`), never on a value. There is no `init` and no `deinit`. Number types convert with their name: `Float(n)`, and from text `Int("42")`, which gives `Int?`.

**Inference.** Local types are inferred from the initial value; when the value says nothing (`[]`, `nil`, `{ x in x }`), the type must be written. A generic argument that neither the arguments nor the expected type decide is an error. A name can be declared once per block. A struct cannot contain itself by value (directly, in a tuple or an optional); an enum may, since its payloads are stored separately. Function signatures are always written out. `let` is immutable, `var` is mutable.

**Optionals.** `T?` is either a value or `nil`. A `T?` cannot be used as a `T`. Ways to get the value out: `if let`, `guard let`, `match`, `a ?? fallback`, `a?.felt` (optional chaining), and `a!` (traps on `nil`). After a successful `!= nil` test on a `let` binding, the binding has type `T` inside the branch (smart cast).

**Result.** `Result<T, E>` is `enum Result<T, E> { ok(T), err(E) }`. See §12.

**Protocol values and casts.** A value whose static type is a protocol (`let f: Form`, or the built-in `Error`) carries its real type with it. `x is T` tests the real type and `x as? T` gives a `T?`. `as?` and `is` are only for protocol values and between numbers; between other types the answer is known while compiling, and allowing them would let a cast remove `blocking` from a function type or turn a number into a handle. Plain `as` is only for conversions that cannot fail (number widening, a type to a protocol it conforms to); a narrowing number conversion with `as` traps if the value does not fit.

**Generics.** Types and functions take type parameters with optional protocol bounds: `fn størst<T: Comparable>(a: T, b: T) -> T`. Generics are compiled by monomorphisation. Type arguments are never written in expressions; they are inferred, if needed from a type annotation: `var s: Stabel<Int> = Stabel()`.

**Protocols.** A protocol lists required functions and may give default bodies. Types conform in their declaration (`struct A: P`) or in an `extend` block. A type that conforms must have every required function without a default, with the same signature (parameter types, result, `async`, `blocking`, `throws`, `mut` and `static`), including the requirements of protocols the protocol conforms to. `extend [Int] { ... }` adds functions to `[Int]` only, not to every array.

**`Sequence<Element>`** is the protocol behind `for x in s`. A type conforms with `struct Teller: Sequence<Int>` and gives the next element in `mut fn neste() -> Int?` (the name is `neste` in English mode too), which returns `nil` at the end; `for` walks a copy, so the value itself is not used up. A generic function may require it (`fn sum<S: Sequence<Int>>(s: S)`): the argument's element type must then be `Int`, not only any `Sequence`. Arrays, dictionaries, ranges and strings are sequences of their elements.

**Default values** of parameters are evaluated where the call is made, so they may not block, await, throw or use `self`.

**Arguments.** Arguments are positional. Any argument may also be written with its parameter name (`Kolonne(avstand: .m)`); the name must match and the order is unchanged. Parameters with default values may be left out; once one is skipped, later arguments must be named.

**Implicit member.** Where the expected type is known, `.navn` means `Type.navn`: an enum case or a static member.

**`match` is exhaustive.** Every possible value must be covered by some arm, otherwise the program does not compile and the error lists the missing cases. `_` covers everything.

**Blocks have values.** The value of a block is its last statement if that is an expression, otherwise `()`. `if` and `match` are expressions. An `if` without `else` has type `()`.

## 5. Evaluation

Arguments are evaluated left to right. `&&`, `||` and `??` evaluate their right side only when needed. `defer` blocks run when the enclosing block is left, in reverse order, on every exit path (normal, `return`, `break`, `throw`).

`for x in s` works for any type conforming to `Sequence`: arrays, dictionaries, ranges (`0..<10`, `1...5`), strings (by `Char`) and user types.

## 6. Memory model

Varde has no garbage collector and no manual free.

**Value types** (`struct`, `enum`, tuples, numbers, `Bool`, `String`, arrays, dictionaries) behave as if copied on assignment and when passed. Two variables never share a visible value. `String`, arrays and dictionaries store their contents in a reference-counted buffer that is copied only when written to while shared (copy-on-write), so passing them is cheap.

**Reference types** (`class`, closures, handles, running services) are shared. Each object has a reference count; the object is freed, and the references and handles in its fields released, the moment the count reaches zero. This is deterministic: there are no pauses and no finalizer queue.

**Cycles.** A cycle of strong references is never freed. Fields that point "back" (child to parent, delegate) are declared `weak var`; a weak field has an optional type and reads as `nil` once the object is gone. The compiler warns about a class that can strongly contain itself without a `weak` field.

**Closures** capture variables by reference: the closure and the enclosing code see the same variable, which lives as long as either does. A closure that is stored in a field of a class and uses `self` forms a cycle; capture a `weak` local instead.

**Mutation.** A `let` binding of a value type is deeply immutable. Methods that change `self` are marked `mut fn` and can only be called through a `var`. Parameters are immutable.

**Safety.** There are no raw pointers, no uninitialised variables (definite assignment is checked), no out-of-bounds access (indexing traps), and no data races: services share no memory, and message arguments and results must be value types or handles. Passing a `class` instance or a closure in a message is a compile error, also when it is inside a struct, an enum payload or a protocol value (a protocol value could hold a class).

```varde
class Node {
    var navn: String
    var barn: [Node] = []
    weak var forelder: Node?

    fn sti() -> String {
        if let f = forelder {
            f.sti() + "/" + navn
        } else {
            navn
        }
    }
}
```

## 7. Capabilities

**There is no ambient authority.** No global function reads a file, opens a connection, reads the clock or draws on the screen. Each of these needs a value of a *handle type*: `Files`, `Dir`, `File`, `Net`, `Clock`, `Camera`, `Microphone`, `Log`, and so on (the full list is the host contract, `docs/tindr-api.md`).

Handle types:

- have no constructor and no literal; they cannot be made from numbers or strings;
- can only be received (from `uses`, as a parameter, or in a message), stored, passed on and *narrowed* (`filer.mappe("notater")` gives a `Dir` that can reach only that folder);
- are reference types, and the underlying right is closed when the last reference goes away.

An app or service states what it needs with `uses`. These lines are the manifest: the build writes them into the `.tindrapp` package (name and handle type, in source order; the file format is defined with `varde pkg` in V8), Tindr shows them to the user, and at start Tindr hands over exactly those handles. At the WebAssembly level a handle is a number: the log is 1 and the `uses` lines get 2, 3, … in source order.

A `uses` line may also name a service (`uses lager: Lager`): the handle is then a Gate to that service (§10).

```varde
app Notater {
    uses filer: Files

    @tilstand var tekst = ""

    vis {
        Kolonne {
            Tekst(tekst)
            Knapp("Last") { await last() }
        }
    }

    async fn last() {
        tekst = (try? await les(filer.mappe("notater"), "idag.txt")) ?? ""
    }
}

async fn les(mappe: Dir, navn: String) throws -> String {
    let fil = try await mappe.åpne(navn)
    try await fil.lesAlt()
}

fn tellOrd(tekst: String) -> Int {
    tekst.splitt(" ").antall
}
```

`tellOrd` takes no handle, so it provably cannot touch files or the network. `les` can reach one folder and nothing else. A function that tries to open a file without being given a `Dir` or `Files` has no way to name one, and does not compile.

The one exception is the default log: `print` writes to a log handle that every program receives. Writing a log line is the only thing a function without handles can do to the world.

Because of this rule, a function with no handle parameters that does not call `print` is *pure*, which is what makes `comptime` safe (§13).

## 8. Async and blocking

**Async.** `async fn` may suspend. Calling one requires `await` and an async context. Async contexts are: the body of an `async fn`, a `message` handler, and event closures in a view (the closure of a `Knapp`, for example, may `await`). Suspension points are exactly the `await` expressions; between them a task runs without interruption.

**Tasks.** `spawn { ... }` starts a child task and returns a `Task<T>` whose result can be awaited. A task that is no longer referenced is cancelled: it stops at its next `await` (the `await` throws `Avbrutt`, an ordinary error that a `catch` can name), its `defer` blocks run, and nothing after that point executes. (A `catch`, or a `try?` around an `await` of a call that can throw, still catches the cancellation, so code after it can run; see `docs/STUBS.md`.) A host operation already in flight runs to completion on the host and its result is dropped. Scheduling is cooperative and single-threaded inside one app or service; parallelism comes from running several services.

**Blocking.** A function that may wait without suspending (a synchronous read, a sleep, a long computation) must be declared `blocking fn`. The rule:

> A `blocking fn` may be called only from another `blocking fn` or from service code (`message` handlers and the functions of a `tjeneste`). Calling it from anywhere else is a compile error.

The colour is part of the type. A function value that may block has the type `blocking (A) -> B`; it cannot be passed where a plain `(A) -> B` is expected, a closure that calls a `blocking fn` is itself blocking, and a protocol requirement declared `blocking fn` can only be called from blocking code. There is no way to smuggle a blocking call into UI code as a value.

App code, components, `vis` blocks and ordinary functions are therefore free of blocking calls by construction. The error message names the blocking function and suggests the async variant or moving the work into a service.

```varde
blocking fn tellPrimtall(grense: Int) -> Int {
    var antall = 0
    for n in 2..<grense {
        var erPrim = true
        var d = 2
        while d * d <= n {
            if n % d == 0 {
                erPrim = false
                break
            }
            d += 1
        }
        if erPrim { antall += 1 }
    }
    antall
}

tjeneste Regner {
    melding primtall(under: Int) -> Int {
        tellPrimtall(under)
    }
}
```

## 9. Apps and views

An `app` is the frontend unit: state plus a description of the UI as a function of that state.

```varde
app Teller {
    @tilstand var antall = 0
    vis {
        Kolonne(avstand: .m) {
            Tekst("Trykk: \(antall)")
            Knapp("Øk") { antall += 1 }
        }
    }
}
```

**State.** A field marked `@tilstand` (or `@state`) in an app or a component is reactive: when it changes, the views that read it are rebuilt. Other fields are plain.

**`vis` blocks** (or `view`) are builder blocks. Each statement that is an expression of a view type becomes a child, in order. `if`, `match` and `for` are allowed and produce conditional and repeated children. A `vis` block must not have side effects other than building views; assignments to state inside `vis` are compile errors (they belong in event closures).

**Components** are reusable views with parameters:

```varde
komponent Rad(tittel: String, verdi: Int) {
    vis {
        Rekke(avstand: .s) {
            Tekst(tittel)
            Tekst("\(verdi)")
        }
    }
}
```

**Children and events.** `Innhold` is the standard-library type of a view block: a closure whose body follows the rules of `vis`. A component whose last parameter has the type `Innhold` takes a trailing view block (`Kolonne { ... }`). A component whose last parameter is a function type takes a trailing event closure (`Knapp("Øk") { ... }`).

**Rendering.** The view tree is sent to the host through the UI part of the contract. The host owns layout, drawing and input; it sends events back, the app runs the closure, state changes, and the affected part of the tree is sent again. State lives outside the view code, which is what makes hot reload possible without losing it. Every app exports `render`, which draws the whole tree again from the current state without initialising it; the host calls it after loading new code (V8).

## 10. Services

A `tjeneste` (or `service`) is the backend unit: private state plus message handlers. Nothing outside can read its fields; the only way in is a message.

```varde
tjeneste Lager {
    var varer: [String: Int] = [:]

    melding leggTil(navn: String, antall: Int) {
        varer[navn] = (varer[navn] ?? 0) + antall
    }

    melding hent(navn: String) -> Int {
        varer[navn] ?? 0
    }

    restart .alltid(maks: 5, perSekunder: 60)
}

async fn bruk(lager: Lager) throws -> Int {
    try await lager.leggTil("skruer", 100)
    try await lager.hent("skruer")
}
```

**Private inside.** From outside a service, only its messages can be used. Its fields and plain functions are private, because they run as service code and may block; a service (like an app) cannot be extended.

**Messages.** `try await lager.hent("skruer")` sends a message through a Tindr Gate and suspends until the reply arrives. Every message call can fail, because the service may crash or be gone, so from the caller's side every message is `async throws` whatever the handler declares; the error is the handler's own or a `TjenesteFeil`. Arguments and results are copied; handles can be sent, which is how rights are delegated.

**One at a time.** A service runs one handler to completion, including all its `await`s, before it starts the next message. Handlers are never interleaved, so state needs no locks and cannot change behind a handler's back. A handler that awaits a slow operation therefore delays the queue; long work belongs in a `spawn`ed task or another service.

**Supervision.** If a handler traps or throws an error nobody catches, the service instance is dead: its state is dropped and waiting callers get the error `TjenesteFeil.krasjet`. The `restart` policy, which must be a compile-time constant of type `Omstart` because it goes into the manifest, then decides: `.aldri`, `.alltid(maks:perSekunder:)` (start a fresh instance, give up after too many crashes in the window) or `.vedFeil` (restart after crashes, not after a normal stop). A restarted service begins from its initial state. Clients keep their reference; it points at the new instance.

## 11. Modules and packages

One file is one module, named after the file. A folder with a `varde.toml` is a package; its modules are addressed as `pakke.mappe.fil`.

```varde
import tindr.ui
import tindr.fil as f

pub const VERSJON = "1.0"

pub fn hils(navn: String) -> String {
    "Hei, \(navn)!"
}

fn intern() -> Int { 42 }
```

**Names.** `import a.b` makes the module available under its last name: `b.navn`. `import a.b as c` renames it to `c`. There is no unqualified import of single names. Two modules are always available without qualification: the standard library (`varde.std`), and `tindr.ui` in files that declare an `app` or a component.

**Entry points.** A package that is a program has exactly one entry: either `fn main()` (tools and tests; it runs and the program ends) or one `app` (it starts and then reacts to events). A package may also declare any number of services; each is started by Tindr when someone who `uses` it first sends a message. A package with none of these is a library.

Declarations are visible inside their package by default. `pub` makes them visible to other packages. Imports may not form cycles between packages (cycles between modules of one package are fine).

**The lock file.** `varde pkg` writes `varde.lock` next to the source. It records the host-contract version, the source file name and three FNV-1a 64 fingerprints: of the source, of the manifest and of the module. The fingerprints are a cheap way to see whether an input changed; they are not cryptographic. Exact dependency versions are not resolved yet, because a package with imports from another package is not compiled until later; the field is reserved for that (see `docs/STUBS.md`).

**The package.** A `.tindrapp` starts with `VARDEPKG` (eight ASCII bytes), then one format byte (`1`), then the manifest length as a 32-bit little-endian number, then the manifest as UTF-8 JSON, then the WebAssembly module. A reader must reject an unknown magic, an unknown format and a length that runs past the end.

**The manifest.** `format` is `1`; `contract` is the host-contract version; `name` and `kind` (`app` or `service`) name the unit; `window` says whether handle 2 is the UI; `log` is always true; `uses` lists the `uses` lines in source order with `name`, `type` and the `handle` number the host must give them (3, 4, … for an app, 2, 3, … for a service); `restart` is the source text of a service's restart policy or `null`; `module` is the file name Tindr should give the module inside the package.

## 12. Error handling

**No exceptions, no hidden control flow.** A function that can fail says so with `throws`, and every call to it is marked with `try`.

- `throws` in a signature means the function returns either its result or an error. `fn f() throws -> T` is the same as returning `Result<T, Error>`, and the two forms convert freely.
- `throw e` returns the error `e`. `Error` is a built-in protocol with no requirements; error types are enums or structs that conform to it. A thrown error is carried as a protocol value (§4), so it remembers its real type.
- `try f()` unwraps the result or returns the error from the enclosing function (which must be `throws`).
- `try? f()` gives an optional: the value, or `nil` on error.
- `try! f()` traps on error.
- `do { ... } catch pattern { ... }` handles errors locally. A `catch` without a pattern catches everything and binds it to `feil`, of type `Error`. A case pattern in `catch` matches when the error's real type is that enum and the case fits; written with a leading dot (`.forStor(n)`) the enum is looked up among the error types the `do` body can throw, and it is a compile error if more than one has a case of that name (write `LesFeil.forStor(n)` then). Unless the last `catch` has no pattern, uncaught errors continue outward and the enclosing function must be `throws`.

```varde
enum LesFeil: Error {
    finnesIkke(sti: String)
    forStor(bytes: Int)
}

fn sjekk(størrelse: Int, sti: String) throws -> Int {
    guard størrelse >= 0 else { throw LesFeil.finnesIkke(sti: sti) }
    if størrelse > 1_000_000 {
        throw LesFeil.forStor(bytes: størrelse)
    }
    størrelse
}

fn trygg(størrelse: Int) -> String {
    do {
        let n = try sjekk(størrelse, "a.txt")
        "ok: \(n)"
    } catch .forStor(bytes) {
        "for stor: \(bytes)"
    } catch {
        "feil: \(feil)"
    }
}
```

**Traps** are for bugs, not for expected failures: overflow, index out of bounds, `!` on `nil`, `try!` on an error. A trap ends the app or the service instance (which may then be restarted, §10). Traps cannot be caught.

## 13. `comptime`

`comptime expr` evaluates `expr` during compilation and inserts the result as a constant. A `const` initialiser is computed where the constant is used, with the same result (STUBS). A constant used in the initialiser of another constant that is declared before it needs a written type (E1120); in a function body the order does not matter. There are no macros.

Any function may be called at compile time as long as it, and everything it calls, takes no handles (§7), does not call `print` or `spawn`, and is not `async` or `blocking`; the compiler runs it in an interpreter with a step limit. A `comptime` expression of a number type, `Bool` or `Char` is run by the compiler, and its value is put where the expression was. These errors are reported for a `comptime` expression in a function that the program calls; in a function that nothing calls they are not reported (STUBS). If the code divides by zero the compilation fails with E0310; if a number overflows, with E0313; if it fails any other check (an index out of range, a nil that is unwrapped, a number that does not fit its type), with E0314; if it throws an error, with E0315. If it runs more than 10 000 000 instructions (a plain `for` loop of about 300 000 turns) or has more than 250 calls open at once (the `comptime` expression itself counts as one), the compilation fails with E0311. The expression runs before the program does, so it cannot use local variables or parameters of the code around it (E0312). A `comptime` expression of any other type (a `String`, a collection, a struct, a `Float32`) is still computed where it is used, with the same result. The errors above are found by `varde build`, `varde run`, `varde check` and the language server alike (`check` lowers a program that uses `comptime`). The interpreter counts instructions, so code that moves a lot of data (a loop that doubles a string 19 times, to 512 KB, is stopped; 18 times, to 256 KB, is not) reaches the limit long before it would take noticeable time at run time. A `comptime fn` may take types as values, which is how code is generated from data. (A call of a `comptime fn` outside a `comptime` expression is not yet refused; it runs like any function.)

```varde
fn fakultet(n: Int) -> Int {
    if n <= 1 { 1 } else { n * fakultet(n - 1) }
}

const FAK10 = comptime fakultet(10)   // an Int, computed by the compiler: 3628800
const TABELL = comptime [fakultet(5), fakultet(10)]   // a list: computed where it is used
```

## 14. Norwegian mode

Keywords are English. A file whose first line is `#språk norsk` (or `#lang no`) may also use the Norwegian aliases below; in that file the aliases are reserved words. Comments and blank lines may come before the directive, nothing else. The same line may name the language version: `#versjon 11` (or `#version 11`), or both in this order, `#språk norsk versjon 11`. A version is a whole number from 1 to the version of this compiler (11); a higher or malformed number (`#versjon 0`, `#versjon 12`, `#versjon x`) is E0015; a directive with no number at all (`#versjon`) is E0004; and without a version the newest applies. The version is only a marker for now: no version changes how code is read. `varde fmt` can rewrite a file from one mode to the other, and keeps the version (`#språk norsk versjon 11` stays so, and `varde fmt --english` writes `#version 11`). A reserved word, Norwegian or English, is still allowed as a member name after a dot (`klokke.vent(100)`). The UI and service words (`vis`, `tjeneste`, `melding`, `komponent`, `@tilstand`) work in every file.

| English | Norsk | English | Norsk | English | Norsk |
|---|---|---|---|---|---|
| `fn` | `funksjon` | `let` | `la` | `if` | `hvis` |
| `else` | `ellers` | `while` | `mens` | `in` | `i` (only in `for`) |
| `return` | `returner` | `break` | `bryt` | `continue` | `fortsett` |
| `match` | `velg` | `struct` | `struktur` | `class` | `klasse` |
| `protocol` | `protokoll` | `extend` | `utvid` | `import` | `importer` |
| `pub` | `offentlig` | `self` | `selv` | `true` | `sann` |
| `false` | `usann` | `nil` | `ingen` | `async` | `asynk` |
| `await` | `vent` | `throws` | `kaster` | `throw` | `kast` |
| `try` | `prøv` | `catch` | `fang` | `do` | `gjør` |
| `guard` | `vokt` | `defer` | `utsett` | `as` | `som` |
| `is` | `er` | `blocking` | `blokkerende` | `weak` | `svak` |
| `const` | `konstant` | `mut` | `endrer` | `static` | `statisk` |

```varde
#språk norsk

funksjon sum(tall: [Int]) -> Int {
    var total = 0
    for t i tall {
        hvis t > 0 {
            total += t
        } ellers {
            fortsett
        }
    }
    returner total
}
```

**Library names.** The standard library and the UI toolkit have Norwegian names (`leggTil`, `antall`, `Kolonne`), because Tindr is a Nordic system and its own apps are written that way. Every public name also has an English alias (`append`, `count`, `Column`) that means exactly the same; the list is fixed with the standard library in V5.

**Diagnostics** are produced in both Norwegian and English. Each has a stable code, a position (line and column, counted in characters), and where possible a suggested fix. The language of the output follows the user's setting (`--lang no|en` or the environment variable `VARDE_LANG`; English by default), not the mode of the file.

A diagnostic looks like this:

    feil[E0124]: '=' tilordner; bruk '==' for å sammenligne to verdier
     --> notat.varde:4:10
      |
    4 |     if a = b {
      |          ^
      = forslag: skriv `==` i stedet

Codes never change meaning once released. `E00xx` are lexical errors, `E01xx` syntax errors, `E02xx` semantic errors, `E03xx` code generation, `E04xx` contract files (`.vapi`), `E05xx` the formatter and `E1xxx` the type checker. One mistake gives one diagnostic: after an error the parser skips to the next statement or declaration, and an error on a line the lexer could not read is not repeated by the parser. At most 50 errors are reported per file. An error at the end of the file is reported just after the last token.

Suggestions are given for misspelled keywords, Norwegian keywords in an English-mode file, `=` used as a comparison, and missing commas, brackets, braces, quotes and separators. Applying a suggestion always gives code that parses at that point.

All codes (`E0100` stands for every other message of the form "expected …"):

| Code | English | Norsk |
|---|---|---|
| E0001 | unexpected character '…' | uventet tegn '…' |
| E0002 | comment is never closed; add '*/' | kommentaren lukkes aldri; legg til '*/' |
| E0003 | a '#' directive must be the first line of the file, and there can be only one | et '#'-direktiv må stå på første linje i fila, og det kan bare være ett |
| E0004 | unknown directive; write '#språk norsk' or '#lang en' | ukjent direktiv; skriv '#språk norsk' eller '#lang en' |
| E0005 | a number cannot be followed directly by a letter | et tall kan ikke ha en bokstav rett etter seg |
| E0006 | number is too large for a Float | tallet er for stort for en Float |
| E0007 | expected digits after the number prefix | forventet sifre etter tallprefikset |
| E0008 | number is too large for a 64-bit integer | tallet er for stort for et 64-bits heltall |
| E0009 | strings are nested too deeply | strenger er nøstet for dypt |
| E0010 | string is missing its closing quote (") | strengen mangler avsluttende anførselstegn (") |
| E0011 | bad \u{...} escape; write a Unicode code point in hex, like \u{1F600} | ugyldig \u{...}; skriv et Unicode-kodepunkt i hex, som \u{1F600} |
| E0012 | unknown escape in string; use \n, \t, \r, \0, \\, \", \u{...} or \(...) | ukjent escape-tegn i strengen; bruk \n, \t, \r, \0, \\, \", \u{...} eller \(...) |
| E0013 | interpolation is never closed; add ')' | interpolasjonen lukkes aldri; legg til ')' |
| E0014 | combining accent found; write accented letters as one character (Unicode NFC form), for example 'å' instead of 'a' + ring | løst aksenttegn funnet; skriv bokstaver med aksent som ett tegn (Unicode NFC), for eksempel 'å' i stedet for 'a' + ring |
| E0015 | unknown language version '…'; this compiler knows versions 1 to 11 | ukjent språkversjon '…'; denne kompilatoren kjenner versjon 1 til 11 |
| E0100 | expected … | forventet … |
| E0101 | code is nested too deeply (limit 100) | koden er nøstet for dypt (grense 100) |
| E0102 | expression is too long or too deeply nested (limit 1000); split it up | uttrykket er for langt eller for dypt nøstet (grense 1000); del det opp |
| E0103 | too many '?' on one type (limit 8) | for mange '?' på én type (grense 8) |
| E0104 | this modifier is written twice | denne modifikatoren står to ganger |
| E0105 | comparison and range operators cannot be chained; use '&&' or parentheses | sammenlignings- og områdeoperatorer kan ikke kjedes; bruk '&&' eller parenteser |
| E0106 | expected a line break or ';' before this | forventet linjeskift eller ';' før dette |
| E0107 | expected a declaration: fn, struct, class, enum, protocol, extend, const, app, component, service or kompilator | forventet en deklarasjon: fn, struct, class, enum, protocol, extend, const, app, komponent, tjeneste eller kompilator |
| E0108 | expected an expression | forventet et uttrykk |
| E0109 | expected a statement or '}' | forventet en setning eller '}' |
| E0110 | expected a type | forventet en type |
| E0111 | expected a pattern | forventet et mønster |
| E0112 | expected a member (let, var, fn, const, ...) or '}' | forventet et medlem (let, var, fn, const, ...) eller '}' |
| E0113 | expected ')' to end the interpolation | forventet ')' for å avslutte interpolasjonen |
| E0114 | expected '->' and a result type | forventet '->' og en resultattype |
| E0115 | expected 'in' after the loop variable | forventet 'in' etter løkkevariabelen |
| E0116 | expected 'var' or 'let' after 'weak' | forventet 'var' eller 'let' etter 'weak' |
| E0117 | expected '{' to start the function body | forventet '{' for å starte funksjonskroppen |
| E0118 | expected a function requirement ('fn ...') or '}' | forventet et funksjonskrav ('fn ...') eller '}' |
| E0119 | expected a number | forventet et tall |
| E0120 | expected a type parameter name between '<' and '>' | forventet navn på en typeparameter mellom '<' og '>' |
| E0121 | expected 'if' | forventet 'if' |
| E0122 | '…' is a Norwegian keyword, but this file is in English mode | '…' er et norsk nøkkelord, men denne fila er i engelsk modus |
| E0123 | unknown word '…'; did you mean '…'? | ukjent ord '…'; mente du '…'? |
| E0124 | '=' assigns; to compare two values use '==' | '=' tilordner; bruk '==' for å sammenligne to verdier |
| E0125 | this '{' is never closed; add '}' before the next declaration | denne '{' lukkes aldri; legg til '}' før neste deklarasjon |
| E0126 | too many errors; stopping after 50 | for mange feil; stopper etter 50 |
| E0127 | expected ':' between the name and its type | forventet ':' mellom navnet og typen |
| E0128 | enum cases are written without 'case' | tilfeller i en enum skrives uten 'case' |
| E0201 | 'print' is built in and cannot be redefined | 'print' er innebygd og kan ikke defineres på nytt |
| E0202 | function '…' is defined more than once | funksjonen '…' er definert mer enn én gang |
| E0203 | no 'main' function; add: fn main() { } | ingen 'main'-funksjon; legg til: fn main() { } |
| E0204 | 'print' takes exactly one string | 'print' tar nøyaktig én streng |
| E0205 | unknown function '…' | ukjent funksjon '…' |
| E0206 | function '…' takes no arguments | funksjonen '…' tar ingen argumenter |
| E0294 | this is valid Varde, but the compiler cannot generate code for it yet | dette er gyldig Varde, men kompilatoren kan ikke lage kode for det ennå |
| E0295 | this file has several units (…); choose one with --unit | denne filen har flere enheter (…); velg én med --unit |
| E0296 | no app or service named '…' | ingen app eller tjeneste heter '…' |
| E0297 | services are not compiled yet | tjenester kompileres ikke ennå |
| E0301 | file uses declarations that are not supported yet | fila bruker deklarasjoner som ikke er støttet ennå |
| E0302 | statement is not supported yet | setningen er ikke støttet ennå |
| E0303 | no 'main' function | ingen 'main'-funksjon |
| E0310 | 'comptime' code divided by zero when the compiler ran it | 'comptime'-kode delte på null da kompilatoren kjørte den |
| E0311 | 'comptime' code ran for more than 10000000 steps or called itself more than 250 deep; is there an endless loop or endless recursion? | 'comptime'-kode kjørte mer enn 10000000 steg eller kalte seg selv mer enn 250 ganger i dybden; er det en uendelig løkke eller uendelig rekursjon? |
| E0312 | 'comptime' code cannot use local variables or parameters; it runs before the program does | 'comptime'-kode kan ikke bruke lokale variabler eller parametere; den kjører før programmet gjør det |
| E0313 | 'comptime' code overflowed a number when the compiler ran it | 'comptime'-kode ga talloverflyt da kompilatoren kjørte den |
| E0314 | 'comptime' code failed a check when the compiler ran it (an index out of range, a nil that was unwrapped, or a number that does not fit its type) | 'comptime'-kode feilet en sjekk da kompilatoren kjørte den (en indeks utenfor listen, en nil som ble pakket ut, eller et tall som ikke passer i typen sin) |
| E0315 | 'comptime' code threw an error when the compiler ran it | 'comptime'-kode kastet en feil da kompilatoren kjørte den |
| E0401 | expected a version number like 0.2 | forventet et versjonsnummer som 0.2 |
| E0402 | expected a line break before this declaration | forventet linjeskift før denne deklarasjonen |
| E0403 | handle '…' is declared twice | håndtaket '…' er deklarert to ganger |
| E0404 | '…' is declared twice | '…' er deklarert to ganger |
| E0405 | expected 'handle', 'fn', 'async fn', 'blocking fn' or 'event' | forventet 'handle', 'fn', 'async fn', 'blocking fn' eller 'event' |
| E0406 | host function '…' must take a handle as its first parameter | vertsfunksjonen '…' må ta et håndtak som første parameter |
| E0407 | unknown type '…'; declare it with 'handle …' | ukjent type '…'; deklarer den med 'handle …' |
| E0501 | formatting would change the meaning of this file; the file was left as it is (this is a bug in varde fmt) | formatering ville endret betydningen av fila; fila er ikke endret (dette er en feil i varde fmt) |
| E0502 | '…' is a keyword in Norwegian mode; rename it before switching | '…' er et nøkkelord i norsk modus; gi det nytt navn før du bytter |
| E1000 | expected '…', found '…' | forventet '…', fant '…' |
| E1001 | a 'let' or 'var' without a value needs a type | en 'let' eller 'var' uten verdi trenger en type |
| E1002 | this expression has no value to store | dette uttrykket har ingen verdi som kan lagres |
| E1003 | this function must return a value of type '…' | denne funksjonen må returnere en verdi av typen '…' |
| E1004 | 'break' and 'continue' can only be used inside a loop | 'break' og 'continue' kan bare brukes inne i en løkke |
| E1005 | 'throw' needs a function marked 'throws' or a surrounding 'do' with 'catch' | 'throw' krever en funksjon merket 'throws' eller en omsluttende 'do' med 'catch' |
| E1006 | the 'else' of a 'guard' must leave the scope (return, throw, break or continue) | 'else' i en 'guard' må forlate skopet (return, throw, break eller continue) |
| E1007 | a 'vis' block can only contain views; this is '…' | en 'vis'-blokk kan bare inneholde visninger; dette er '…' |
| E1008 | '…' cannot be thrown; error types must conform to 'Error' | '…' kan ikke kastes; feiltyper må følge 'Error' |
| E1009 | '…' cannot be used in a 'for' loop; it is not a sequence | '…' kan ikke brukes i en 'for'-løkke; det er ikke en sekvens |
| E1010 | a 'vis' block cannot change state; do it in an event closure such as Knapp("...") { ... } | en 'vis'-blokk kan ikke endre tilstand; gjør det i en hendelses-closure som Knapp("...") { ... } |
| E1011 | '…' is a 'let' constant and cannot be changed; declare it with 'var' | '…' er en 'let'-konstant og kan ikke endres; deklarer den med 'var' |
| E1012 | field '…' is a 'let' and cannot be changed | feltet '…' er en 'let' og kan ikke endres |
| E1013 | '…' cannot be changed here; mark the method 'mut fn' | '…' kan ikke endres her; merk metoden 'mut fn' |
| E1014 | 'self' cannot be changed here; mark the method 'mut fn' | 'self' kan ikke endres her; merk metoden 'mut fn' |
| E1015 | this cannot be assigned to | dette kan ikke tilordnes |
| E1016 | cannot tell the type of field '…'; write it: var …: Type | kan ikke avgjøre typen til feltet '…'; skriv den: var …: Type |
| E1017 | '…' must return a value of type '…'; its last statement gives none | '…' må returnere en verdi av typen '…'; den siste setningen gir ingen |
| E1018 | 'uses …' needs a capability handle or a service, not '…' | 'uses …' trenger et håndtak eller en tjeneste, ikke '…' |
| E1019 | '@tilstand' is only for the fields of an app or a component | '@tilstand' er bare for felt i en app eller en komponent |
| E1020 | message '…' cannot send '…'; messages carry values and handles, not class instances or closures | meldingen '…' kan ikke sende '…'; meldinger bærer verdier og håndtak, ikke klasseinstanser eller closures |
| E1021 | '…' is declared more than once in this type | '…' er deklarert mer enn én gang i denne typen |
| E1022 | '…' is declared more than once | '…' er deklarert mer enn én gang |
| E1023 | module '…' not found; only 'tindr' and 'varde' modules exist until packages arrive (V8) | fant ikke modulen '…'; bare 'tindr'- og 'varde'-moduler finnes før pakker kommer (V8) |
| E1024 | field '…' needs a type or an initial value | feltet '…' trenger en type eller en startverdi |
| E1025 | cannot extend '…' | kan ikke utvide '…' |
| E1026 | an extension cannot add stored fields | en utvidelse kan ikke legge til lagrede felt |
| E1027 | unknown module '…'; import it first | ukjent modul '…'; importer den først |
| E1028 | type parameter '…' takes no type arguments | typeparameteren '…' tar ingen typeargumenter |
| E1029 | wrong number of type arguments for '…': expected …, found … | feil antall typeargumenter for '…': forventet …, fant … |
| E1030 | '…' takes no type arguments | '…' tar ingen typeargumenter |
| E1031 | '…' is not a type | '…' er ikke en type |
| E1032 | unknown type '…'; did you mean '…'? | ukjent type '…'; mente du '…'? |
| E1033 | unknown type '…' | ukjent type '…' |
| E1034 | 'self' can only be used inside the methods of a type | 'self' kan bare brukes i metodene til en type |
| E1035 | '…' cannot be a dictionary key; keys must conform to 'Hashable' | '…' kan ikke være nøkkel i en ordbok; nøkler må følge 'Hashable' |
| E1036 | '…' cannot be indexed with [...] | '…' kan ikke indekseres med [...] |
| E1037 | '!' is only for optional values; this is '…' | '!' er bare for valgfrie verdier; dette er '…' |
| E1038 | all elements must have the same type: expected '…', found '…' | alle elementene må ha samme type: forventet '…', fant '…' |
| E1039 | '…' cannot be shown as text | '…' kan ikke vises som tekst |
| E1040 | '…' is a module; use a name from it, like ….Navn | '…' er en modul; bruk et navn fra den, som ….Navn |
| E1041 | unknown name '…'; did you mean '…'? | ukjent navn '…'; mente du '…'? |
| E1042 | unknown name '…' | ukjent navn '…' |
| E1043 | '…' is a message; call it: await …(...) | '…' er en melding; kall den: await …(...) |
| E1044 | '?.' is only for optional values; this is '…', use '.' | '?.' er bare for valgfrie verdier; dette er '…', bruk '.' |
| E1045 | this value is optional ('…'); use '?.' or unwrap it first | denne verdien er valgfri ('…'); bruk '?.' eller pakk den ut først |
| E1046 | this value is optional; use '?.' or unwrap it first | denne verdien er valgfri; bruk '?.' eller pakk den ut først |
| E1047 | this tuple has … items; '.…' does not exist | dette tuppelet har … elementer; '.…' finnes ikke |
| E1048 | '…' has no member '…'; did you mean '…'? | '…' har ikke medlemmet '…'; mente du '…'? |
| E1049 | '…' has no member '…' | '…' har ikke medlemmet '…' |
| E1050 | '…' has no static member '…' | '…' har ikke det statiske medlemmet '…' |
| E1051 | '…' is not static; call it on a value of the type | '…' er ikke statisk; kall den på en verdi av typen |
| E1052 | '…' is a capability handle and cannot be created or reached from a type name; ask for it with 'uses' or take it as a parameter | '…' er et håndtak og kan ikke lages eller nås fra et typenavn; be om det med 'uses' eller ta det som parameter |
| E1053 | cannot tell which type '.…' belongs to; write the type name first | kan ikke avgjøre hvilken type '.…' tilhører; skriv typenavnet først |
| E1054 | '~' needs an integer, found '…' | '~' trenger et heltall, fant '…' |
| E1055 | 'await' can only be used in an async function, a message handler or an event closure | 'await' kan bare brukes i en asynkron funksjon, en meldingsbehandler eller en hendelses-closure |
| E1056 | there is nothing to await here; 'await' is for calls to async functions | det er ingenting å vente på her; 'await' er for kall til asynkrone funksjoner |
| E1057 | 'try' needs a function marked 'throws' or a surrounding 'do' with 'catch'; or use 'try?' | 'try' krever en funksjon merket 'throws' eller en omsluttende 'do' med 'catch'; eller bruk 'try?' |
| E1058 | nothing here can throw; remove 'try' | ingenting her kan kaste; fjern 'try' |
| E1059 | expected a number, found '…' | forventet et tall, fant '…' |
| E1060 | '%' needs integers; for floats use a library function | '%' trenger heltall; for flyttall, bruk en bibliotekfunksjon |
| E1061 | cannot mix '…' and '…' in arithmetic; convert one of them | kan ikke blande '…' og '…' i regning; konverter den ene |
| E1062 | cannot add '…' and '…' | kan ikke legge sammen '…' og '…' |
| E1063 | cannot do arithmetic on '…' and '…' | kan ikke regne med '…' og '…' |
| E1064 | '??' needs an optional value on the left; this is '…' | '??' trenger en valgfri verdi til venstre; dette er '…' |
| E1065 | cannot compare '…' with '…' | kan ikke sammenligne '…' med '…' |
| E1066 | '…' cannot be compared with this operator; it does not conform to '…' | '…' kan ikke sammenlignes med denne operatoren; den følger ikke '…' |
| E1067 | a range needs integers, found '…' | et område trenger heltall, fant '…' |
| E1068 | bit operators need integers, found '…' | bitoperatorer trenger heltall, fant '…' |
| E1069 | '…' cannot be converted to '…' with 'as'; use 'as?' to test at run time | '…' kan ikke konverteres til '…' med 'as'; bruk 'as?' for å teste mens programmet kjører |
| E1070 | 'comptime' code cannot print or start tasks | 'comptime'-kode kan ikke skrive ut eller starte oppgaver |
| E1071 | '…' is async, so the call must be awaited | '…' er asynkron, så kallet må ha 'await' |
| E1072 | '…' can throw, so the call must be marked with 'try' | '…' kan kaste, så kallet må merkes med 'try' |
| E1073 | '…' may block, so it can only be called from a 'blocking fn' or from service code; use an async variant, or move the work into a 'tjeneste' | '…' kan blokkere, så den kan bare kalles fra en 'blocking fn' eller fra tjenestekode; bruk en asynkron variant, eller flytt arbeidet til en 'tjeneste' |
| E1074 | '…' is '…', which cannot be called | '…' er '…', som ikke kan kalles |
| E1075 | '…' is a protocol and has no values of its own; create a type that conforms to it | '…' er en protokoll og har ingen egne verdier; lag en type som følger den |
| E1076 | enum values are made from their cases, like ….case or .case | enum-verdier lages av tilfellene sine, som ….tilfelle eller .tilfelle |
| E1077 | '…' is an app; Tindr starts it, it cannot be created with () | '…' er en app; Tindr starter den, den kan ikke lages med () |
| E1078 | '…' is a service; Tindr starts it, it cannot be created with () | '…' er en tjeneste; Tindr starter den, den kan ikke lages med () |
| E1079 | case '…' has no fields; write it without () | tilfellet '…' har ingen felt; skriv det uten () |
| E1080 | too many arguments for '…': it takes … | for mange argumenter til '…': den tar … |
| E1081 | argument '…' is missing before '…' | argumentet '…' mangler før '…' |
| E1082 | argument '…' is in the wrong place; arguments keep the order of the parameters | argumentet '…' står på feil plass; argumentene følger rekkefølgen til parametrene |
| E1083 | '…' takes no named argument '…' | '…' tar ikke det navngitte argumentet '…' |
| E1084 | '…' has no parameter named '…'; it has: … | '…' har ingen parameter som heter '…'; den har: … |
| E1085 | '…' does not take a trailing closure here | '…' tar ikke en avsluttende closure her |
| E1086 | missing arguments for '…': … | mangler argumenter til '…': … |
| E1087 | '…' does not conform to '…', which '…' requires here | '…' følger ikke '…', som '…' krever her |
| E1088 | 'if let' and 'guard let' need an optional value; this is '…' | 'if let' og 'guard let' trenger en valgfri verdi; dette er '…' |
| E1089 | the branches of this 'if' have different types: '…' and '…' | grenene i denne 'if' har ulike typer: '…' og '…' |
| E1090 | errors that no 'catch' matches would escape; add a final 'catch { ... }' or mark the function 'throws' | feil som ingen 'catch' fanger, ville sluppet ut; legg til en siste 'catch { ... }' eller merk funksjonen 'throws' |
| E1091 | no error type has a case '…' | ingen feiltype har tilfellet '…' |
| E1092 | '.…' is a case of several error types; write one of: … | '.…' er et tilfelle i flere feiltyper; skriv én av: … |
| E1093 | the arms of this 'match' have different types: '…' and '…' | armene i denne 'match' har ulike typer: '…' og '…' |
| E1094 | this 'match' does not cover every value; missing: … | denne 'match' dekker ikke alle verdier; mangler: … |
| E1095 | a literal can only be matched in 'match' or 'catch', not bound with 'let' | en literal kan bare matches i 'match' eller 'catch', ikke bindes med 'let' |
| E1096 | this pattern is '…', but the value is '…' | dette mønsteret er '…', men verdien er '…' |
| E1097 | a tuple pattern with … items cannot match '…' | et tuppelmønster med … elementer kan ikke matche '…' |
| E1098 | a '…' pattern cannot match a '…' value | et '…'-mønster kan ikke matche en '…'-verdi |
| E1099 | '…' has no cases to match | '…' har ingen tilfeller å matche |
| E1100 | '…' is not an enum; '.…' cannot match it | '…' er ikke en enum; '.…' kan ikke matche den |
| E1101 | '…' has no case '…'; its cases are: … | '…' har ikke tilfellet '…'; tilfellene er: … |
| E1102 | wrong number of fields in the pattern for case '…': expected …, found … | feil antall felt i mønsteret for tilfellet '…': forventet …, fant … |
| E1103 | case '…' has no field named '…' | tilfellet '…' har ikke et felt som heter '…' |
| E1104 | a view block takes no parameters | en visningsblokk tar ingen parametre |
| E1105 | wrong number of closure parameters: expected …, found … | feil antall parametre i closure: forventet …, fant … |
| E1106 | internal compiler error in the standard library: … | intern kompilatorfeil i standardbiblioteket: … |
| E1107 | '…' is static; call it on the type: ….…() | '…' er statisk; kall den på typen: ….…() |
| E1108 | '…' says it conforms to '…', but has no function '…' | '…' sier den følger '…', men har ingen funksjon '…' |
| E1109 | '…' in '…' does not match the requirement in '…': expected '…', found '…' | '…' i '…' passer ikke med kravet i '…': forventet '…', fant '…' |
| E1110 | '…' can only conform to protocols; '…' is not one | '…' kan bare følge protokoller; '…' er ikke en |
| E1111 | '@…' is only for the standard library | '@…' er bare for standardbiblioteket |
| E1112 | '…' is private to the service '…'; from outside, only its messages can be used | '…' er privat for tjenesten '…'; utenfra kan bare meldingene brukes |
| E1113 | 'comptime' code cannot use capability handles | 'comptime'-kode kan ikke bruke håndtak |
| E1114 | 'comptime' code cannot call '…': it prints, starts tasks, uses a handle, or may block or wait | 'comptime'-kode kan ikke kalle '…': den skriver ut, starter oppgaver, bruker et håndtak, eller kan blokkere eller vente |
| E1115 | cannot tell the type of this value; write it: let name: Type = ... | kan ikke avgjøre typen til denne verdien; skriv den: let navn: Type = ... |
| E1116 | cannot tell what '…' is in this call to '…'; give it more to go on, such as a type on the variable | kan ikke avgjøre hva '…' er i dette kallet til '…'; gi mer å gå på, som en type på variabelen |
| E1117 | '…' is already declared in this block | '…' er allerede deklarert i denne blokken |
| E1118 | '…' contains itself, so it would never end; use a class, an array or an optional class reference | '…' inneholder seg selv og ville aldri ta slutt; bruk en klasse, en liste eller en valgfri klassereferanse |
| E1119 | protocol '…' cannot conform to itself | protokollen '…' kan ikke følge seg selv |
| E1120 | the value of '…' is not known here: it depends on itself or comes later; give it a type: const …: Type = ... | verdien av '…' er ikke kjent her: den avhenger av seg selv eller kommer senere; gi den en type: const …: Type = ... |
| E1121 | a program has one entry: one 'fn main' or one 'app'; this file has … | et program har ett inngangspunkt: én 'fn main' eller én 'app'; denne fila har … |
| E1122 | the number … does not fit in '…' | tallet … får ikke plass i '…' |
| E1123 | '…' cannot be negative | '…' kan ikke være negativ |
| E1124 | app '…' has no 'vis' block | appen '…' har ingen 'vis'-blokk |
| E1125 | a '…' can never be a '…'; 'as?' and 'is' test protocol values and numbers | en '…' kan aldri være en '…'; 'as?' og 'is' tester protokollverdier og tall |
| E1126 | '…' is not an error type | '…' er ikke en feiltype |
| E1127 | a 'defer' block cannot 'return'; it runs while the scope is being left | en 'defer'-blokk kan ikke bruke 'return'; den kjører mens skopet forlates |
| E1128 | a 'defer' block cannot 'break' or 'continue' out of its scope | en 'defer'-blokk kan ikke bruke 'break' eller 'continue' ut av skopet sitt |
| E1129 | 'nil' only matches an optional value; this is '…' | 'nil' passer bare til en valgfri verdi; dette er '…' |
| E1130 | '…' is not a protocol, so it cannot be a bound | '…' er ikke en protokoll, så den kan ikke være en grense |
| E1131 | '…' cannot be weak: only a reference to a class can be weak | '…' kan ikke være weak: bare en referanse til en klasse kan være weak |

## 15. Compilation model

- One package compiles to one WebAssembly module (`.wasm`). An app package is a `.tindrapp`: the module plus a manifest generated from the `uses` lines.
- The module imports host functions from the module `tindr` and exports `memory` and its entry points. Apps also export `render` (D64). The exact ABI is `docs/tindr-api.md`.
- Tindr validates the module and translates it to machine code ahead of time (`varde-aot`). Memory access is bounds-checked and the stack is limited, so a module cannot reach outside its sandbox whatever the compiler did.
- Compilation is designed to be fast: one pass per stage, no global inference (signatures are explicit), generics by monomorphisation, and files of a package can be parsed in parallel.

**Limits** (a program that exceeds one gets an error, never a crash): nesting depth of expressions, types, patterns and blocks 100; height of one expression tree 1000 (this is what bounds chains like `a + b + c + …`, `a.b.c.…` and `else if`); `?` marks on one type 8; strings nested in interpolations 32; source file size 2 GiB.
