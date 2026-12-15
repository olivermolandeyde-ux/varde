<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Varde – language guide

Varde is the application language of Tindr. It compiles to WebAssembly and is
designed for apps (UI) and services (backend) in one language. The compiler is
written in Rust; this guide describes the language, not the compiler.

The complete, normative description is `docs/spec.md`. The host interface is
`docs/tindr-api.md`.

## Hello

```varde
fn main() {
    print("Hei, verden!")
}
```

```sh
varde run hello.varde
varde build hello.varde -o hello.wasm
varde check hello.varde
```

`print` writes one line. `varde fmt [--check] file.varde` formats; `--norsk`
and `--english` choose keyword spelling. Errors are English by default;
`--lang no` or `VARDE_LANG=no` gives Norwegian messages.

## Values and types

- Integers: `Int`, `UInt`, `UInt8`, `UInt32`, `UInt64` (with overflow checks).
- Floating point: `Float` (64-bit) and `Float32`.
- `Bool`, `String`, `Char`, tuples `(Int, String)`, arrays `[Int]`, dictionaries
  `[String: Int]`, ranges `0..<5` and `0...5`.
- `Optional<T>` is written `T?`; `nil` is the empty value.
- `Result<T, E>` for explicit errors.
- Arrays and dictionaries are values: assigning one copies it (copy-on-write).

```varde
fn main() {
    var tall = [5, 3, 8]
    tall.leggTil(13)
    let partall = tall.filter { n in n % 2 == 0 }
    let alder = ["Kari": 41]
    let kanskje: Int? = nil
}
```

## Functions, structs, generics

```varde
struct Stabel<T> {
    var elementer: [T] = []

    mut fn dytt(verdi: T) { elementer.leggTil(verdi) }
    mut fn pop() -> T? { elementer.fjernSiste() }
}

protocol Tegnbar {
    fn tegn() -> String
}

fn størst<T: Comparable>(a: T, b: T) -> T {
    if a > b { a } else { b }
}
```

`let` is immutable, `var` is mutable. A `mut fn` may change `self`. `extend
Int: Tegnbar { ... }` adds protocol conformance to an existing type. Closures
are `{ x in x * 2 }`; `map`, `filter`, `fold` and friends work on collections.

## Enums and match

```varde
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

`match` must cover every case, or end with `_`. Patterns bind fields, tuples and
ranges, and may have a guard (`x if x % 2 == 0`). `if let` and `guard let` bind
an Optional.

## Errors

```varde
enum ParseFeil: Error { tom, ugyldigTegn(tegn: Char) }

fn tilTall(tekst: String) throws -> Int {
    guard !tekst.erTom else { throw ParseFeil.tom }
    // ...
    42
}

fn sum(a: String, b: String) throws -> Int {
    let x = try tilTall(a)
    let y = try tilTall(b)
    x + y
}
```

`try` propagates, `try?` turns the error into `nil`, `try!` traps on error.
`do { ... } catch Pattern { ... } catch { ... }` handles errors. A throwing
function's error type is `Error`; use `Result<T, E>` when you want the error in
the type.

## Capabilities – no handle, no access

Files, network, camera, microphone and other services are **handles**. A
function can only use a capability it received as a parameter or as a `uses`
declaration. There is no global file or network access.

```varde
import tindr.fil

app Notater {
    uses filer: Files
    uses klokke: Clock

    @tilstand var tekst = ""

    vis {
        Kolonne {
            Tekstfelt(tekst) { ny in tekst = ny }
            Knapp("Lagre") { await lagre() }
        }
    }

    async fn lagre() {
        do {
            try await skriv(filer.mappe("notater"), "idag.txt", tekst)
        } catch {
            tekst = "feil: \(feil)"
        }
    }
}

async fn skriv(mappe: Dir, navn: String, innhold: String) throws {
    let fil = try await mappe.opprett(navn)
    try await fil.skriv(innhold)
}

