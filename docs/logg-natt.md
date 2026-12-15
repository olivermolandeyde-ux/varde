<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Nattlogg (13–14 des 2026)

Oliver sover. Oppdrag: ferdigstill V10 (V10.8), deretter ytelsesarbeid (benchmark mot Rust, del av V11), og fortsett til Oliver våkner. Kort stil: én linje per kjøring eller handling.

## Før denne loggen startet (siden V10.6)
- V10.6 gate grønn (CI 3 t 14 min), rapport, karakterer 4.
- V10.7: bootstrap stage1=stage2=stage3 (964 170 B), rapport, karakterer 5/5/5/4.
- V10.8.0: utdaterte V10-påstander rettet. V10.1 avkrysset i hovedplanen.
- secrets/azure-vm lagt inn (mailserver på VM-en, ikke rør).

## Logg
- 13.12 20:18 UTC: startet ren-kloning `VARDE_TIME_SCALE=4 just ci` i /tmp/clean (commit fd830ab).
- 13.12 23:55 UTC: ren-kloning CI grønn: 122 suiter, 729 bestått, 0 feilet (3 t 37 min). Utdrag: docs/reports/v10-ci-utdata.txt.
- 13.12 23:58 UTC: kjørt just x86-native i ren kloning: 8 bestått.
- 13.12 ~00:00 UTC: startet fersk revisor for hele V10 (docs/reports/v10.md). Venter.
- 14.12 ~00:30 UTC: revisor V10 runde 1: a5 b5 c5 d3 e4, samlet 4; 12 funn rettet (ROADMAP, v10.8-plan, STATE, bench-påstand, utdrag, ikke-gjort). Ber om omkarakter.
- 14.12 ~01:00 UTC: revisor runde 2: a5 b5 c5 d4 e5, samlet 5. V10.8.3 ferdig. Plan for ytelse: docs/milestones/v11-ytelse.md. Taggen v10 settes nå.
- 14.12 ~01:15 UTC: tag v10 satt lokalt (commit 2146a5d); push av tag gir HTTP 403 fra proxyen (gren-push går). Dokumentert; Oliver må pushe taggen. Går videre til ytelse (P0).
- NB: lokal tag v10 og gren v10 har samme navn: bruk refs/heads/v10 ved push.
- kjørt perf_x86 (x86-64 release): hash 8.2x / memory 3.8x (LLVM folder LCG, villedende), recursion 2.7x, hash_xs 1.68x, memory_xs 1.66x. Rigg: support/kernels.rs, perf_x86.rs, just perf.
- x86_64.rs: immediates, shift-imm, fused cmp+jcc, two-address ALU, bounds trap out of line, lea-address. hash_xs 1.68→1.01, memory_xs 1.66→1.09, recursion 2.7→3.4 (undersøkes). emu.rs lært imul-imm/xor-imm; x86.rs byte-test oppdatert (imm i stedet for mov).
- x86: direct pass_args, single-result call/return, jmp-next elimination, cmp+jcc across moves, stack trap out-of-line. recursion 3.4→1.74, memory_xs 1.03, hash_xs 1.01. cargo test -p varde-aot grønn, clippy ren.
- opt.rs: inline små løv, const/copy-prop, thread, merge, layout. just perf: fib 3.3x, collatz 6.8x, primes 9.7x, mandelbrot 4.1x (Varde-programmer vs Rust). Neste: se IR/asm for collatz/primes.
- opt: in-body overflow recognition (add/sub/mul), regalloc gives no home to undefined numbers (fib 3.4x→2.6x)
- opt: eqz-of-compare inversion, rem==0 as mask, dead const divisions, flag fusion; regalloc: loop-weighted spills, copy hints, xmm6-13 homes for floats (mandelbrot 4.2x→1.6x, collatz 3.1x→1.8x)
- rc.rs: retain/release pairs without a call between them cancel (helpers found by simulation); benchmarks bintrees, nbody, spectral added (nbody 45x→10x)
- cse.rs: common subexpressions/loads/known branch tests along single-predecessor chains (nbody 11x→7.7x); fixed own bug: 'not zero' is not 1 (caught by emu test + new opt test)
- opt: functions shrunk before inlining, trap blocks not counted, multiply guard branches → one overflow test (spectral 5.3x→2.9x); cse: equal constants share a key
- docs: perf-baseline.md, D142, v11-ytelse, STATE, journal oppdatert; just perf kjører også perf_varde
- 02:08 kjørt tests/perf/{dict,dispatch,strings}.varde + perf_varde.rs: dispatch 1,6x, dict ~670x, strings ~340x (datastrukturer, P3)
- 02:10 rt_str_append (Rust+Varde) + concat_into bruker den; tester kjøres
- 02:26 strings 340x -> 1,6x med str_append; tests/run/string_append + rt_varde 38 funksjoner
- 02:44 D143 skrevet, bootstrap kjører i bakgrunnen
- 03:02 kjørt just bootstrap: stage2==stage3 963 858 B, 0 forskjeller (D143 trygt); strings 1,6x; dict ~650x gjenstår (P3)
- 03:03 forsøk: typet minne i cse gir nbody 6,7x->4,7x; rullet tilbake (usant for generell WASM), notert i rapporten
- 03:04 forsøk: bounds-sjekk-eliminering innen blokk: ingen målbar effekt, forkastet
- 03:05 STATE/journal oppdatert (D143, forkastede forsøk)
- 03:12 D144: memory.copy/fill via rep movsb/stosb + memmove-feil funnet (overlapp, dst>src) og testet emu+native; primes uendret (sidefeil/8 B Bool)
- 03:13 aarch64 memory.copy: samme overlappfeil rettet (bakoverløkke); disassemblert, ikke kjørt
- 06:20 D145: hash-indeks for Int/String-ordbok (rt_dict_*, WEAK-ordet), dict 650x -> 5x; Rust+Varde likt (rt_varde 45 funksjoner)
- 07:34 D145 verifisert: workspace-tester grønne, just bootstrap ok (82 moduler, 0 forskjeller). Neste: nbody
- 08:40 D146: typet minne i cse (valgfritt, lower_x86_64_typed) + to-adresse flyttall + direkte float load/store: nbody 6,7x -> 4,1x; tester planta/fanget
- 11:10 D147: resultat overtar første operands register (pinned reservasjon; først feil, fanget av emu-korpus dict_index), mul-overflow via OF, x/2 uten sar: collatz 1,85x, spectral 2,8x
- 13:00 P4: uavhengig revisor ga 4/4/3/4, samlet 4; mutanter uten fangst (overflow-arm, load_width, flyttall-swap) dekket med tester, døde grener fjernet, dokumenter rettet; milepælen er apen
- 18:00 D148 dict (8,0 -> 2,6 ms), D149 grensesjekker (nbody 3,1x), D150 deling med konstant (dispatch 1,1x): speilet i Varde, planta feil fanget
- 22:30 D151: kompakte Bool-tabeller (DROP -2) + ulest innlasting fjernet i typet modus: primes 40 -> 23 ms (2,8x); workspace 109 binærer ok, bootstrap 977 496 byte x3, 0 forskjeller
- 15:00 D152: last i resultatreg., register-deling løkkevariabler/blokkparametere, hopp over videresendingsblokker, felles grensesjekk; instruksjoner primes -20 %, collatz -19 %, nbody -10 %; workspace 109 ok, x86-native ok
- 17:30 revisor runde 2: 4/4/3/4/4. D153: feil i lookahead rettet, seks tester, inline_self (fib 1,5x), just perf-count
- D155 (V11.1): Float(String) riktig avrundet (hurtigsti + eksakt storttall), overløp gir nil; feil i coalesce_locals rettet; speilet i Varde; workspace grønt, bootstrap kjøres
- D156 (V11.2): UInt64(String) hele området, Float fra 2^63 til UInt64; speilet i Varde; planta feil fanget
- D157 (V11.3): Float32 kortest mulig (1-9 sifre, prøver nærmeste og nabo), -0.0 med fortegn; speilet i Varde; planta feil fanget
- D158 (V11.4): == på tupler og tabeller (Equatable for [T], T?, tupler; eq_fn for tabeller); speilet i Varde; planta feil fanget
- D159 (V11.5): store()/små() med Unicode-løp (Latin-1, Latin utvidet A, gresk, kyrillisk); speilet i Varde; planta feil fanget
- D160 (V11.6): hash-indeks for alle Hashable-nøkler (hash_fn per type, rt_dict_find_gen), sortert() som flettesortering i kjøretiden; speilet i Varde; planta feil fanget
- ORDRE (Oliver, natt): jobb selv til VOKNET; V11.7-V11.13, så ytelsesleksen; minimal chat; full rapport ved VOKNET (se STATE.md øverst)
- D161 (V11.7): mut fn på protokollverdi (dispatcher gir ny boks) og a?.m() med mut fn; void-kall via ?. rettet; speilet i Varde; planta feil fanget
- D162 (V11.8): Sequence<Element> sjekkes for krav og `for` virker over brukertyper og typeparametre; speilet i Varde; planta feil fanget
- D163 (V11.9): lekkasje på feilveien når try dekker hele kallet rettet (try_depth); speilet i Varde; planta feil fanget
- D164 (V11.10): oppgaver ingen refererer til avbrytes ved neste await (Avbrutt, defer kjører); speilet i Varde; planta feil fanget
- D165 (V11.11): kompilator-ABI-en gir full rapport (kildelinje, markør, forslag), engelsk og norsk; alle feilfiler lik Rust
- D166 (V11.12): språkversjon i #-direktivet (#versjon 11, E0015 for ukjent); speilet i Varde
- D167 (V11.13): comptime kjøres ved kompilering av en IR-tolk (Rust og Varde); E0310-E0315; planta feil fanget
- D168 (V11.13): task_drop tar vare på err (lekkasje ved avbrutt oppgave som holder en annen oppgave); grensetester for comptime; varde fmt beholder versjon
- D169 (V11): t += try f() frigjorde verdien to ganger, rettet (take_copies); D170: typeargumenter i protokollgrenser sammenlignes; grensetester; spec-eksempler typesjekkes
- D171 (V11): tre lekkasjer/haugskade på feilveien rettet (null-nyttelast i alloc, mut-metode på klassefelt, dict-nøkkel som kaster); flere tester
- 10:58 Dokumentasjonsrettelser etter smal vurdering (spec, guider, journal, STATE, tester for Float-tekst, comptime-streng og Avbrutt i catch).
- 11:51 Tredje dokumentasjonsvurdering ga 4 (README, guider, tagger); rettet, test for guideeksempler lagt til.
- 12:40 V12.8 debugger (varde debug) ferdig med tester; neste V12.9 DAP.
- 13:30 V12.9 DAP (varde dap) ferdig med tester; neste V12.10 VS Code-utvidelse.
- 14:20 V12.10 VS Code-utvidelse og V12.11 mapper/--json ferdig; neste: full kjøring, så V12-rapport med vurdering.
- 16:10 V12 vurdert (5/5/5/3/4/6, dokumentasjon 4 i runde 2), dokumentasjon rettet; neste: ytelsesleksen.
- 18:00 V13.1-V13.7 (pakkebehandler) ferdig i koden; neste: full kjøring, V13.8 dokumentasjon og vurdering.
- 20:30 V13 vurdering 1 (5/4/4/2/4/4) rettet: stinavn, symlenker, sti-avhengigheter, norske meldinger, tree skriver ikke lås; neste: full kjøring, vurdering 2.
