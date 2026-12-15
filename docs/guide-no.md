<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Varde – språkguide

Varde er applikasjonsspråket til Tindr. Det kompileres til WebAssembly og er
laget for både apper (UI) og tjenester (backend) i ett språk. Kompilatoren er
skrevet i Rust; denne guiden beskriver språket, ikke kompilatoren.

Den fullstendige, normative beskrivelsen er `docs/spec.md`. Vertsgrensesnittet
er `docs/tindr-api.md`.

## Hei

```varde
fn main() {
    print("Hei, verden!")
}
```

```sh
varde run hei.varde
varde build hei.varde -o hei.wasm
varde check hei.varde
```

`print` skriver én linje. `varde fmt [--check] fil.varde` formaterer; `--norsk`
og `--english` velger nøkkelordform. Feilmeldinger er engelske som standard;
`--lang no` eller `VARDE_LANG=no` gir norsk.

## Verdier og typer

- Heltall: `Int`, `UInt`, `UInt8`, `UInt32`, `UInt64` (med overflytsjekk).
- Flyttall: `Float` (64 bit) og `Float32`.
- `Bool`, `String`, `Char`, tupler `(Int, String)`, lister `[Int]`, ordbøker
  `[String: Int]`, områder `0..<5` og `0...5`.
- `Optional<T>` skrives `T?`; `nil` er den tomme verdien.
- `Result<T, E>` for eksplisitte feil.
- Lister og ordbøker er verdier: en tilordning kopierer (copy-on-write).

```varde
fn main() {
    var tall = [5, 3, 8]
    tall.leggTil(13)
    let partall = tall.filter { n in n % 2 == 0 }
    let alder = ["Kari": 41]
    let kanskje: Int? = nil
}
```

## Funksjoner, structs og generics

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

`let` er uforanderlig, `var` er foranderlig. En `mut fn` kan endre `self`.
`extend Int: Tegnbar { ... }` legger protokolltilhørighet til en eksisterende
type. Closures er `{ x in x * 2 }`; `map`, `filter`, `fold` og venner virker på
samlinger.

## Enum og match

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

`match` må dekke alle tilfeller, eller slutte med `_`. Mønstre binder felter,
tupler og områder, og kan ha en vakt (`x if x % 2 == 0`). `if let` og
`guard let` binder en Optional.

## Feil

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

`try` sender feilen videre, `try?` gjør den om til `nil`, `try!` feller på feil.
`do { ... } catch Mønster { ... } catch { ... }` håndterer feil. En kastende
funksjon har feiltypen `Error`; bruk `Result<T, E>` når du vil ha feilen i typen.

## Capabilities – uten håndtak, ingen tilgang

Filer, nett, kamera, mikrofon og andre tjenester er **håndtak**. En funksjon
kan bare bruke en capability den har fått som parameter eller som `uses`. Det
finnes ingen global fil- eller nettilgang.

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

