<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# V10.2–V10.5 – arkitektur for den Varde-skrevne kompilatoren

**Status: arkitekturarbeid, ikke implementasjon.** Dette dokumentet beskriver hvordan
lexer, parser, AST, navneoppslag, typesjekk, IR og WASM-backend skal henge sammen når
kompilatorlogikken flyttes til Varde. Ingen kompilatorkode er endret i denne runden.
V10.1b hello-gaten er fortsatt blokkert og ikke flyttet, D76 gjelder uendret, og V10 er
ikke selvhostende.

Dokumentet er grunnlaget for V10.2–V10.5. Det skal godkjennes før den første
arkitektur­endringen. Det erstatter ikke milepælsfilene, `docs/spec.md` eller
`docs/tindr-api.md`; der disse er uenige, gjelder spesifikasjonen og kontrakten.

## 1. Konklusjon og omfang

Den eksisterende Rust-kompilatoren er en sammenhengende, testet pipeline fra kilde til
WASM, men den er ikke en kompilator som Varde kan kjøre. Målet er ikke å pakke inn Rust-
kompilatoren. Målet er en egen pipeline i Varde med samme språk, samme semantikk og
samme vertskontrakt:

```text
kilde/pakke
  → SourceMap
  → lexer
  → TokenStream
  → parser
  → AST
  → navneoppslag
  → Bindings/Env
  → typesjekk
  → Checked
  → lavering
  → Varde IR
  → WASM-koder
  → WASM-modul
```

Rust beholder plattformoppgavene: `varde-wasm`, `varde-aot`, `varde-host-mock`,
`varde-rt`, CLI/pakking/LSP og bootstrap-harnesset. Rust skal ikke utføre lexing,
parsing, navneoppslag, typesjekk, lavering eller WASM-koding på vegne av den
Varde-skrevne kompilatoren. Stage0 er den eksisterende Rust-kompilatoren og brukes bare
til å bygge stage1.

V10.2–V10.5 er bevisst delt. En lexer alene er ikke en kompilator, en parser alene er
ikke en kompilator, og en backend som bare håndterer en demonstrasjonsdelmengde er ikke
Varde. Hver delmilepæl får egne tester og egne stoppunkter.

## 2. Hva som finnes i dag

### 2.1 Dagens kjede

`varde_cli::compile` gjør i dag:

1. `varde_syntax::parse_all(&src)` gir `File` og eventuelle `Diagnostic`.
2. `varde_types::check_program(&file)` gir `Checked { env, types, errors, std_errors }`.
3. `varde_ir::lower_unit(&mut checked, optimize, unit)` gir en `varde_ir::ir::Module`.
4. `varde_wasmgen::emit(&module)` gir WASM-bytes.

`compile_unit` velger en `app`, `tjeneste`, `kompilator` eller `main`. `compile_module`
og `compile_module_unit` stopper før WASM-koding når testene skal se IR. `varde_cli` har
også pakkehåndtering, `.tindrapp`, LSP og CLI, men disse er ikke kompilatorstadier.

### 2.2 Dagens mellomformer

| Stadium | Viktige Rust-typer | Merknad |
|---|---|---|
| Kilde | `String`, `Span { start, end }` | `Span` er byteoffset i én tekst. |
| Lexer | `Lexed { tokens, norwegian, comments }`, `Token`, `TokenKind`, `StrPiece` | Kommentarer og formatteringsmerker holdes utenfor AST. |
| Parser | `File`, `Item`, `Expr`, `Stmt`, `Pattern`, `Span` | AST eier spans; parseren har feilgjenoppretting og grenser. |
| Navn/typer | `Env<'a>`, `Decl`, `Res`, `Types`, `TyId`, `DeclId` | `Env` låner AST-en. Globals/members/known er `BTreeMap`. |
| Typesjekk | `Checked<'a> { env, types: ExprTypes, errors, std_errors }` | `ExprTypes` er et oppslag på `(FileId, start, end)`. |
| Lavering | `Module`, `Func`, `Instr`, `Repr`, `Rt` | `Instr` er en nøstet, WASM-formet trestruktur; runtime-hjelpere genereres som IR. |
| Koding | `varde_wasmgen::emit` | Seksjoner, imports, tabell, minne, eksporter, data og `varde.closures`. |
| Kjøring | `varde-wasm`, `varde-host-mock`, `varde-aot` | Tolken, testverten og AOT-backendene leser den samme modulen. |

Dagens parser er rekursiv og har eksplisitte grenser (blant annet dybde 100, høyde
1000 og 50 feil). Parserens kommentarer og `nl_before`/mellomrom er nødvendige for
`varde fmt`, men ikke for typesjekk eller kodegenerering. Den Varde-skrevne kompilatoren
skal ikke gjøre formattering til et kompilatorstadium.

### 2.3 Dagens ABI og modulform

- `varde_rt` fastsetter kontrakt 0.8, importmodulen `tindr` og minnelayouten.
- En app eksporterer `start`, `render`, `ui_event`, `alloc` og `resume`; en tjeneste
  eksporterer `start`, `gate_message`, `alloc` og `resume`; `fn main` eksporterer
  `main`. Minnet eksporteres som `memory`, og `varde_live` brukes av testene.
-  `varde-wasmgen` bruker alltid tabell 0 og minst én side. `call_indirect` er med,
  `memory.copy` er bulk-minne (tolken og AOT kjenner også `memory.fill`), og IR-en har
  `I32`, `I64` og `F64` (ingen `F32`/SIMD).
- Hver heapblokk har 16 byte header: `RC` (0), `DROP` (4), `SIZE` (8), `WEAK` (12),
  payload fra 16. Strenger har lengde ved 16 og UTF-8-bytes ved 24. Lister har
  lengde/kapasitet ved 16/20 og elementer ved 24. `DATA_BASE` er 16.
- `varde_ir::rt::Rt` genererer runtime-hjelpere som IR. Det er ikke et kall til Rust i
  den ferdige modulen. Modulen importerer bare vertsfunksjoner fra `tindr` (i praksis
  også `log_write` selv når den ikke brukes).

### 2.4 Dagens bootstrap- og pakkefundament

`varde_selfhost` er en Rust-`cdylib` for `wasm32-wasip1` med V9-ABI:
`varde_input_ptr`, `varde_input_capacity`, `varde_compile`, `varde_result_ptr`,
`varde_result_len`, `varde_error_ptr` og `varde_error_len`. Det er en Rust-kompilator
som kjører på Vardes egen motor, ikke en Varde-kompilator.

`varde_cli::package` finner `.varde`-filer, sjekker samme-pakke-import og sykler og
kompilerer dem sammen i deterministisk rekkefølge. Samme-pakke-moduler deler fortsatt
ett navnerom. Det er et fundament, ikke en full modulgraf.

## 3. Prinsipper for den nye kompilatoren

1. **Én semantikk, ikke to.** Den Varde-skrevne kompilatoren skal produsere moduler som
   den eksisterende `varde-wasm`, `varde-host-mock` og `varde-aot` godtar. Det skal ikke
   lages en ny runtime eller et nytt ABI.
2. **Ingen skjult Rust-kompilering.** Stage1 og senere skal ikke kalle Rust-kompilatoren
   for lexing, parsing, typer, IR eller koding. Rust kan tilby vert, filsystem,
   bootstrap-transport og testverktøy.
