"""The benchmark must check every coordinate before reporting times."""

import unittest

from benchmark import compare

RESULTS = "\n".join(
    f"{image} {direction} {rows}" + point * rows
    for image, point in (("tan", " 83 22"), ("cube", " 83 22 12000"))
    for rows in (1, 10, 1000, 100_000)
    for direction in ("forward", "inverse")
)


class Comparison(unittest.TestCase):
    def test_close_enough(self) -> None:
        compare(RESULTS, RESULTS.replace(" 83 ", " 83.0000001 ", 1))

    def test_changed_first_longitude_in_a_batch(self) -> None:
        changed = RESULTS.replace("tan forward 10 83 ", "tan forward 10 83.01 ")
        with self.assertRaisesRegex(SystemExit, "tan forward 10 value 0"):
            compare(changed, RESULTS)

    def test_matching_invalid_coordinates(self) -> None:
        for value in ("nan", "inf"):
            invalid = RESULTS.replace(" 83 ", f" {value} ", 1)
            with self.assertRaisesRegex(SystemExit, "tan forward 1 value 0"):
                compare(invalid, invalid)

    def test_matching_incomplete_outputs(self) -> None:
        for text in ("", RESULTS.splitlines()[0], RESULTS.replace(" 83 ", " ", 1)):
            with self.assertRaises(SystemExit):
                compare(text, text)