// This function has no handle, so it cannot touch a file, the network or
// the clock.
fn tellOrd(tekst: String) -> Int {
    tekst.splitt(" ").filter { ord in !ord.erTom }.antall
}
```

The type checker rejects a capability call without the handle. Passing a handle
to another function is explicit and visible in its type.

## Async, await and blocking

UI code must never block. `async fn` may `await` host operations; `await` is
only allowed in async code. `spawn { ... }` starts a task; `await oppgave.verdi()`
waits for it, and `første(a, b)` waits for the first of two.

`blocking fn` is for slow work (file reads, heavy computation). It may only be
called from a `tjeneste`, never from an `app` or another UI path. The type
checker enforces this.

```varde
blocking fn tellPrimtall(grense: Int) -> Int {
    var antall = 0
    for n in 2...grense {
        var primtall = true
        var d = 2
        while d * d <= n {
            if n % d == 0 { primtall = false; break }
            d += 1
        }
        if primtall { antall += 1 }
    }
    antall
}

tjeneste Regner {
    melding primtall(under: Int) -> Int { tellPrimtall(under) }
}

app Primtall {
    uses regner: Regner
    @tilstand var svar = "?"

    vis {
        Kolonne {
            Tekst("Primtall: \(svar)")
            Knapp("Regn ut") {
                svar = "\((try? await regner.primtall(under: 1_000_000)) ?? -1)"
            }
        }
    }
}
```

## Apps and views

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

`vis` (or `view`) describes the tree: `Kolonne`, `Rekke`, `Tekst`, `Knapp`,
`Tekstfelt`, `Avkrysning`, with modifiers such as `.stil(.dempet)`,
`.utfylling(.l)` and `avstand: .s`. `@tilstand` is reactive local state; a
change redraws. `komponent Navn(...) { vis { ... } }` (or `component ... view`)
is a reusable view; pass a closure for an event.

`if` and `for` work inside `vis`. Event handlers are closures and may change
`@tilstand`. Every event callback is bound to the picture that created it, so a
stale event after a redraw or hot reload is ignored.

## Services and supervision

```varde
enum LagerFeil: Error {
    ukjentVare(String)
}

tjeneste Lager {
    uses logg: Log
    var varer: [String: Int] = [:]

    melding leggTil(navn: String, antall: Int) {
        varer[navn] = (varer[navn] ?? 0) + antall
        logg.skriv("la til \(navn)")
    }

    melding ta(navn: String, antall: Int) throws -> Int {
        guard let finnes = varer[navn] else { throw LagerFeil.ukjentVare(navn) }
        varer[navn] = finnes - antall
        finnes - antall
    }

    restart .alltid(maks: 5, perSekunder: 60)
}
```

A `tjeneste` handles one message at a time and can restart after a crash.
Clients get the service as a handle (`uses lager: Lager`) and call messages
with `await`. A crash is reported to waiting callers; `restart .alltid` brings
the service back, `restart .aldri` leaves it down.

## Modules, packages and comptime

`import tindr.fil` imports a module. `varde pkg app.varde` writes a `.tindrapp`
(manifest with capabilities, contract version and module) and `varde.lock`.
Today a package is one source file; a dependency graph between packages is not
compiled yet (see `docs/STUBS.md`).

`comptime` evaluates at compile time instead of macros:

```varde
fn fakultet(n: Int) -> Int { if n <= 1 { 1 } else { n * fakultet(n - 1) } }

fn main() {
    print("\(comptime fakultet(10))")   // computed by the compiler: 3628800
}
```

The compiler runs a `comptime` expression of a number, `Bool` or `Char` and puts the
value where the expression was. Errors in that code (division by zero,
overflow, an index out of range, a thrown error) and code that runs more than
10 000 000 steps stop the compilation (E0310–E0315). A `comptime` of a `String`
or a list gives the same result, but it is computed where it is used (see `docs/spec.md` §13).

## Packages with dependencies

A package is a folder with a `varde.pkg` and `.varde` files. The manifest names the package and what it needs:

```text
navn = "app"
versjon = "0.1.0"