// Denne funksjonen har ikke noe håndtak, så den kan ikke røre en fil,
// nettet eller klokken.
fn tellOrd(tekst: String) -> Int {
    tekst.splitt(" ").filter { ord in !ord.erTom }.antall
}
```

Typesjekken avviser et capability-kall uten håndtaket. Å gi et håndtak videre
til en annen funksjon er eksplisitt og synlig i typen.

## Async, await og blokkering

UI-kode skal aldri blokkere. `async fn` kan `await`-e vertsoperasjoner; `await`
er bare lov i asynkron kode. `spawn { ... }` starter en oppgave;
`await oppgave.verdi()` venter på den, og `første(a, b)` venter på den første av
to.

`blocking fn` er for tregt arbeid (fillesing, tung regning). Den kan bare kalles
fra en `tjeneste`, aldri fra en `app` eller en annen UI-vei. Typesjekken
håndhever det.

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

## Apper og visninger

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

`vis` (eller `view`) beskriver treet: `Kolonne`, `Rekke`, `Tekst`, `Knapp`,
`Tekstfelt`, `Avkrysning`, med modifikatorer som `.stil(.dempet)`,
`.utfylling(.l)` og `avstand: .s`. `@tilstand` er reaktiv lokal tilstand; en
endring tegner på nytt. `komponent Navn(...) { vis { ... } }` (eller
`component ... view`) er en gjenbrukbar visning; gi en closure for en hendelse.

`if` og `for` virker inne i `vis`. Hendelsesbehandlere er closures og kan endre
`@tilstand`. Hvert callback hører til bildet som lagde det, så en gammel hendelse
etter en omtegning eller hot reload ignoreres.

## Tjenester og supervisjon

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

En `tjeneste` behandler én melding om gangen og kan startes på nytt etter et
krasj. Klienter får tjenesten som et håndtak (`uses lager: Lager`) og kaller
meldinger med `await`. Et krasj rapporteres til ventende kall; `restart .alltid`
starter tjenesten igjen, `restart .aldri` lar den ligge nede.

## Moduler, pakker og comptime

`import tindr.fil` importerer en modul. `varde pkg app.varde` skriver en
`.tindrapp` (manifest med rettigheter, kontraktsversjon og modul) og
`varde.lock`. I dag er en pakke én kildefil; en avhengighetsgraf mellom pakker
kompileres ikke ennå (se `docs/STUBS.md`).

`comptime` regnes ut ved kompilering i stedet for makroer:

```varde
fn fakultet(n: Int) -> Int { if n <= 1 { 1 } else { n * fakultet(n - 1) } }

fn main() {
    print("\(comptime fakultet(10))")   // regnes ut av kompilatoren: 3628800
}
```

Kompilatoren kjører et `comptime`-uttrykk av et tall, `Bool` eller `Char` og setter
verdien inn der uttrykket sto. Feil i koden (deling på null, overflyt, indeks
utenfor, en kastet feil) og kode som kjører mer enn 10 000 000 steg stopper
kompileringen (E0310–E0315). Et `comptime` av en `String` eller en liste gir
samme resultat, men regnes ut der det brukes (se `docs/spec.md` §13).

## Verktøy

- `varde build fil.varde [-o ut.wasm] [--unit Navn]`
- `varde run fil.varde`
- `varde build fil.varde --debug` – legger til funksjonsnavn og steder (`varde.debug`)
- `varde check [--json] fil-eller-mappe ...` – en mappe betyr alle `.varde`-filer under den; `--json` skriver feilene som én JSON-liste (fil, linje, kolonne, kode, melding)
- `varde fmt [--check] [--norsk|--english] fil-eller-mappe ...`
- `varde profile fil.varde [--top N]` – kall og instruksjoner per funksjon
- `varde debug fil.varde [--script fil]` – debugger: break/bryt, run/kjør, continue/fortsett, step/steg, next/neste, finish/ut, bt/spor, locals/lokale
- `varde pkg fil.varde [-o ut.tindrapp] [--check]`
- `varde lsp` – språkserver (fullføring, gå til definisjon, referanser, omdøping, oversikt, symbolsøk, formatering, signaturhjelp, semantiske tokens, feil også fra `comptime`)
- `varde dap` – Debug Adapter Protocol-server for editorer; VS Code-utvidelsen i `editors/vscode/` starter `lsp` og `dap`

`docs/guide-en.md` er den engelske utgaven. `docs/spec.md` har grammatikken og
de normative reglene; `docs/developing-no.md` forklarer kompilatoren.

## Kompilatorstatus

Kompilatoren til Varde 1.0 er skrevet i Rust. V9 kompilerer den til
WebAssembly og kjører den på Vardes egen motor. En annen kompilator, skrevet i
Varde (V10, `compiler/`), gir samme WebAssembly som Rust-kompilatoren og bygger
seg selv med `just bootstrap`. `varde build` bruker fortsatt Rust-kompilatoren;
se `docs/developing-no.md`.

## Språkversjon og sekvenser

Et program kan si hvilken språkversjon det er skrevet for i første linje: `#versjon 11` (eller `#version 11`, eller `#språk norsk versjon 11`). En ukjent versjon er en feil (E0015). `Sequence<Element>` er en generisk protokoll med metoden `neste()`: `for` virker over alle typer som følger den. En oppgave som ingen refererer til lenger, avbrytes, og neste `await` kaster `Avbrutt`. Se `docs/spec.md` §4, §8 og §14.
