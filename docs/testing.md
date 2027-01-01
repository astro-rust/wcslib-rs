# Testing

Two things are tested: the wrapper, by this repository, and WCSLIB itself, whose
defects turned up on the way.

## How the crate is tested

| Test | What it compares with | Where | In CI |
| --- | --- | --- | --- |
| WCSLIB's own test programs, ported to the safe API | The expected output and tolerances in `wcslib-src/wcslib/C/test` | `tests/*.rs` | Linux, macOS, Windows |
| Combinations of features | Values computed in the test from the definitions in the FITS WCS papers, without WCSLIB | `tests/combinations.rs` | Linux, macOS, Windows |
| Examples in the documentation and the README | Assertions | `src/*.rs`, `README.md` | Linux, macOS, Windows |
| Astropy 8.0.3 | The same operation in `astropy.wcs`. Astropy also calls WCSLIB, so this checks the wrapper and not the mathematics. [Details](../tests/astropy/README.md) | `tests/astropy*` | Linux |
| Sanitizers | All tests and examples, with WCSLIB and the shim under AddressSanitizer and UndefinedBehaviorSanitizer, and a check for leaks | `scripts/test-sanitizers.sh` | Linux |
| Browser build | The tests in Node, without two that need threads, and an example | `scripts/check-browser.sh` | Linux, Emscripten |
| Declarations | The Rust declarations of C functions and their C prototypes | `scripts/check-shim.py` | Linux |
| Packages | A new program that uses the archives for crates.io, offline | `scripts/check-package.py` | Linux |

The commands are in [AGENTS.md](../AGENTS.md#commands). A tolerance is chosen
before the first comparison and not loosened to pass.

The sanitizers do not instrument the Rust code. They see its calls, because memory
errors and leaks show up in the C functions and in the shared allocator.

## How WCSLIB was tested

The source of all numbers below is the section "How the fixes were checked" of
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md).
Short commit ids belong to the branch [`fixes`](wcslib-fixes.md). None of these
checks proves that WCSLIB is free of defects.

### One program for each fix

| Check at `264d898bf` | Result |
| --- | --- |
| Changes to the library | 178 |
| Of these, with a small standalone program that fails before the change and passes after it | 174 |
| WCSLIB's own C and Fortran tests | pass, with corrected values in the expected output of some |
| Astropy's WCS tests, built with the branch | 692 of 699 pass. With WCSLIB 8.10 all do. `FIXES.md` explains the seven |

### Comparison of 8.10 with the branch

A fix for one header can break another. So one program read about 242,000 FITS
headers with WCSLIB 8.10 and with the branch. It sets up each WCS, transforms
pixels to the world and back, and writes the header again. Each header whose
result differs was attributed to the commit that causes it.

| Headers | Number, about |
| --- | ---: |
| Collected from files, tests and documents | a few hundred |
| Written for this test | 1,600 |
| Generated variants that are valid | 190,000 |
| Generated variants that are damaged | 50,000 |

| Compared | Headers | Result |
| --- | ---: | --- |
| 8.10 and `ec5ce0322` | 242,048 | No header that 8.10 handles crashes or times out on the branch |
| `264d898bf` and the next set of fixes | 242,053 | 25,827 differ, all accounted for. For 24,008 of them only the list of rejected cards changes |

### A second implementation

A difference does not say which result is right. Some results could be checked with
another program. For the rest, the transformation was computed again by a separate
evaluation. It was written from the FITS WCS papers I to III and the descriptions
of the distortions, and shares no code with WCSLIB. It covers 24 projections,
`-TAB`, `-LOG`, SIP, TPV, TNX, ZPX, Polynomial and DSS.

| Changed headers without another reference, at `ec5ce0322` | Number |
| --- | ---: |
| All | 7,079 |
| The branch agrees with the evaluation | 6,678 |
| It disagrees, from five causes that 8.10 has as well. Two are fixed since, in `577da99f0` and `23830249a` | 70 |
| Unusual or damaged input, where either result is defensible | 326 |
| Open | 5 |

No position that 8.10 had right was found wrong on the branch.

### Fuzzing

A fuzzer calls a function again and again with input that it changes at random. It
keeps the inputs that reach new code. There is no expected result: the run stops
when a sanitizer sees a memory error or undefined behavior. This suits parsers,
because a header can contain anything.

`make fuzz` on the branch does this for WCSLIB. It uses libFuzzer, and passes each
header to `fitshdr()`, `wcspih()` and `wcsbth()`. What they return goes through
`wcsfix()`, `wcsset()`, the transformations and `wcshdo()`.

```sh
git clone --branch fixes https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
./configure --disable-fortran --disable-flex --without-pgplot --without-cfitsio
make -C C FUZZCC=clang FUZZTIME=600 fuzz
```

`FUZZCC` must be a Clang with libFuzzer. Apple's has none, so on macOS use another,
such as `/opt/homebrew/opt/llvm/bin/clang`. The run starts with WCSLIB's test
headers, and you can add others to `C/fuzz_corpus`. An input that stops the run is
saved there as `crash-*`. To repeat it, in the directory `C`:
`./fuzzhdr fuzz_corpus/crash-...`.

| Run on macOS | Started from | Time | Result |
| --- | --- | ---: | --- |
| WCSLIB 8.10, with 8-bit scanners so that it reads any byte | WCSLIB's test headers | 5 minutes | 543 stops, at 25 different source lines |
| `264d898bf` | The same, and headers of the standalone programs | 10 minutes | No stop in about 198,000 inputs |

One defect can stop at several lines. The runs differ in time and in the headers
they start from, so they do not measure a rate.

### What you can repeat

| Check | From public files |
| --- | --- |
| WCSLIB's tests, Astropy's tests, `make fuzz` | Yes |
| Standalone programs, header comparison, second implementation | Not yet. The programs and headers are not in the branch |