3. **Eide data, ikke lånte AST-er.** Varde har ikke Rust-livstider. Hvert stadium eier
   sine data, og forbindelser går via stabile heltalls-ID-er og spenn, ikke pekere.
4. **Determinisme er en del av kontrakten.** Ingen utskrift kan avhenge av
   hash-iterasjon, minneadresse, tid, filsystemrekkefølge eller tilfeldighet. Stage2 og
   stage3 skal bli byte-identiske.
5. **Feil er data.** Alle stadier returnerer diagnostikk med kode, spenn, alvor og
   eventuelt forslag. Et stadium skal ikke panikke på brukerens kilde.
6. **Bygg for sjølhosting fra første dag.** Ingen konstruksjon som bare kan virke når
   verten er Rust, og ingen Varde-funksjon som krever en Rust-callback for å virke.
7. **Korrekthet før optimalisering.** Første mål er riktig kode og 0 levende objekter.
   Optimalisering og størrelse kommer etter at stage2 == stage3 er bevist.

## 4. Datamodell

Dette er målgrensesnitt, ikke implementert kode. Navnene er valgt for å kunne
sammenlignes med Rust-typene uten å kopiere dem.

### 4.1 Kilde, spenn og diagnostikk

```varde
struct Span {
    var fil: Int
    var start: Int       // byteoffset i fil.tekst
    var slutt: Int
}

struct SourceFile {
    var sti: String
    var tekst: String
    var linjestart: [Int] // byteoffset for hver linje, for linje/kolonne
}

struct SourceMap {
    var pakke: String
    var filer: [SourceFile]
}

struct Diagnostic {
    var kode: String      // for eksempel "E0108"
    var alvor: Alvor      // feil, advarsel
    var spenn: Span
    var args: [String]    // verdiene som skal inn i malen
    var forslag: Forslag?
}

struct Forslag {
    var spenn: Span
    var erstatning: String
}
```

`Span` er alltid et byteområde i én bestemt fil. Det gjør flerfilspakker og
feilmeldinger entydige. `linje/kolonne` beregnes fra `linjestart`, teller tegn (ikke
UTF-16 eller byte) og er 1-basert, som i dagens `line_col` og diagnostikk.

Diagnostikkens tekst ligger i en katalog med stabile koder, engelsk mal og norsk mal.
Koden er den samme som i `crates/varde-syntax/src/messages.rs` der koden allerede
finnes. Nye feil får ny kode og begge språk. `render` gir samme format som i dag:
`fil:linje:kolonne: error[E0108]: ...`, med kildeutdrag og forslag. Norsk er standard i
CLI; engelsk er tilgjengelig med språkvalg.

**Ikke gjør:** ikke lagre en ferdig norsk streng i hvert `Diagnostic`. Da kan ikke
katalogen testes for fullstendighet, og engelsk/norsk kan drive fra hverandre.

### 4.2 Tokens

```varde
struct Token {
    var slag: TokenSlag
    var spenn: Span
    var linjeskift_foran: Bool
    var mellomrom_foran: Bool
}

enum TokenSlag {
    navn(String)
    heltall(Int)
    flyttall(Float)
    streng([StrengDel])
    tegn(Char)
    nokkelord(Nokkelord)
    operator(Operator)
    slutt
}

enum StrengDel {
    tekst(String)
    uttrykk(Span)       // indre kilde, parses rekursivt
    escape(String)
}
```

`linjeskift_foran` og `mellomrom_foran` er med fordi Varde-syntaksen er
linjesensitiv. Kommentarer er en egen liste i `Lexed` og skal ikke bli tokens i
kompilatoren. `StrengDel.uttrykk` peker på et avgrenset område i samme fil; parseren
lexer og parser dette området med samme regler og samme dybdegrense. Det gir
interpolasjon uten å gjøre tokens til en rekursiv eid struktur.

Lexeren skal håndtere BOM, `#språk norsk`/`#lang en`, alle kommentarformer, Unicode-
identifikatorer (inkludert æøå), tallprefikser, escape-sekvenser, `\(...)`, og
feilgjenoppretting ved nesten alle tegn. Ugyldig UTF-8 kan ikke komme inn via
`String`-inngangen; en pakke må derfor avvises før lexing hvis en fil ikke er gyldig
UTF-8.

### 4.3 AST med arena og NodeId

Varde-typer kan ikke inneholde seg selv direkte som verdier. AST-en skal derfor være en
arena av noder, ikke rekursive Varde-verdier:

```varde
struct Ast {
    var noder: [Node]
    var fil: Int
}

struct Node {
    var spenn: Span
    var slag: NodeSlag
}

enum NodeSlag {
    fil(rot: [NodeId])
    deklarasjon(Deklarasjon)
    setning(Setning)
    uttrykk(Uttrykk)
    monster(Monster)
    type(TypeNode)
}
```

Alle barn er `NodeId` (en `Int`), ikke innebygde noder. Dette gir:

- ett eierskap: `Ast` eier alle noder;
- stabile nøkler for typesjekk og lavering;
- ingen sykliske Varde-verdier;
- enkel frigjøring når kompileringen er ferdig;
- mulighet for eksplisitt stakk i parser og typesjekk.

Parserens `NodeId` er også nøkkelen i `Checked`: `typer: [TyId]` og
`oppslag: [Oppslag]` indekseres med `NodeId`. Dette erstatter Rust-ens
`(FileId, start, end)`-oppslag og er både raskere og mer deterministisk. Spennet
beholdes for diagnostikk og for verktøy.

Parseren skal gjenopprette feil på samme måte som i dag: minst én nyttig feil, maks 50
feil, aldri panikk, og en `Error`-node der en konstruksjon mangler. AST-en skal være
komplett nok til hele `docs/spec.md`, ikke bare en delmengde. Kommentarer og
formatteringsmarkeringer holdes utenfor `Ast`; `varde fmt` kan senere få sin egen
representasjon.

### 4.4 Navn, moduler og symboler

```varde
struct Bindings {
    var moduler: [Modul]
    var deklarasjoner: [Deklarasjon]
    var globale: SymbolTabell
    var medlemmer: [SymbolTabell]  // per type
    var oppslag: [Oppslag]         // indeksert med NodeId
}

struct Modul {
    var sti: String
    var navn: String
    var importer: [Import]
    var eksporter: [String]
    var fil: Int
}

enum Oppslag {
    lokal(LokalId)
    global(DeclId)
    funksjon(DeclId)
    type(DeclId)
    konstruktor(DeclId)
    medlem(DeclId)
    enumtilfelle(DeclId, Int)
    modul(ModulId)
    feil
}
```

Globale navn og medlemmer ligger i sorterte tabeller med binærsøk. Det gir determinisme
uten `Dictionary`-ens lineære oppslag. Duplikater, skyggelegging, aliaser, private
medlemmer, ukjente navn og modulsykluser gir diagnostikk. Samme-pakke-moduler kan dele
navnerom bare når spesifikasjonen sier det; modulære navnerom skal ikke være en skjult
global tabell.

### 4.5 Typer

```varde
struct Types {
    var typer: [Ty]
    var nokler: [String]   // kanonisk nøkkel per TyId
}

enum Ty {
    tom
    aldri
    feil
    heltall(Int)
    flyttall(Flyt)
    boolsk
    tegn
    tekst
    liste(TyId)
    ordbok(TyId, TyId)
    valgfri(TyId)
    tuppel([TyId])
    funksjon(FnTy)
    navngitt(DeclId, [TyId])
    parameter(DeclId)
}
```