[avhengigheter]
kalender = "^1.0"
tid = { sti = "../tid" }
```

(`name`, `version`, `[dependencies]` and `path` mean the same.) A requirement is `^1.2` (the same major version, at least 1.2.0), `~1.2` (the same minor version), `=1.2.3`, `>=1.2` or `*`; a bare `1.2.3` means `^1.2.3`. A path points at another package folder.

Packages from a register come from a **register**, which is a folder `<register>/<name>/<version>/`: `varde publish --register DIR` copies a package there (a version is never replaced), and `--register DIR` or the environment variable `VARDE_REGISTER` names it for `build`, `run`, `install`, `update`, `add` and `tree`.

`varde install` picks, for every name, the highest version that fits all requirements, and writes `varde.pakker.lock` (name, version, where from, SHA-256 of the files). Later builds keep the locked versions while they fit; `varde update [name]` lets them move; `--locked` makes a build fail when the lock file would change. A package whose files changed under the same version is refused (use `varde update name` when the change is intended). All packages share one namespace, so a name has one version: two requirements that no version satisfies together are an error that names both, and two packages declaring the same top-level name are an error too.

In code, `import kalender` or `import kalender.modul` brings in a declared dependency. A dependency may not declare an `app`, a service or a compiler unit: only the program itself gets rights (handles). `varde add name [requirement | --path dir]` edits `varde.pkg` (comments stay) and resolves; `varde tree` shows who depends on what (it only looks; it never writes the lock file). `tindr` and `varde` cannot be package names, and a package in a register may not depend on a folder by path.

The register is a plain folder; there is no network registry, and the checksum shows that the content is the same, not who made it.

## Tools

- `varde build file.varde [-o out.wasm] [--unit Navn]`
- `varde run file.varde`
- `varde build file.varde --debug` – adds function names and places (`varde.debug`)
- `varde check [--json] file-or-folder ...` – a folder means every `.varde` file below it; `--json` prints the diagnostics as one JSON array (file, line, column, code, message)
- `varde fmt [--check] [--norsk|--english] file-or-folder ...`
- `varde profile file.varde [--top N]` – calls and instructions per function
- `varde debug file.varde [--script file]` – debugger: break, run, continue, step, next, finish, bt, locals
- `varde pkg file.varde [-o out.tindrapp] [--check]`
- `varde install [dir]`, `varde update [name...]`, `varde add name [requirement | --path dir]`, `varde tree [dir]`, `varde publish [dir] --register DIR` – packages with dependencies (see above)
- `varde lsp` – language server (completion, go to definition, references, rename, outline, workspace symbols, formatting, signature help, semantic tokens, diagnostics including `comptime` errors)
- `varde dap` – Debug Adapter Protocol server for editors; the VS Code extension in `editors/vscode/` starts `lsp` and `dap`

`docs/guide-no.md` is the Norwegian edition of this guide. `docs/spec.md` has
the grammar and the normative rules; `docs/developing-en.md` explains the
compiler itself.

## Compiler status

Varde 1.0's compiler is written in Rust. V9 compiles it to WebAssembly and runs
it on Varde's own engine. A second compiler, written in Varde (V10,
`compiler/`), gives the same WebAssembly as the Rust compiler and builds itself
with `just bootstrap`. `varde build` still runs the Rust compiler; see
`docs/developing-en.md`.

## Language version and sequences

A program may say which language version it was written for on its first line: `#version 11` (or `#versjon 11`, or `#språk norsk versjon 11`). An unknown version is an error (E0015). `Sequence<Element>` is a generic protocol with a `neste()` method: `for` works over every type that conforms to it. A task that nobody references any more is cancelled, and its next `await` throws `Avbrutt`. See `docs/spec.md` §4, §8 and §14.
