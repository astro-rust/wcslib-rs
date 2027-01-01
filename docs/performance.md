# Performance

One command builds the same work twice, with this crate and with direct calls of
WCSLIB in C, and runs both programs in turn:

```sh
uv run python scripts/benchmark.py
```

The benchmark needs Linux or macOS and a C compiler. [uv](https://docs.astral.sh/uv/)
selects Python 3.15 for this project. The script itself uses only the standard
library of Python 3.12 or later.

Both programs link the same build of the bundled WCSLIB. Before timing, the
command checks all rows of every transform in [Rust](../examples/throughput.rs) and
[C](../benchmarks/direct.c). All rows must be valid and finite. The Rust
methods must agree exactly and match C within 1e-6 in the unit of each axis.
Run `uv run python scripts/benchmark.py --check` for this comparison alone.

## What is measured

| Name | Work |
| --- | --- |
| `tan` | Image with a `TAN` projection, [`tan.hdr`](../examples/tan.hdr), with `CelestialWcs` |
| `cube` | Cube with SIP distortion and an optical velocity that is linear in frequency, [`cube.hdr`](../examples/cube.hdr), with `Wcs` |
| `header` | Read the cards and set up the WCS, once |
| `forward` | Pixel to world |
| `inverse` | World to pixel. With SIP, WCSLIB solves this by iteration |

| Column | Call |
| --- | --- |
| C | `wcsp2s` or `wcss2p` for all rows at once, with arrays that are allocated before |
| One point | `pixel_to_world_one`, `world_to_pixel_one` |
| Slices | `pixel_to_world_into`, `world_to_pixel_into`, with slices that are allocated before |
| New result | `pixel_to_world`, `world_to_pixel`, which allocate their result. For `header`, `from_header_cards` |

Times are per row, or per header. The command reports the shortest of ten runs of about a
million rows (4000 headers), and the ratio to C in parentheses. The tables have the median of
each cell in five such measurements. The spread is between the smallest and the largest of the five.

## Results

1 January 2027, commit `9609080`, one thread, with the release profile of Cargo and Rust 1.101.0.

Apple M5 Pro, macOS 27.3.1, Apple Clang 21.0.0. No other program was busy:

| Image | Work | Rows | C | One point | Slices | New result |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| tan | header | 1 | 12378 ns |  |  | 14488 ns (1.16) |
| cube | header | 1 | 24812 ns |  |  | 29602 ns (1.18) |
| tan | forward | 1 | 52 ns | 56 ns (1.09) | 62 ns (1.20) | 83 ns (1.60) |
| tan | inverse | 1 | 57 ns | 60 ns (1.05) | 64 ns (1.11) | 88 ns (1.53) |
| tan | forward | 10 | 32 ns |  | 36 ns (1.10) | 39 ns (1.19) |
| tan | inverse | 10 | 36 ns |  | 39 ns (1.08) | 42 ns (1.15) |
| tan | forward | 1000 | 31 ns |  | 33 ns (1.08) | 34 ns (1.10) |
| tan | inverse | 1000 | 34 ns |  | 36 ns (1.05) | 36 ns (1.07) |
| tan | forward | 100000 | 32 ns |  | 34 ns (1.06) | 34 ns (1.07) |
| tan | inverse | 100000 | 35 ns |  | 37 ns (1.06) | 38 ns (1.06) |
| cube | forward | 1 | 108 ns | 105 ns (0.98) | 109 ns (1.01) | 136 ns (1.27) |
| cube | inverse | 1 | 348 ns | 302 ns (0.86) | 306 ns (0.86) | 330 ns (0.93) |
| cube | forward | 10 | 73 ns |  | 78 ns (1.06) | 85 ns (1.16) |
| cube | inverse | 10 | 316 ns |  | 268 ns (0.83) | 302 ns (0.95) |
| cube | forward | 1000 | 68 ns |  | 72 ns (1.05) | 72 ns (1.05) |
| cube | inverse | 1000 | 325 ns |  | 266 ns (0.80) | 266 ns (0.79) |
| cube | forward | 100000 | 70 ns |  | 71 ns (1.04) | 72 ns (1.04) |
| cube | inverse | 100000 | 298 ns |  | 242 ns (0.79) | 243 ns (0.79) |

Spread: for the inverse of the cube up to 32% in the times and 0.42 in the ratios, for all other
rows up to 10% and 0.08.

Intel Core i5-14600K, Linux 7.3.11, GCC 16.2.1. No other program was busy:

| Image | Work | Rows | C | One point | Slices | New result |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| tan | header | 1 | 13963 ns |  |  | 16027 ns (1.15) |
| cube | header | 1 | 29434 ns |  |  | 34108 ns (1.16) |
| tan | forward | 1 | 82 ns | 84 ns (1.02) | 89 ns (1.08) | 101 ns (1.23) |
| tan | inverse | 1 | 94 ns | 99 ns (1.06) | 103 ns (1.10) | 116 ns (1.24) |
| tan | forward | 10 | 61 ns |  | 68 ns (1.10) | 68 ns (1.12) |
| tan | inverse | 10 | 76 ns |  | 80 ns (1.06) | 83 ns (1.09) |
| tan | forward | 1000 | 64 ns |  | 68 ns (1.07) | 68 ns (1.08) |
| tan | inverse | 1000 | 73 ns |  | 77 ns (1.05) | 77 ns (1.06) |
| tan | forward | 100000 | 63 ns |  | 66 ns (1.04) | 66 ns (1.06) |
| tan | inverse | 100000 | 74 ns |  | 77 ns (1.04) | 77 ns (1.05) |
| cube | forward | 1 | 115 ns | 131 ns (1.14) | 146 ns (1.27) | 165 ns (1.44) |
| cube | inverse | 1 | 234 ns | 253 ns (1.08) | 268 ns (1.14) | 286 ns (1.22) |
| cube | forward | 10 | 92 ns |  | 106 ns (1.14) | 109 ns (1.17) |
| cube | inverse | 10 | 213 ns |  | 226 ns (1.06) | 231 ns (1.08) |
| cube | forward | 1000 | 88 ns |  | 96 ns (1.09) | 97 ns (1.10) |
| cube | inverse | 1000 | 216 ns |  | 225 ns (1.04) | 225 ns (1.04) |
| cube | forward | 100000 | 86 ns |  | 94 ns (1.08) | 95 ns (1.10) |
| cube | inverse | 100000 | 204 ns |  | 211 ns (1.03) | 211 ns (1.04) |

Spread: up to 2% in the times and 0.01 in the ratios.

In the tables above, the wrapper took at most 27% longer than C for one point or with slices of
the caller, and for 1000 rows or more at most 10% longer, also with a new result.
The extra work is the check of each row for values that are not finite, the pixel origin,
and the status of each row. A new result for a single row costs up to 60% more, because of
its allocations.

## What the numbers do not say

- The Mac does not show whether the wrapper or C is faster for the inverse of the cube, although
  nothing else was running. The ratio for slices and 100000 rows was 0.74 to 0.86 in four
  measurements and 1.14 in the fifth, and the time of C between 244 and 321 ns. The cause is not
  known. On Linux the wrapper is slower in all five. The ratio below 1 for one point of the cube
  forward is within the spread: no difference.
- All coordinates are valid. Rows that WCSLIB rejects are not measured.
- Other projections, lookup tables and other distortions have other times in WCSLIB. The cost of
  the wrapper is per row and call, so its share is smaller where WCSLIB has more work.
- Nothing is compared with other WCS libraries.