`TyId` er en internert id. Interningen må være deterministisk: samme kanoniske
nøkkel gir samme id, uansett hvilken rekkefølge typene ble oppdaget i. En sortert
nøkkeltabell med binærsøk er nok for V10.4; en mer avansert map er en senere ytelse-
sak, ikke en arkitekturforutsetning.

Typesjekken er toveis (forventet type når den finnes, ellers inferens), med
substitusjon for generics. Den skal dekke minst:

- `Optional`, `Result`, `throws`/`try`/`do`/`catch`, `guard`;
- enum + `match` med dekningssjekk og smarte typer;
- generics, protokoller, `extend`, `comptime`-renhet;
- `app`, `vis`, `@tilstand`, `component`, tjenester og meldinger;
- capability-håndtak: fil, nett, kamera, mikrofon og andre Tasks;
- forbud mot blokkering i UI-kode og riktig `async`/`await`/`spawn`;
- tilgangskontroll og sendbare verdier i meldinger.

Capability-regelen er ikke en spesialcase i backend. Den skal være en typefeil før
lavering: en funksjon som bruker fil uten et `Files`-håndtak, eller en UI-funksjon som
kaller en blokkerende funksjon, skal ikke nå IR.

### 4.6 Sjekket program

```varde
struct Checked {
    var ast: Ast
    var bindings: Bindings
    var typer: Types
    var node_typer: [TyId]
    var node_oppslag: [Oppslag]
    var feil: [Diagnostic]
    var std_feil: [Diagnostic]
}
```

`Checked` eier alt og kan sendes videre uten livstider. `std_feil` er en
kompilatorfeil, ikke en brukerfeil. Etter typesjekk skal `node_typer` og
`node_oppslag` være ferdige for alle noder som laveringen besøker. Laveringen skal ikke
gjøre om navneoppslag eller typeinferens.

### 4.7 IR

Den Varde-skrevne IR-en skal ha samme betydning som `varde_ir::ir::Module`, men kan
være flatere enn Rust-ens rekursive `Instr`-tre. En arena med blokker er enklere å eie
og å serialisere deterministisk:

```varde
struct Module {
    var imports: [Import]
    var funksjoner: [Funksjon]
    var globaler: [Global]
    var tabell: [FuncId]
    var closures: [ClosureEntry]
    var data: [UInt8]
    var minnesider: Int
    var minne_eksport: String?
}

struct Funksjon {
    var navn: String
    var parametre: [ValType]
    var resultater: [ValType]
    var lokale: [ValType]
    var blokker: [Blokk]
    var inngang: BlokkId
    var eksport: String?
}

struct Blokk {
    var kropp: [Instruksjon]
}

enum Instruksjon {
    blokk(BlokkId)
    lokke(BlokkId)
    hvis(BlokkId, BlokkId)
    br(BlokkId)
    br_if(BlokkId)
    returner
    kall(FuncId)
    kall_import(ImportId)
    kall_indirekte(Signatur)
    ...
}
```

Blokkene ligger i funksjonen, og hopp bruker absolutte `BlokkId`-er. Kodingen regner
ut relativ dybde. Det gir ingen rekursive Varde-arrays, men samme WASM-struktur som i
dag. Hvis en flatere IR viser seg å gi dårligere optimalisering, kan V10.6 legge til
passer; det er ikke et argument for å låne Rust-ens representasjon nå.

`ValType` er `I32`, `I64` eller `F64`. `Repr` er `Void`, `I64`, `F64`, `I32` eller
`Ptr`. Nye WASM-forslag, `F32`-verdier eller SIMD skal ikke inn i V10.5; AOT- og
tolkkorpuset er fasit for hva som støttes.

## 5. Stadiumkontrakter

Hvert stadium har én eier av dataene, én feilmodell og én testbar utgang. Ingen stadium
skal trenge å kjenne Rust-implementasjonens interne typer.

### 5.1 Pakkeinngang og SourceMap

**Inn:** én `String` fra `kompilator`-ABI-en.

**Ut:** `SourceMap` og eventuelt en `Diagnostic` for ugyldig inngang.

Dagens ABI tar én tekst. For at stage1 skal kunne kompilere hele `selfhost/`-pakken,
innføres en eksplisitt, lengdeprefikset kildekonvolutt. Rå kilde skal fortsatt virke
for V9-kompatibilitet:

```text
VARDESRC/1\n
<pakkenavn-lengde> <antall-filer>\n
<pakkenavn><fil1-sti-lengde> <fil1-kilde-lengde>\n<fil1-sti><fil1-kilde>...
```

Alle lengder er ASCII-desimaltall uten fortegn; innholdet er nøyaktig så mange bytes
og må være gyldig UTF-8. Filsti er relativ og normalisert. En rå tekst uten
`VARDESRC/1` behandles som én fil med standardnavnet `<input>`. Konvolutten er ikke en
ny runtime eller et nytt verts-ABI; den er en transport for kildefiler, og den må
testes med kilder som inneholder linjeskift, anførselstegn, `\0` og æøå.

Grenser: antall filer og total lengde må ligge under ABI-ens inputkapasitet (i dag
4 MiB) og under eksplisitte, testede kompilatorgrenser. For stor eller ugyldig
konvolutt gir status 2, ikke en tom modul.

**Test:** rundtur for én fil, mange filer, tom fil, fil med `\0`, ugyldig UTF-8,
manglende lengde, for stor lengde og rå kilde. Feil skal ha fil og posisjon der det er
mulig.

### 5.2 Lexer

**Inn:** `SourceMap`.

**Ut:** `Lexed { tokens, kommentarer, feil }`.

**Krav:** hele `docs/spec.md` §2–§3, inkludert interpolasjon, nøstede kommentarer,
BOM, språkdirektiv, Unicode, tall og operatorer. Lexeren skal ikke kjenne AST eller
typer. Den skal ikke bruke `Dictionary` med ikke-deterministisk rekkefølge.

**Feil:** `Diagnostic` med `E0001`–`E0014`-familien og tilsvarende nye koder; ugyldig
tegn gir én feil og hopper ett tegn frem; uavsluttet kommentar/streng gir én feil.
Maks 50 feil, deretter en oppsummeringsfeil. Ingen `panic`, `unreachable` eller
`todo!()`.

**Test:** alle 22 eksempler og 49 `tests/run`-programmer; alle 182 parse-caser som
kilde (lexer må ikke feile på dem); egne tokensnapshot for æøå, emoji, `\0`, `\u{...}`,
interpolasjon og norsk/engelsk modus; deterministisk fuzz med vilkårlige byte-sekvenser
som er gjort om til gyldig `String`; grensetester for 100/1000-nivåer.

### 5.3 Parser

**Inn:** `Lexed` + `SourceMap`.

**Ut:** `Ast` + `feil`.

**Krav:** alle deklarasjoner, medlemmer, uttrykk, mønstre, setninger og typer i
spesifikasjonen. Feilgjenoppretting skal produsere en `Error`-node og fortsette uten å
kaste. `nl_before` brukes til linjesensitive regler. Interpolasjonsspenn parses som
avgrensede kilder med samme parser og samme dybdegrense.

**Feil:** `E0100`–`E0128` med linje/kolonne, samt forslag der en enkel erstatning er
sikker. Maks 50 feil. Parserens første feil skal være den samme som i Rust-parseren for
alle negative testcaser; formatterings-/AST-forskjeller skal ikke påvirke den.

