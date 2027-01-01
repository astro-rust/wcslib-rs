# Performance

One command builds the same work twice, with this crate and with direct calls of
WCSLIB in C, and runs both programs in turn:

```sh
python3 scripts/benchmark.py
```

It needs Linux or macOS, a C compiler and Python 3.12 or later. Both programs link
the same compiled WCSLIB, the bundled one. The command stops if their results
differ. The programs are [`examples/throughput.rs`](../examples/throughput.rs) and
[`benchmarks/direct.c`](../benchmarks/direct.c).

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

Times are per row, or per header. Each is the shortest of ten runs of about a million
rows (4000 headers). The ratio to C is in parentheses.

## Results

January 2027, one thread, with the release profile of Cargo and Rust 1.101. Other programs
were running on both machines.

Apple M5 Pro, macOS, Apple Clang 21:

| Image | Work | Rows | C | One point | Slices | New result |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| tan | header | 1 | 13886 ns |  |  | 15558 ns (1.12) |
| cube | header | 1 | 26665 ns |  |  | 31298 ns (1.17) |
| tan | forward | 1 | 54 ns | 58 ns (1.07) | 64 ns (1.18) | 85 ns (1.57) |
| tan | inverse | 1 | 60 ns | 63 ns (1.06) | 71 ns (1.19) | 98 ns (1.64) |
| tan | forward | 10 | 35 ns |  | 39 ns (1.11) | 43 ns (1.22) |
| tan | inverse | 10 | 37 ns |  | 42 ns (1.13) | 45 ns (1.20) |
| tan | forward | 1000 | 34 ns |  | 36 ns (1.06) | 36 ns (1.08) |
| tan | inverse | 1000 | 36 ns |  | 39 ns (1.07) | 40 ns (1.09) |
| tan | forward | 100000 | 35 ns |  | 36 ns (1.04) | 39 ns (1.12) |
| tan | inverse | 100000 | 38 ns |  | 41 ns (1.08) | 41 ns (1.07) |
| cube | forward | 1 | 113 ns | 122 ns (1.08) | 130 ns (1.16) | 160 ns (1.42) |
| cube | inverse | 1 | 372 ns | 350 ns (0.94) | 357 ns (0.96) | 388 ns (1.04) |
| cube | forward | 10 | 73 ns |  | 79 ns (1.08) | 90 ns (1.23) |
| cube | inverse | 10 | 334 ns |  | 316 ns (0.95) | 353 ns (1.06) |
| cube | forward | 1000 | 71 ns |  | 78 ns (1.09) | 78 ns (1.10) |
| cube | inverse | 1000 | 347 ns |  | 312 ns (0.90) | 320 ns (0.92) |
| cube | forward | 100000 | 73 ns |  | 76 ns (1.04) | 79 ns (1.07) |
| cube | inverse | 100000 | 318 ns |  | 292 ns (0.92) | 294 ns (0.92) |

Intel Core i5-14600K, Linux, GCC 16.2:

| Image | Work | Rows | C | One point | Slices | New result |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| tan | header | 1 | 14083 ns |  |  | 16160 ns (1.15) |
| cube | header | 1 | 29986 ns |  |  | 34497 ns (1.15) |
| tan | forward | 1 | 81 ns | 83 ns (1.03) | 88 ns (1.09) | 102 ns (1.27) |
| tan | inverse | 1 | 94 ns | 100 ns (1.06) | 104 ns (1.11) | 120 ns (1.28) |
| tan | forward | 10 | 62 ns |  | 67 ns (1.09) | 70 ns (1.13) |
| tan | inverse | 10 | 76 ns |  | 80 ns (1.06) | 83 ns (1.09) |
| tan | forward | 1000 | 64 ns |  | 67 ns (1.06) | 68 ns (1.06) |
| tan | inverse | 1000 | 73 ns |  | 76 ns (1.05) | 77 ns (1.06) |
| tan | forward | 100000 | 63 ns |  | 65 ns (1.03) | 66 ns (1.04) |
| tan | inverse | 100000 | 74 ns |  | 77 ns (1.04) | 77 ns (1.05) |
| cube | forward | 1 | 120 ns | 134 ns (1.12) | 146 ns (1.22) | 160 ns (1.33) |
| cube | inverse | 1 | 235 ns | 256 ns (1.09) | 272 ns (1.16) | 293 ns (1.25) |
| cube | forward | 10 | 93 ns |  | 107 ns (1.15) | 109 ns (1.17) |
| cube | inverse | 10 | 214 ns |  | 227 ns (1.06) | 232 ns (1.08) |
| cube | forward | 1000 | 86 ns |  | 95 ns (1.10) | 96 ns (1.10) |
| cube | inverse | 1000 | 217 ns |  | 224 ns (1.03) | 225 ns (1.04) |
| cube | forward | 100000 | 87 ns |  | 92 ns (1.07) | 93 ns (1.07) |
| cube | inverse | 100000 | 204 ns |  | 210 ns (1.03) | 212 ns (1.04) |

In the tables above, the wrapper took at most 22% longer than C for one point or with slices of
the caller, and with slices at most 10% longer for 1000 rows or more (a new result: at most 12%). The extra work is the check of each row
for values that are not finite, the pixel origin, and the status of each row. A new result for
a single row costs up to 64% more, because of its allocations.

## What the numbers do not say

- On the Mac, the shortest times of the inverse of the cube varied by up to 27% between five
  measurements with the same programs, for C too (277 to 352 ns for 1000 rows), and the ratio
  for slices went from 0.90 to 1.08. Ratios on the Mac that differ by less than about 0.1, and
  all of them for the inverse of the cube, show no difference. On Linux two more measurements
  gave the same ratios within 0.04.
- All coordinates are valid. Rows that WCSLIB rejects are not measured.
- Other projections, lookup tables and other distortions have other times in WCSLIB. The cost of
  the wrapper is per row and call, so its share is smaller where WCSLIB has more work.
- Nothing is compared with other WCS libraries.
