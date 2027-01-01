# Testing

## The crate

| Test | Compares with | Where | CI |
| --- | --- | --- | --- |
| WCSLIB's test programs, ported | Their expected output | `tests/*.rs` | Linux, macOS, Windows |
| Combinations of features | Values from the definitions in the WCS papers | `tests/combinations.rs` | Linux, macOS, Windows |
| Examples in the documentation | Assertions | `src/`, `README.md`, `docs/usage.md` | Linux, macOS, Windows |
| [Validation](validation.md) | A Python program written from the WCS papers, without code of WCSLIB | `validation/` | Linux |
| Astropy | `astropy.wcs`. It also calls WCSLIB, so this tests the wrapper, not the mathematics | [`tests/astropy*`](../tests/astropy/README.md) | Linux |
| Sanitizers | Nothing: they stop at memory errors, leaks and undefined behavior in the C code | `scripts/test-sanitizers.sh` | Linux |
| System library | The same tests with an installed WCSLIB that has the fixes | `.github/workflows/ci.yml` | Linux |
| WebAssembly | The same tests in Node, without two that need threads | `scripts/check-browser.sh` | Linux |

[Commands](../AGENTS.md#commands)

## Coverage

Measured at commit `38e986a` with the bundled WCSLIB.

| Code | Lines | Functions |
| --- | ---: | ---: |
| Rust | 6106 of 6245 (98%) | 1058 of 1078 (98%) |
| C shim | 1513 of 1625 (93%) | 259 of 259 (100%) |
| WCSLIB | 24129 of 31444 (77%) | 398 of 553 (72%) |

The examples in the documentation are not counted. Most of what is missing in the
first two are failed allocations and errors that an earlier check prevents. The part of
WCSLIB is a fact, not a goal. This command prints the table by file, and with `--html`
a report by line ([what it needs](../CONTRIBUTING.md#tests-and-speed)):

```sh
CC=clang python3 scripts/coverage.py
```

## WCSLIB itself

The crate bundles [WCSLIB 8.10 with fixes](wcslib-fixes.md). See the checks in
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/3c8207416193bf4f6ab159b4aafe0b6474c7f5c5/FIXES.md#how-the-fixes-were-checked).
These results come from several commits on the `fixes` branch.

| Test | Result |
| --- | --- |
| Checks for individual changes | At `9e2b5a672`, 182 of 187 changes had a small program that failed before the change and passed after it. Each of the next eight changes through `fd87161da` has a separate check |
| WCSLIB's own C and Fortran tests | Passed at `9e2b5a672`, some with corrected expected values |
| Astropy's WCS tests | At `ec5ce0322`, 692 of 699 passed and 71 more were skipped. `FIXES.md` explains the seven failures |
| [Comparison with the release](#comparison-with-the-release) | Each difference in the sample was traced to the commits that caused it |
| [A second implementation](#a-second-implementation) | At `ec5ce0322`, the checks below confirmed results for 6,678 of 7,079 headers. |
| [Fuzzing](#fuzzing) | One 10-minute run at `264d898bf` completed without an error |

### Comparison with the release

One program compared about 242,000 FITS headers, valid and damaged, on WCSLIB
8.10 and the branch. It also compared commits on the branch. Between `264d898bf`
and `024f87013`, 25,827 of 242,053 headers gave different results. For 24,008 of
them only the list of rejected cards changed.

### A second implementation

A difference does not say which result is right. For 7,079 headers with a changed
result there was no other reference. They were compared with the FITS standard, with
an equal header in a simpler form, and with a separate program, which was written from
the WCS papers and the distortion conventions without code of WCSLIB. That program
confirmed all sampled positions for 5,039 headers. The other agreements relied on
the simpler header, the return status or the contents of a WCSLIB struct.
Five headers were undecided at `ec5ce0322`. At `024f87013` the rest frequency
agreed with the reference, leaving four undecided.

### Fuzzing

A fuzzer changes headers at random and keeps those that reach new code. It stops when
a sanitizer sees a memory error or undefined behavior. That suits a parser, which can
meet anything.

```mermaid
flowchart LR
    seeds["Test headers"] --> change["Random change"] --> parse["fitshdr, wcspih, wcsbth"]
    parse --> use["wcsfix, wcsset,<br/>transform, wcshdo"] --> check{"Error?"}
    check -- "no" --> change
    check -- "yes" --> save["Save the header, stop"]
```

```sh
git clone --branch fixes https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
touch configure  # Otherwise make may run it again, without these options
./configure --disable-fortran --disable-flex --without-pgplot --without-cfitsio
make -C C FUZZCC=clang FUZZTIME=600 fuzz
```

`FUZZCC` needs libFuzzer. Apple's Clang has none: use
`/opt/homebrew/opt/llvm/bin/clang` from Homebrew.