**Test:** alle 182 parse-caser (107 ok, 75 err); alle 22 eksempler; alle
`docs/spec.md`-snutter; 49 kjøreprogrammer; AST-dump med kanonisk rekkefølge
sammenlignet med Rust som referanse; fuzz med sletting/duplisering/innsetting av
tokens; test av maksimal dybde og maksimalt antall feil.

**Ikke i V10.3:** typepåvirkning, kodegenerering og formattering. `varde fmt` kan
fortsatt være Rust-basert i V10.3; det er et verktøy, ikke kompilatorlogikk.

### 5.4 Navneoppslag og modulgraf

**Inn:** `Ast` + `SourceMap` + pakkens moduldeklarasjoner.

**Ut:** `Bindings` + `feil`.

**Krav:** to faser: først deklarer alle toppnivånavn og modulgrenser, deretter løs opp
importer, medlemmer, lokale navn, `self`, enumtilfeller og konstruktører. Skillet mellom
globalt navn og medlem skal være eksplisitt. `import` skal bygge en modulgraf med
syklusdeteksjon; samme-pakke-moduler får en definert synlighet. En import fra en annen
pakke skal gi en presis feil helt til pakkegrafen er implementert.

**Feil:** duplikat, ukjent navn, ukjent modul, syklus, privat medlem, tvetydig import
og navn som bare finnes i en annen modul. Forslag fra redigeringsavstand skal være
deterministiske og begrenset til nærliggende kandidater.

**Test:** alle positive og negative check-caser som ikke krever full typesjekk; modul-
og importtester; duplikater og skyggelegging; 2 000 symboler for å avdekke kvadratisk
oppførsel; fuzz med muterte navn.

### 5.5 Typesjekk

**Inn:** `Ast` + `Bindings` + standardbiblioteket.

**Ut:** `Checked` + `feil`.

**Krav:** hele språkets typesystem, ikke en demonstrasjonsdelmengde. Spesielt:

- deklarerte typer, inferens og forventet type;
- generics og substitusjon;
- `Optional`, `Result`, `throws`/`try`, `do`/`catch`, `guard`;
- enum, `match`, dekningssjekk, bundne mønstre og smarte typer;
- protokoller, `extend`, standardbibliotekets `@builtin`-signaturer;
- `app`/`vis`/`@tilstand`/komponenter og hendelses-closures;
- tjenester, meldinger, `gate`-tilgang og sendbare verdier;
- capabilities: et fil-, nett-, kamera- eller mikrofonhåndtak må finnes i synlig
  `uses`/parameter; bruk uten håndtak er en typefeil;
- blokkering: en blokkerende funksjon kan ikke kalles fra UI/`vis` eller vanlig
  `async` uten riktig form;
- `async`/`await`/`spawn`: bare asynkrone kall kan awaites, og UI-kode kan ikke blokkere;
- `comptime`-renhet og konstantuttrykk;
- `@tilstand`-regler og forbud mot mutasjon i `vis`.

Typesjekken skal samle feil, ikke stoppe ved første, men maks 50. Den skal ikke
fortsette med en `Error`-type som gir falske oppfølgingsfeil. Hver feil skal ha en
stabil kode og en norsk og engelsk tekst.

**Test:** alle 320 check-caser (114 ok, 206 err); minst 22 eksempler; «fil uten
håndtak»; «blokkerende kall i UI»; «await utenfor async»; «manglende enum-tilfelle»;
«feil generisk antall»; alle negative tester med forventet kode, linje og kolonne;
fuzz med muterte programmer; differensial mot Rust for akseptert/avvist og første feil.

### 5.6 Lavering til IR

**Inn:** `Checked` + valgt enhet (`main`, `app`, `tjeneste`, `kompilator`) + mål-ABI.

**Ut:** `Module` + eventuell `Diagnostic`.

**Krav:** generer alle funksjoner, monomorfiserte generiske instanser, closures,
protokoll-dispatch, drop/kopiering/tekst/sammenligning, async-maskiner, app-/
tjeneste-eksporter og runtime-hjelpere. Eierskapsmodellen skal være den samme som i
dag:

- hvert uttrykk gir en eid verdi (+1);
- mottakeren eier verdien;
- parametre og lokale frigjøres ved skopets slutt;
- runtime-hjelpere låner argumenter;
- `weak` bryter sterke sykluser;
- en `app` eller tjeneste holder bare det den skal.

Laveringen skal ikke gjette typer. Den bruker `node_typer`/`node_oppslag` fra
typesjekken. Nye konstruksjoner som ennå ikke kan kodes, skal gi `E0294` og ikke en
`todo!()` eller en tom funksjon. Midlertidige hull skal stå i `docs/STUBS.md`.

**Test:** alle `tests/run`-programmer; de 15 `main`-eksemplene; UI-, tjeneste- og
async-eksemplene etter hvert som V10.6 dekker dem; lekkasjetester med `varde_live == 0`;
optimalisert og uoptimalisert kode gir samme logg; fuzz på IR-nivå; ingen udefinert
oppførsel i runtime.

### 5.7 WASM-koding

**Inn:** `Module`.

**Ut:** `[UInt8]` (WASM-binær).

**Krav:** samme modulkontrakt som `varde-wasmgen`:

- magisk header og versjon 1;
- typeseksjon, importseksjon, funksjonsseksjon, tabell, minne, globaler, eksporter,
  elementseksjon, kode og data;
- importmodul `tindr` og kontraktens signaturer;
- eksportene som enheten krever, `memory` og `varde_live`;
- `varde.closures`-seksjonen med samme versjon og layout;
- 8-byte justering av data og heap;
- bare opkoder som `varde-wasm` og `varde-aot` faktisk støtter.

Koderen skal ikke skrive debuginfo, tidsstempler eller tilfeldig rekkefølge. Samme
`Module` skal gi samme bytes. Nye seksjoner eller nye importnavn krever en
kontraktsendring, versjon og linje i `docs/FOR-TINDR.md`.

**Test:** byte-for-byte mot `varde-wasmgen` der IR-en er identisk; ellers
struktursammenligning og kjøring; `varde-wasm` validerer og kjører; `varde-aot` bygger
og kjører korpuset; importinspeksjon; negative tester for ugyldig modul; LEB128,
seksjonslengder og `memory.copy`-immediates.

### 5.8 Runtime

Runtime-hjelperne er en del av den genererte modulen, ikke verten. Den Varde-skrevne
kompilatoren må generere eller inkludere dem med samme layout og semantikk som
`varde_ir::rt::Rt`:

- `rt_alloc`, `rt_free`, `rt_retain`, `rt_release`;
- `rt_str_new`, `rt_str_concat`, `rt_str_sub`, `rt_str_chars`, `rt_str_next`;
- `rt_str_eq`, `rt_cmp`, `rt_text`, `rt_parse_int`, `rt_int_to_str`;
- `rt_arr_alloc`, `rt_arr_reserve`, `rt_arr_push`, `rt_arr_ptr_drop`;
- `rt_dict_*`, `rt_bytes_pack`, `rt_bytes_unpack`, `rt_utf8_valid`;
- `rt_print`, `rt_live`, og hjelpere for protokoll/boxing;
- async-task-, meldings- og UI-hjelpere.

Første versjon kan generere bare det stage1-kompilatoren selv bruker, men stage2 må
kunne generere alt stage1 bruker. Det er bootstrap-kravet, ikke en valgfri optimalisering.
Ingen runtime-funksjon skal kalle Rust.

