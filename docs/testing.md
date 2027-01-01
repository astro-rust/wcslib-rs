# Testing

## The crate

| Test | Compares with | Where | CI |
| --- | --- | --- | --- |
| WCSLIB's test programs, ported | Their expected output | `tests/*.rs` | Linux, macOS, Windows |
| Combinations of features | Values from the definitions in the WCS papers | `tests/combinations.rs` | Linux, macOS, Windows |
| Examples in the documentation | Assertions | `src/`, `README.md`, `docs/usage.md` | Linux, macOS, Windows |
| Astropy | `astropy.wcs`. It also calls WCSLIB, so this tests the wrapper, not the mathematics | [`tests/astropy*`](../tests/astropy/README.md) | Linux |
| Sanitizers | Nothing: they stop at memory errors, leaks and undefined behavior in the C code | `scripts/test-sanitizers.sh` | Linux |
| WebAssembly | The same tests in Node, without two that need threads | `scripts/check-browser.sh` | Linux |

[Commands](../AGENTS.md#commands)

## WCSLIB itself

The tests of the wrapper found defects in WCSLIB 8.10, so WCSLIB was tested too.
None of this proves that it is free of defects. All numbers come from "How the
fixes were checked" in
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md).
Commit ids are those of the [`fixes` branch](wcslib-fixes.md).

### Does each fix work?

| At `264d898bf` | Result |
| --- | --- |
| Changes with a small program that fails before and passes after | 174 of 178 |
| WCSLIB's own C and Fortran tests | pass, some with corrected expected values |
| Astropy's WCS tests | 692 of 699 pass, with 8.10 all. `FIXES.md` explains the seven |

### Did a fix break something else?

One program ran about 242,000 headers through two versions: read, transform pixels
both ways, write. Each difference was attributed to the commit that causes it.

| Headers | About |
| --- | ---: |
| Collected from files, tests and documents | a few hundred |
| Written for this test | 1,600 |
| Generated, valid | 190,000 |
| Generated, damaged | 50,000 |

| Versions | Headers | Result |
| --- | ---: | --- |
| 8.10 and `ec5ce0322` | 242,048 | No header that 8.10 handles crashes or times out on the branch |
| `264d898bf` and the next set of fixes | 242,053 | 25,827 differ, all accounted for. In 24,008 only the list of rejected cards |

### Which result is right?

Where no other reference existed, a second implementation decided. It was written
from WCS Papers I to III and the distortion conventions, without code of WCSLIB. It
has 24 projections, `-TAB`, `-LOG`, SIP, TPV, TNX, ZPX, Polynomial and DSS.

| Changed headers at `ec5ce0322` | Number |
| --- | ---: |
| Checked | 7,079 |
| Agree with the branch | 6,678 |
| Disagree, from five causes that 8.10 has too. Two are fixed since, in `577da99f0` and `23830249a` | 70 |
| Unusual or damaged, either result is defensible | 326 |
| Open | 5 |

No position that 8.10 had right was found wrong on the branch.

### Fuzzing

A fuzzer changes headers at random and keeps those that reach new code. It stops
when a sanitizer sees a memory error. That suits a parser, which can meet anything.

```mermaid
flowchart LR
    seeds["Test headers"] --> change["Random change"] --> parse["fitshdr, wcspih, wcsbth"]
    parse --> use["wcsfix, wcsset,<br/>transform, wcshdo"] --> check{"Memory error?"}
    check -- "no" --> change
    check -- "yes" --> save["Save the header, stop"]
```

```sh
git clone --branch fixes https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
./configure --disable-fortran --disable-flex --without-pgplot --without-cfitsio
make -C C FUZZCC=clang FUZZTIME=600 fuzz
```

`FUZZCC` needs libFuzzer. Apple's Clang has none: use
`/opt/homebrew/opt/llvm/bin/clang` from Homebrew.

| Run on macOS | Started from | Time | Result |
| --- | --- | ---: | --- |
| 8.10, with 8-bit scanners so that it reads any byte | WCSLIB's test headers | 5 min | 543 stops at 25 source lines |
| `264d898bf` | These and more headers | 10 min | About 198,000 inputs, no stop |

You can repeat the fuzzing and the tests of WCSLIB and Astropy. The programs and
headers of the other checks are not in the branch.
