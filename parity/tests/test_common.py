import numpy as np
import pytest

from msparity.compare.common import (
    Normaliser,
    compare_arrays,
    floats_equal,
    pwiz_values_equal,
    sigfig,
    values_equal,
)
from msparity.oracle import only_reader_location_differs


@pytest.mark.parametrize(
    "x,n,expected",
    [
        (1.23456, 2, 1.2),
        (1.23456e-10, 2, 1.2e-10),
        (1.23456, 5, 1.2346),
        (1.23456e-10, 5, 1.2346e-10),
        (0.000123456, 2, 0.00012),
        (-1.23456, 2, -1.2),
        (0.0, 3, 0.0),
    ],
)
def test_sigfig_matches_pwiz_examples(x, n, expected):
    # examples from pwiz/utility/math/round.hpp
    assert sigfig(x, n) == pytest.approx(expected, rel=1e-6)


def test_values_equal_strict_semantics():
    assert values_equal("1", "1")
    assert not values_equal("1", "1.5")
    assert values_equal("1", "1.0")  # both full-string floats, equal
    assert not values_equal("2", "3")
    assert not values_equal("1a", "1b")
    assert not values_equal("100.0001", "100.0003")  # 2e-6 relative (pwiz sigfig would say equal)
    assert values_equal("100.00001", "100.000011")
    assert values_equal("722.32421875", "722.3242")  # 2.6e-8 relative
    assert not values_equal("12.5", "13.4", 1e-2)  # pwiz 2-sig-fig rounding called these equal
    assert values_equal("0", "0.0")
    assert values_equal("0.0", "1e-13")  # absolute floor 1e-12
    assert not values_equal("0.0", "1e-9")
    assert not values_equal("-100", "-101")
    assert not values_equal("nan", "1")


def test_pwiz_diagnostic_semantics_kept():
    assert pwiz_values_equal("100.0001", "100.0002", 1e-6)
    assert pwiz_values_equal("12.5", "12.6", 1e-2)


def test_floats_equal_nan():
    assert floats_equal(float("nan"), float("nan"), 1e-6)


def test_compare_arrays_tolerance():
    a = np.array([100.0, 200.0, 0.0])
    assert compare_arrays(a, a * (1 + 1e-7), 1e-6) is None
    res = compare_arrays(a, a * np.array([1, 1 + 1e-5, 1]), 1e-6)
    assert res["index"] == 1 and res["count"] == 1
    assert compare_arrays(a, a[:2], 1e-6)["what"] == "array length"
    # near zero: 1e-12 absolute floor, otherwise relative to max(|a|,|b|)
    assert compare_arrays(np.array([0.0]), np.array([5e-13]), 1e-6) is None
    assert compare_arrays(np.array([0.0]), np.array([5e-7]), 1e-6) is not None
    assert compare_arrays(np.array([np.nan]), np.array([1.0]), 1e-6) is not None
    assert compare_arrays(np.array([np.nan]), np.array([np.nan]), 1e-6) is None
    # vendor tolerance applies relative, not sig-fig: 12.5 vs 13.4 fails at 1e-2
    assert compare_arrays(np.array([12.5]), np.array([13.4]), 1e-2) is not None


def test_compare_arrays_float32_rounding():
    oracle = np.array([123.456789], dtype=np.float32)
    candidate = np.array([123.456789], dtype=np.float64)  # unrounded: equal after float32 rounding
    assert compare_arrays(oracle, candidate, 1e-12, oracle_float32=True) is None
    assert compare_arrays(oracle, candidate, 1e-12, oracle_float32=False) is not None


def test_compare_arrays_negative_values_not_lax():
    # pwiz's signed min() would never flag this pair; we must
    assert compare_arrays(np.array([-100.0]), np.array([-101.0]), 1e-6) is not None


def test_normaliser_masks_only_input_dir():
    n = Normaliser(["/home/u/stage/in"])
    assert n.location("file:///Z:\\in") == "<IN>"
    assert n.location("file:///home/u/stage/in") == "<IN>"
    assert n.location("file:///Z:\\in\\x.raw") == "<IN>/x.raw"
    assert n.location("file:///home/u/stage/in/x.raw") == "<IN>/x.raw"
    assert n.location("file:////home/u/stage/in") == "<IN>"  # POSIX pwiz form: file:/// + absolute path
    assert n.location("file:////home/u/other/in") == "file:////home/u/other/in"  # nothing broader
    assert n.location("file://Z:\\in\\diaPASEF.d") == "<IN>/diaPASEF.d"  # pwiz form for vendor directories
    other = "file:///C:\\dev\\pwiz\\pwiz\\data"
    assert n.location(other) == other
    assert n.location("file:///Z:\\inbox") == "file:///Z:\\inbox"


MSDIFF_SAME = """+
  msdata:
    id: BSA-FT-HCD
    version: 1.1.0
    fileDescription:
      fileContent:
      sourceFileList:
        sourceFile:
          id: BSA-FT-HCD.mzML
          name: BSA-FT-HCD.mzML
          location: file:///Z:\\a
-
  msdata:
    id: BSA-FT-HCD
    version: 1.1.0
    fileDescription:
      fileContent:
      sourceFileList:
        sourceFile:
          id: BSA-FT-HCD.mzML
          name: BSA-FT-HCD.mzML
          location: file:///Z:\\b
"""


def test_msdiff_reader_location_filter():
    assert only_reader_location_differs(MSDIFF_SAME.replace("\n", "\r\n"))
    extra = MSDIFF_SAME.replace("location: file:///Z:\\a", "location: file:///Z:\\a\n          cvParam: SHA-1, 00")
    assert not only_reader_location_differs(extra)
    assert not only_reader_location_differs(MSDIFF_SAME.replace("id: BSA-FT-HCD\n", "id: X\n", 1))
    assert not only_reader_location_differs("+\n  spectrumList:\n-\n  spectrumList:\n")