## 6. Avhengighetskart

```text
kilde/pakke ──> SourceMap ──> Lexer ──> TokenStream ──> Parser ──> Ast
                                                                  │
                                                                  ├──> Navneoppslag ──> Bindings
                                                                  │                         │
                                                                  └─────────────────────────┴──> Typesjekk ──> Checked
                                                                                                                │
                                                                                                                ├──> Lavering ──> Varde IR
                                                                                                                │                   │
                                                                                                                │                   └──> WASM-koder ──> .wasm
                                                                                                                │
                                                                                                                └──> Diagnostikk/rapport
```

| Stadium | Avhenger av | Kan ikke begynne før | Blokkerer |
|---|---|---|---|
| SourceMap | ABI-inngang | konvoluttformatet er bestemt | lexer, alle feilposisjoner |
| Lexer | SourceMap, katalog | SourceMap er testet | parser |
| Parser | Lexer, AST-skjema | lexerens tokens er stabile | navn, typer, lavering |
| Navneoppslag | Parser, modulgraf | AST og modul-ID-er er stabile | typesjekk |
| Typesjekk | Bindings, Types, std | navneoppslag og typer er stabile | lavering |
| Lavering | Checked, IR-skjema, runtime-layout | typesjekk er grønn | koding |
| Koding | IR | IR- og ABI-testene er grønne | kjøring, bootstrap |
| Runtime | Lavering | layout og eierskap er frosset | kjøring, bootstrap |

Kritiske tverrgående avhengigheter:

- **Diagnostikk-katalogen** brukes av alle stadier, men eies av syntaks/feilkatalogen.
- **Types/DeclId** brukes av navn, typer og lavering; ID-ene må være stabile gjennom
  hele kompileringen.
- **Modulgrafen** brukes av navn og lavering, men må være bestemt allerede i
  SourceMap.
- **Runtime-layout** brukes av lavering og koding, men må være en del av den felles
  ABI-en, ikke en hemmelig konstant i backend.

## 7. Kompatibilitet med V9, Tindr og AOT

Den nye kompilatoren skal ikke lage en ny runtime. Følgende er kontrakten.

### 7.1 WASM-mål og modulform

- WASM binær versjon 1, som `varde-wasm` og `varde-aot` leser.
- Ingen nye opkoder uten at begge backender og tolken støtter dem. I dag brukes blant
  annet `memory.copy` (bulk-minne); `F32`, SIMD og referansetyper er utenfor målet.
- Funksjoner kan ha flere resultater; `call_indirect` og tabell 0 brukes for closures.
- Minst én minneside; `memory` eksporteres.
- `varde_live` eksporteres for lekkasjetester.
- `varde.closures` er en custom section med versjon 1 og 24 byte per tabellplass.
- Modulen skal ikke inneholde vertsspesifikke data utenfor kontrakten.

### 7.2 Import og eksport

Importer er fra `tindr` og følger `docs/tindr-api.md` og `api/*.vapi` (kontrakt 0.8).
Kompilatoren skal bare importere funksjoner den faktisk bruker, med mindre den
eksisterende runtime legger til en ubrukt `log_write`; det skal i så fall være en kjent,
testet egenskap, ikke en skjult avhengighet.

Eksporter per enhet:

| Enhet | Påkrevde eksporter |
|---|---|
| `fn main` | `main` |
| `app` | `start`, `render`, `ui_event`, `alloc`, `resume`, `memory`, `varde_live` |
| `tjeneste` | `start`, `gate_message`, `alloc`, `resume`, `memory`, `varde_live` |
| `kompilator` | `varde_input_ptr`, `varde_input_capacity`, `varde_compile`, `varde_result_ptr`, `varde_result_len`, `varde_error_ptr`, `varde_error_len` |

`kompilator`-enheten er spesiell: den skal ikke eksportere `main`. Den er en
transportenhet for bootstrap, ikke et program. Stage1/2/3 skal bare importere
`tindr`-kontrakten (og eventuelt det bootstrap-harnesset eksplisitt gir); ingen WASI-
import i den Varde-skrevne kompilatoren. Stage0s Rust-WASI-import er bare stage0.

### 7.3 Minne og verdirepresentasjon

- 64 KiB sider; heapen vokser med `memory.grow`.
- 16-byte header; `RC` ved 0, `DROP` ved 4, `SIZE` ved 8, `WEAK` ved 12.
- `RC >= IMMORTAL` (0x4000_0000) betyr statisk/udødelig.
- Strenger: lengde ved 16, UTF-8-bytes ved 24; ingen NUL-terminering.
- Lister: lengde ved 16, kapasitet ved 20, elementer ved 24; hvert element er en
  8-byte slot.
- Strukturer/klasser: feltene ligger i faste slots etter headeren; klasser er
  referansetelte, strukturer er verdier med copy-on-write.
- `Optional` av en peker er 0 for `nil`; `Bool` og `Char` er `I32`; heltall er `I64`;
  flyttall er `F64`.
- Enums uten data er en `I32`-kasusverdi; enums med data er en boxet blokk.
- Håndtak er boxer med håndtall i headeren; `DROP` lukker vertsenden når siste eier
  forsvinner.
- Ingen GC, ingen skjult allokering og ingen udefinert oppførsel ved heltallsoverløp;
  sjekket aritmetikk trapper eller gir `Result` etter spesifikasjonen.

### 7.4 Kall og kontrollflyt

Kall følger WASM-stakken; `call_indirect` bruker tabellen og en signatur. `block`,
`loop`, `if`, `br`, `br_if`, `return` og `unreachable` har samme betydning som i
`varde-wasmgen`. `varde-aot` kan skrive flere resultatregistre, så Varde-IR må ikke
anta ett resultat. Closures har en fingerprintet layout og transient-markering i
`varde.closures`; hot reload bruker dette.

### 7.5 Feil, async, UI og tjenester

- `Result`/`throws`/`try`/`do`/`catch` har samme semantikk som i dag; en kastet feil
  ligger i `error`-globalen og bæres som en protokollboks.
- `async fn` gir en task; `await` bruker task-maskinen og `resume(op, status, value)`.
- Apper bruker `ui_begin`, `ui_node`, `ui_text`, `ui_hint`, `ui_prop`, `ui_on`,
  `ui_commit`; `@tilstand` setter dirty og gir nytt bilde; `ui_event` bruker
  callback/generasjon.
- Tjenester bruker `gate_message`, `gate_reply`, meldingskø og `restart`-supervisjon.
- Disse delene er V10.6, men IR- og ABI-formen skal planlegges allerede nå, slik at
  V10.5 ikke låser en backend som ikke kan utvides.

## 8. Selvhosting og bootstrap

### 8.1 Rekkefølge

1. **Stage0:** den eksisterende Rust-kompilatoren bygger `selfhost/` (Varde-pakken) til
   `stage1.wasm`.
2. **Stage1:** `stage1.wasm` kjøres av `varde-wasm` med bootstrap-harnesset. Den leser
   `selfhost/`-pakken gjennom `VARDESRC/1` og skriver `stage2.wasm`.
3. **Stage2:** `stage2.wasm` kompilerer samme pakke til `stage3.wasm`.
4. **Fixed point:** `stage2.wasm` og `stage3.wasm` er byte-identiske. Stage1 og stage2
   trenger ikke være identiske, fordi stage0 og stage1 kan kode ulikt; stage2 og stage3
   er samme kompilator og skal være deterministiske.
5. **Uavhengighet:** stage2/3 kjøres uten at stage0 eller Rust-kompilatoren er
   tilgjengelig. Bare `varde-wasm` og harnesset brukes.
6. **AOT:** de genererte modulene skal også bygges av `varde-aot` og kjøres på begge
   arkitekturer; AOT-gaten og 2x-benchmarken er uendret.

### 8.2 Hva stage1 kan bruke

Stage1 er bygget av stage0, så den kan i prinsippet bruke hele språket. Men alt stage1
bruker, må stage2 kunne generere. Derfor skal kompilatorkilden holde seg til en
**bootstrap-del mengde**:

- `Int`, `UInt8`, `Bool`, `String`, `Char`, `Float` der det er nødvendig;
- `Array`, `Optional`, `Result`, enums, structs/klasser og closures;
- `if`, `while`, `for`, `match`, `do`/`catch`, `try`, `defer`;
- `print` bare i testdrivere, ikke i selve kompilatoren;
- ingen UI, ingen tjenester, ingen fil-/nett-/kamera-håndtak, ingen `spawn`;
- ingen `comptime`-avhengighet som ikke kan evalueres av stage1.

Testen skal avvise en stage1/2-kilde som bruker et capability eller en UI-konstruksjon
utenfor denne delmengden, slik at bootstrap ikke blir avhengig av en senere milepæl.

### 8.3 Krav til stage2 == stage3

Følgende må være deterministisk:

- filrekkefølge og modulrekkefølge;
- symbol- og type-ID-er;
- funksjonsrekkefølge, tabellplasser, closures og dataoffset;
- navn på generiske instanser og closures;
- valg av optimaliseringspass og eventuelle vekter;
- feilmeldingstekst og språkvalg;
- ingen tid, prosess-ID, hash-seed, minneadresse eller filsystemrekkefølge.

Hash-tabeller kan brukes til oppslag, men aldri til iterasjon som påvirker utdata.
Testen skal kjøre stage2 to ganger med samme input og sammenligne bytes, og deretter
stage3.

### 8.4 Hva som ikke er selvhosting

Følgende er ikke bevis på selvhosting:

- en Rust-funksjon kalt fra en Varde-enhet;
- en hardkodet hello-modul;
- en stage1 som bare kaller stage0;
- en stage2 som bare virker når stage0 finnes;
- en kompilator som bare kompilerer en delmengde og kaller resten «ikke støttet»;
- stage2 == stage3 fordi output er normalisert eller fordi feil skjules.

V10.1b-gaten skal fortsatt kreve en ekte hello-modul gjennom V9-ABI-en, negativ kilde,
ugyldig ABI-inndata og en kompilatorfeil. Denne arkitekturen flytter ikke den gaten.

### 8.5 Kompilator-ABI med feil

Dagens `kompilator`-enhet godtar `fn kompilere(kilde: String) -> [UInt8]` og
`varde_compile` returnerer alltid 0. Det kan ikke representere en ekte
kompileringsfeil. Arkitekturen krever en additiv ABI-utvidelse:

```varde
enum Kompileringsresultat {
    ok([UInt8])
    feil(String)
}

kompilator Varde {
    fn kompilere(kilde: String) -> Kompileringsresultat
}
```

`compiler_entry` skal:

- status 0: `ok` og resultatbuffer;
- status 1: `feil` og UTF-8-diagnostikk i feilbufferen;
- status 2: ugyldig/for stor inngang, ugyldig UTF-8 eller ugyldig konvolutt.

Feilbufferen er tekst med samme format som `Diagnostic::report` og kan inneholde flere
linjer. Den er ikke en ny binær ABI. Hostnavnene og bufferfunksjonene er uendret, så
V9-harnesset kan brukes. Denne utvidelsen implementeres som en del av V10.5/V10.1b, ikke
i denne dokumentrunden.

## 9. Plan for V10.2–V10.5

Planen er bevisst mer detaljert enn milepælsoverskriftene. Hver del gate skal ha egne
tester og egen commit; ingen del skal kalles ferdig fordi neste del kompilerer.

### V10.2 – SourceMap og lexer

**Mål:** en Varde-lexer som leser samme kilde som Rust-lexeren og gir samme tokens
(eller dokumenterte, begrunnede avvik).

Arbeid:

1. Avklar `VARDESRC/1`-konvolutten og skriv tester for rå og pakket inngang.
2. Implementer `SourceMap`, linjestart og `Span`-beregning.
3. Implementer `Token`, `TokenSlag`, `StrengDel` og kommentarliste.
4. Implementer lexer med UTF-8, BOM, språkdirektiv, tall, tegn, strenger, interpolasjon,
   kommentarer og feilgjenoppretting.
5. Port feilkatalogen for lexerens koder; test engelsk og norsk.
6. Lag en Varde-testdriver som skriver kanoniske tokens for et innebygd korpus.
7. Legg inn differensialtest mot Rust for alle eksempler og parse-caser.
8. Legg inn fuzz med vilkårlige `String`-innganger og grensetester.

**Gate:** alle 22 eksempler og 182 parse-caser går gjennom lexeren uten krasj; bare
kilder som faktisk er leksikalsk ugyldige gir lexerfeil; tokens er like Rust der
rekkefølgen er spesifisert; alle feil har kode, spenn og norsk/engelsk; fuzzeren krasjer
ikke; en kompilatorenhet som bare lexer er ikke nok til hello-gaten.

### V10.3 – Parser og AST

**Mål:** full AST for spesifikasjonen med feilgjenoppretting.

Arbeid:

1. Fastsett `NodeId`-arenaen og AST-skjemaet for alle deklarasjoner, uttrykk, mønstre
   og typer.
2. Implementer parseren med eksplisitt dybde-/høydegrense og maks 50 feil.
3. Implementer interpolasjonsparsing over `StrengDel.uttrykk`.
4. Port parserfeilene og forslagene.
5. Lag kanonisk AST-dump for differensialtest.
6. Kjør alle parse-caser, eksempler og spesifikasjonssnutter.
7. Fuzz med tokensletting, duplisering og innsetting; test maksimal dybde.

**Gate:** 107 ok-caser parses uten feil; 75 err-caser gir riktig første feil og
posisjon; alle 22 eksempler parses; AST-dumpen er stabil; ingen krasj; parseren er
uavhengig av typesjekk og backend.

### V10.4 – Navn, moduler og typesjekk

Denne delen er stor og deles i tre stoppunkter, men er én milepæl.

**V10.4a – navn og moduler:** deklarasjoner, symboltabeller, modulgraf, importer,
medlemmer, lokale navn og `self`. Gate: alle positive/negative navnecaser, modul- og
duplikattester, ingen falske oppfølgingsfeil.

**V10.4b – kjernetyper:** inferens, generics, Optional/Result, enum/match,
dekningssjekk, protokoller, `extend` og standardbibliotekets signaturer. Gate: alle
320 check-caser og eksemplene; differensial mot Rust.

**V10.4c – capabilities, async og UI:** håndtak i typen, forbud mot fil/nett/kamera
uten håndtak, blokkering i UI, async/await, meldinger og `@tilstand`. Gate:
«fil uten håndtak» feiler; «blokkerende kall i UI» feiler; alle V9-eksemplene som
krever disse reglene avvises eller godtas som Rust.

**Felles gate:** alle 320 check-caser, 22 eksempler, alle negative tester med kode/
linje/kolonne, fuzz uten krasj, ingen `todo!()`/`unimplemented!()` i ferdig kode.

### V10.5 – IR, runtime og WASM-backend

**Mål:** en ekte backend for kjerne-språket som kan kjøre `tests/run` og bygge hello.

Arbeid:

1. Fastsett Varde-IR-skjemaet med blokker, `ValType`, `Repr`, imports, globaler,
   tabell og data.
2. Implementer lavering for tall, tekst, kontroll, funksjoner, structs, enums, lister
   og closures.
3. Implementer runtime-hjelperne med samme layout som `varde-rt`.
4. Implementer WASM-kodingen med seksjoner, LEB128, data, tabell og
   `varde.closures`.
5. Implementer `kompilator`-ABI med `Kompileringsresultat` og status 0/1/2.
6. Kjør `tests/run`, `main`-eksemplene og lekkasjetestene.
7. Kjør hello gjennom V9-ABI-en og `varde-host-mock`; dette er V10.1b-gaten.
8. Legg inn determinismetest: samme kilde gir samme bytes to ganger.

**Gate:** minst hello og de 49 `tests/run`-programmene kjører med riktig utdata og
`varde_live == 0`; ugyldig kilde gir status 1 med diagnostikk; ugyldig inngang gir
status 2; `varde-wasm` validerer; AOT-korpuset er uendret. V10.5 er ikke «hele Varde»;
V10.6 tar app/vis/tjenester/async/protokoller/comptime.

### Etter V10.5

V10.6 fullfører UI, tjenester, async, protokoller og `comptime` og kjører alle 22
eksempler. V10.7 bygger stage2/3 og krever byte-identitet. V10.8 herder med ren
checkout, `just bootstrap`, `just ci`, AOT og dokumentasjon. Ingen av disse er en del av
denne arkitekturrunden.

## 10. Teststrategi for hele pipelinen

### 10.1 Testnivåer

| Nivå | Hva | Hvordan | Hvor |
|---|---|---|---|
| Enhet | Lexer, parser, symboltabell, typer, IR | Varde-testdrivere med innebygd korpus, kompilert av stage0, kjørt på `varde-wasm` | `selfhost/tests/` eller tilsvarende |
| Kontrakt | `kompilator`-ABI, status, buffere | Rust-harness skriver `VARDESRC/1` og leser svar | `crates/varde-cli/tests/` |
| Korpus | Alle eksempler, parse-/check-caser, `tests/run` | Samme input til Rust og Varde, sammenlign resultat | Rust-integrasjon |
| Kjøring | Semantikk, utdata, lekkasjer, UI/tjenester | `varde-host-mock`, `varde-wasm`, `varde-aot` | Rust-integrasjon |
| Negativ | Syntaks, typer, ABI, for stor/ugyldig inngang | Forventet kode, linje, kolonne, status | Rust + Varde |
| Fuzz | Lexer, parser, typer, IR, koding | Deterministisk xorshift, muterte kilde/tokens; ingen krasj; akseptert kode valideres | Rust-harness |
| Differensial | Varde vs. Rust | Kanonisk dump for tokens/AST/typer/feil; ellers kjøringsresultat | Rust |
| Bootstrap | Stage2 == stage3 | Bygg stage1/2/3, hash og byte-sammenlign | `just bootstrap` |
| Regresjon | V9, AOT, hot reload | Eksisterende tester uendret | `just check`, `just ci` |

### 10.2 Testdrivere i Varde

Varde eksporterer i dag ikke vilkårlige funksjoner; bare `main`, app, tjeneste og
kompilator. Derfor kan ikke en Rust-test kalle `lex` direkte i en Varde-modul. Løsningen
skal være en liten, ærlig testdriver:

- en Varde-fil med `fn main()` som inneholder et generert korpus som strengliteraler;
- den kaller de ekte Varde-funksjonene og skriver et kanonisk resultat med `print`;
- stage0 kompilerer driveren, `varde-host-mock` kjører den, og Rust sammenligner
  utdata med forventet resultat;
- for fuzz genererer Rust en driver med en batch input og kompilerer den på nytt.
  Dette er tregt, men bare en testvei; det er ikke kompilatorlogikk i Rust.

Dette er ikke en ny `test`-enhet og ikke et nytt ABI. Hvis testvolumet blir for stort,
kan en senere, eksplisitt godkjent utvidelse gi en egen test-ABI; det er ikke nødvendig
for V10.2–V10.5 og skal ikke innføres uten godkjenning.

### 10.3 Differensial mot Rust

Rust-kompilatoren er referanse, ikke runtime. For hvert stadium:

- **Lexer/parser:** kanonisk dump av tokens/AST med NodeId-rekkefølge og spenn.
  Forskjeller skal enten rettes eller dokumenteres som en bevisst avvik.
- **Typer:** samme akseptert/avvist, samme første feilkode, samme linje/kolonne.
- **Levering:** samme kjøringsresultat, utdata, lekkasje og trap-oppførsel. Byte-for-
  byte er bare et krav der IR-en er identisk; Varde kan kode annerledes enn Rust.
- **Feil:** samme kode og posisjon; norsk/engelsk tekst testes mot katalogen.

En differensialtest som bare sammenligner «begge feiler» er for svak. Den skal
sammenligne kode, posisjon og, der det er relevant, neste nyttige feil.

### 10.4 Fuzz

- Lexer: vilkårlige `String`-er, ugyldige UTF-8-konvolutter, enorme lengder, NUL,
  emoji, kombinerende tegn, uavsluttede strenger/kommentarer.
- Parser: tokensletting, duplisering, innsetting og ombytting; maks 50 feil; spans
  innenfor kilden; ingen krasj.
- Typer: muterte gyldige programmer; acceptert kode skal kunne kodes; avvist kode skal
  ha gyldig kode/posisjon.
- IR/koding: samme mutant gir gyldig modul eller en feil; `varde-wasm` validerer;
  `varde-aot` avviser ikke en modul som tolken godtar.
- Bootstrap: stage2/3 skal være stabile for hele fuzz-korpuset, ikke bare eksemplene.

Alle fuzz-kjøringer har timeout og fast seed. En krasj skal lagre input før den
rapporteres.

### 10.5 Bootstrap- og AOT-tester

- `just bootstrap` fra ren checkout: stage1, stage2, stage3; hasher skrives.
- `stage2.wasm == stage3.wasm` byte for byte.
- Stage2/3 importerer bare `tindr` (og eventuelt bootstrap-vertens eksplisitte
  funksjoner); ingen WASI, ingen Rust-callback.
- Kompilatoren kompilerer hele `selfhost/` og hele `tests/run` + `examples/`.
- Hver kompilering etterlater 0 levende objekter.
- `varde-aot`-spec-korpuset og benchmark-gaten er uendret.
- V9-testene og hot reload-testene er uendret.

## 11. Gjenbruk og ikke-gjenbruk

| Komponent | Kan gjenbrukes som | Kan ikke gjenbrukes som |
|---|---|---|
| `docs/spec.md` | normativ semantikk og grammatikk | kode |
| `crates/varde-syntax/src/ast.rs` | AST-skjema og navn til testdump | Varde-kode |
| `crates/varde-syntax/src/parser.rs` | testcaser og feiloppførsel | parserlogikk |
| `messages.rs` | kode- og tekstkatalog, maler | Rust-tabell i stage2 |
| `varde-types` | typeregler, feilkoder, testkorpus | `Env`/`Checked`-kode |
| `varde-ir` / `varde-wasmgen` | IR/ABI-fasit og differensialorakel | kjøretidskall fra Varde |
| `varde-rt` | layoutkonstanter og kontrakt 0.8 | runtime i stage2 |
| `varde-wasm` | motor, validering, testkjøring | kompilatorlogikk |
| `varde-aot` | AOT-aksept og regresjon | kompilatorlogikk |
| `varde-host-mock` | testvert og UI/tjenestekontroll | kompilatorlogikk |
| `varde-selfhost` | stage0-referanse og V9-ABI | stage1-kompilator |
| `std/` | språkets bibliotek og signaturer | skjult Rust-implementasjon |
| `api/*.vapi` | vertskontrakt | kompilator-ABI |
| `tests/parse`, `tests/check`, `tests/run`, `examples` | akseptansekrav | fasit som kan svekkes |

Den viktigste gjenbruken er testene og spesifikasjonen. Den viktigste ikke-gjenbruken er
Rust-kompilatorlogikken: den kan leses som referanse, men ikke kalles av stage1/2/3.

## 12. Manglende Varde-evner og nødvendige beslutninger

| Mangel | Konsekvens | Løsning i planen |
|---|---|---|
| Kildekonvolutt for flere filer | stage1 kan ikke kompilere `selfhost/` | `VARDESRC/1` i V10.2 |
| Kompilator-ABI uten feil | ugyldig kilde blir tom modul/status 0 | `Kompileringsresultat`, status 1/2 i V10.5/V10.1b |
| Diagnostikkatalog i Varde | norsk/engelsk og koder mangler | port katalogen i V10.2–V10.4 |
| Deterministisk, effektiv symboltabell | `Dictionary` er lineær; hashrekkefølge er forbudt | sortert tabell + binærsøk i V10.4 |
| Modulgraf/namespaces | samme-pakke deler navnerom i dag | modul-ID-er og importgraf i V10.2/V10.4 |
| AST-arena | rekursive Varde-verdier og låneproblem | `NodeId`-arena i V10.3 |
| IR i Varde | ingen `varde_ir`-kall fra Varde | eget IR-skjema i V10.5 |
| Runtime i Varde | Rust-runtime kan ikke kalles | generer runtime i V10.5 |
| `comptime`-evaluator | konstanter og rene uttrykk | V10.4b; ellers utsatt med dokumentert feil |
| `Array.sort`/map | lineær `sortert()` og `Dictionary` | sortert tabell i V10.4; ytelse senere |
| Full UI/async/tjeneste | V10.5 kjerne dekker ikke alt | V10.6, men ABI planlegges nå |
| Test-ABI | ingen vilkårlige eksporter | Varde-testdrivere; ny ABI bare etter godkjenning |
| Pakkegraf | `import` fra annen pakke virker ikke | utenfor V10.2–V10.5; presis feil |
| `@builtin`-semantikk | std er delvis Rust-implementert | stage1 må generere de byggede funksjonene den bruker |
| Ingen fil-/nettilgang i kompilatoren | kan ikke lese kilder selv | alt kommer via `VARDESRC/1` |

## 13. Risiko og tiltak

| Risiko | Sannsynlighet | Virkning | Tiltak |
|---|---|---|---|
| Omfanget av full typesjekk/backend | høy | V10.4/V10.5 stopper | delstoppunkter, testkorpus, ingen «nesten ferdig» |
| Rust- og Varde-semantikk driver fra hverandre | høy | feil programmer godtas/avvises ulikt | differensial på kode, posisjon og kjøring; frys spec |
| Deterministisk rekkefølge brytes | middels | stage2 != stage3 | ingen hash-iterasjon; kanoniske ID-er; to-kjørings-test |
| Lånt AST blir til udefinert eierskap | middels | lekkasjer/feil minne | arena + NodeId, ingen referanser |
| Runtime-layout dupliseres feil | høy | krasj/trap i moduler | `varde-rt`-konstanter som fasit; faste layouttester |
| ABI-konvolutten blir for stor | middels | stage1 kan ikke bygge seg selv | tidlig måling; filgrenser; dokumentert feil |
| Testdrivere blir for trege | middels | CI-tid og fuzz-volum | batchdrevne Varde-tester; stage2/3 bare på korpus |
| Skjult Rust-kall sniker seg inn | lav/middels | falsk selvhosting | importinspeksjon; stage2/3 uten stage0; kodegjennomgang |
| `comptime`/generics gir uendelige løkker | middels | kompilatoren henger | grenser, timeout, test av maksimal dybde |
| AOT støtter ikke en ny opcode | middels | V10.5-moduler kjører bare på tolken | bare eksisterende opkoder; AOT-korpus i gate |
| Feilmeldinger mister norsk/engelsk | middels | kvalitetskrav 5 brytes | katalogtest for hver kode; `complete`-sjekk |
| Stage1 bruker UI/async som stage2 ikke kan | middels | bootstrap stopper | bootstrap-del mengde og import-/kildegate |
| Minnelekasje i kompilatoren | middels | stage2/3 ustabilt | `varde_live == 0` etter hver kompilering |
| «Ferdig» uten reell kjøring | høy | falsk fremdrift | hver gate krever ekte utdata, negative tester og AOT/CI |

## 14. Hva som ikke er bestemt ennå

Disse punktene er bevisst åpne og skal avgjøres med en kort begrunnelse i
`docs/decisions.md` før de implementeres:

1. **Konvoluttformatets detaljer:** `VARDESRC/1` er valgt fordi det er lengdeprefikset,
   UTF-8-vennlig og kan leses uten JSON. Alternativet er en binær pakke; det er ikke
   nødvendig for V10.2.
2. **IR-blokker:** arena med absolutte `BlokkId` er valgt for eierskap og determinisme.
   Et direkte WASM-tre er et alternativ, men vanskeligere å serialisere og teste.
3. **Typeinterning:** sortert nøkkeltabell er valgt for V10.4. En mer effektiv map kan
   komme etter at korrektheten er bevist.
4. **Testdriver:** genererte Varde-`main`-programmer er valgt fordi de ikke krever ny
   ABI. En egen test-ABI er et senere, eksplisitt valg.
5. **Når ABI-utvidelsen implementeres:** `Kompileringsresultat` må finnes før
   V10.1b-gaten, men kan implementeres sammen med V10.5-backenden. Dette endrer ikke
   kravet, bare rekkefølgen.
6. **Optimalisering:** ingen avansert optimalisering i V10.5. Først når stage2 ==
   stage3 og korpuset er grønt, kan V10.6/V10.8 vurdere inlining/folding.

## 15. Godkjenningsgate

Denne analysen er ferdig når følgende er sant:

- den beskriver hele kjeden fra kilde til WASM, ikke en delmengde;
- hvert stadium har input, output, feil, eierskap, avhengigheter og tester;
- den viser hvordan V9-moduler, `tindr`-kontrakten, minnelayouten og AOT kan brukes
  uten en ny runtime;
- den viser hvordan stage1/2/3 kan bygges uten skjult Rust-kompilering;
- den navngir hva Varde mangler og hvordan det løses;
- den svekker ikke D76, hello-gaten eller noen V9-test.

Når dette er godkjent, kan V10.2 starte med SourceMap og lexer. Før godkjenning skal
ingen kompilatorlogikk, ABI-endring eller milepælsakseptanse flyttes.
