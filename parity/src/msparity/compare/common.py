"""Shared comparison primitives.

Tier A uses the msc-diff strict semantics (crates/diff, DiffConfig::strict), not pwiz's lenient Diff:
  * numbers: |a-b| / max(|a|,|b|) <= tolerance, with a 1e-12 absolute floor; NaN only equals NaN;
  * integers (full-string ints on both sides) must be equal; other strings must be identical;
  * metadata (cvParams, userParams, attributes, peak-list fields) use METADATA_PRECISION = 1e-6;
  * only binary arrays / peaks use the fixture tolerance (Thermo 1e-2, Waters 1e-5, else 1e-6). pwiz's own
    msdiff precision on arrays is also relative (Diff.cpp maxdiff_and_index: |a-b|/min(a,b));
  * params and child elements are compared by position (reordering is a difference).
When oracle arrays are 32-bit float, candidate values are rounded to float32 first.

pwiz's sigfig-rounding verdict (diff_std.cpp diff(CVParam), pwiz::math::sigfig) is kept as
pwiz_values_equal for a diagnostic column only: at precision 1e-2 it rounds to 2 significant figures, so
12.5 and 13.4 would compare equal.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass, field

import numpy as np

DBL_EPS = float(np.finfo(np.float64).eps)
INT32_MIN, INT32_MAX = -(2**31), 2**31 - 1


# ---------------------------------------------------------------- reports


@dataclass
class Difference:
    path: str
    what: str
    oracle: object = None
    candidate: object = None

    def __str__(self) -> str:
        s = f"{self.path}: {self.what}"
        if self.oracle is not None or self.candidate is not None:
            s += f" (oracle={_short(self.oracle)}, candidate={_short(self.candidate)})"
        return s

    def to_json(self) -> dict:
        return {
            "path": self.path,
            "what": self.what,
            "oracle": _short(self.oracle),
            "candidate": _short(self.candidate),
        }


def _short(v, n: int = 300):
    if v is None:
        return None
    s = v if isinstance(v, str) else repr(v)
    return s if len(s) <= n else s[:n] + "..."


class TooManyDifferences(Exception):
    pass


@dataclass
class Report:
    limit: int = 25
    diffs: list[Difference] = field(default_factory=list)
    errors: list[str] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)
    stats: dict = field(default_factory=dict)
    truncated: bool = False

    def add(self, path: str, what: str, oracle=None, candidate=None) -> None:
        if len(self.diffs) >= self.limit:
            self.truncated = True
            raise TooManyDifferences()
        self.diffs.append(Difference(path, what, oracle, candidate))

    @property
    def ok(self) -> bool:
        return not self.diffs and not self.errors

    def first(self) -> str | None:
        if self.errors:
            return self.errors[0]
        return str(self.diffs[0]) if self.diffs else None

    def to_json(self) -> dict:
        return {
            "ok": self.ok,
            "differences": [d.to_json() for d in self.diffs],
            "errors": self.errors,
            "notes": self.notes,
            "stats": self.stats,
            "truncated": self.truncated,
        }


# ---------------------------------------------------------------- scalar values


def _roundto(number: float, num_digits: int) -> float:
    if math.isinf(number) or math.isnan(number):
        return number
    do5 = number * math.pow(10.0, num_digits + 1)
    do5 = do5 - 5.0 if number < 0.0 else do5 + 5.0
    do5 /= 10.0
    do5i = math.modf(do5)[1]
    return do5i / math.pow(10.0, num_digits)


def sigfig(x: float, sig_figs: int) -> float:
    """pwiz::math::sigfig, including its float32 `Powers` intermediate."""
    if sig_figs < 1:
        raise ValueError("SigFigs must be greater than 0")
    if x == 0.0 or math.isinf(x) or math.isnan(x):
        return x
    sign = -1.0 if x < 0.0 else 1.0
    x = abs(x)
    powers = float(np.float32(math.pow(10.0, math.floor(math.log10(x)) + 1.0)))
    return sign * _roundto(x / powers, sig_figs) * powers


def sig_figs_for(precision: float) -> int:
    return max(1, int(abs(math.log10(precision))))


def floats_equal(a: float, b: float, precision: float) -> bool:
    """pwiz diff_floating<double>."""
    if math.isnan(a) and math.isnan(b):
        return True
    n = sig_figs_for(precision)
    a_sig, b_sig = sigfig(a, n), sigfig(b, n)
    if math.isinf(a_sig) or math.isinf(b_sig):
        return a_sig == b_sig
    return not (abs(a_sig - b_sig) > DBL_EPS)


_INT_RE = re.compile(r"^\s*[+-]?\d+")
_FLOAT_CHARS = set("01234567890.e-")


def _lexical_int(s: str):
    # boost::lexical_cast<int> needs the whole string to be an int
    if not re.fullmatch(r"[+-]?\d+", s):
        return None
    v = int(s)
    if v < INT32_MIN or v > INT32_MAX:
        return None
    return v


def _lexical_double(s: str):
    try:
        if not re.fullmatch(r"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?", s):
            return None
        return float(s)
    except ValueError:
        return None


def pwiz_values_equal(a: str, b: str, precision: float) -> bool:
    """pwiz diff(CVParam) value semantics (sigfig rounding). DIAGNOSTIC ONLY: never decides a tier."""
    if a == b:
        return True
    if not any(c in a for c in ".eE") and not any(c in b for c in ".eE"):
        ia, ib = _lexical_int(a), _lexical_int(b)
        if ia is None or ib is None:
            return False
        if ia != ib:
            return False
        # "1a" vs "1b" style: equal ints but only if both are pure digits
        return a.isdigit() and b.isdigit()
    if set(a) <= _FLOAT_CHARS and set(b) <= _FLOAT_CHARS:
        fa, fb = _lexical_double(a), _lexical_double(b)
        if fa is None or fb is None:
            return False
        return floats_equal(fa, fb, precision)
    return False


STRICT_ABS_FLOOR = 1e-12
METADATA_PRECISION = 1e-6
_STRICT_INT = re.compile(r"[+-]?\d+")
_STRICT_FLOAT = re.compile(r"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?|[+-]?(nan|NaN|inf|Inf|infinity|Infinity)")


def strict_measure(a: float, b: float, abs_floor: float = STRICT_ABS_FLOOR) -> float:
    """msc-diff strict mode (crates/diff DiffConfig::strict): |a-b| / max(|a|,|b|); 0 when |a-b| <= floor or
    both NaN; inf for NaN against a number or a non-finite ratio."""
    if math.isnan(a) or math.isnan(b):
        return 0.0 if (math.isnan(a) and math.isnan(b)) else math.inf
    if a == b:
        return 0.0
    d = abs(a - b)
    if d <= abs_floor:
        return 0.0
    m = d / max(abs(a), abs(b))
    return m if math.isfinite(m) else math.inf


def values_equal(a: str, b: str, precision: float = METADATA_PRECISION) -> bool:
    """Tier A value equality (strict): identical strings; else two integers must be equal; else two full-string
    floats must satisfy strict_measure <= precision; anything else is a string compare."""
    if a == b:
        return True
    if _STRICT_INT.fullmatch(a) and _STRICT_INT.fullmatch(b):
        return int(a) == int(b)
    if _STRICT_FLOAT.fullmatch(a) and _STRICT_FLOAT.fullmatch(b):
        return strict_measure(float(a), float(b)) <= precision
    return False


def tokens_equal(a: str, b: str, precision: float = METADATA_PRECISION) -> bool:
    """Whitespace-split both strings and compare token-wise with values_equal."""
    ta, tb = a.split(), b.split()
    return len(ta) == len(tb) and all(values_equal(x, y, precision) for x, y in zip(ta, tb))


# ---------------------------------------------------------------- arrays


def compare_arrays(
    oracle: np.ndarray, candidate: np.ndarray, precision: float, oracle_float32: bool = False, integer: bool = False
):
    """Return None if equal within tolerance, else dict describing the first and the worst difference."""
    if oracle.shape != candidate.shape:
        return {"what": "array length", "oracle": int(oracle.size), "candidate": int(candidate.size)}
    if oracle.size == 0:
        return None
    if integer:
        bad = np.nonzero(oracle != candidate)[0]
        if bad.size:
            i = int(bad[0])
            return {
                "what": "integer array value",
                "index": i,
                "oracle": oracle[i].item(),
                "candidate": candidate[i].item(),
                "count": int(bad.size),
            }
        return None
    a = oracle.astype(np.float64, copy=False)
    b = candidate.astype(np.float64, copy=False)
    if oracle_float32:
        b = b.astype(np.float32).astype(np.float64)
    # strict measure (see strict_measure), vectorised
    with np.errstate(invalid="ignore", divide="ignore", over="ignore"):
        d = np.abs(a - b)
        rel = d / np.maximum(np.abs(a), np.abs(b))
    both_nan = np.isnan(a) & np.isnan(b)
    rel = np.where(np.isnan(rel), np.inf, rel)
    rel = np.where((a == b) | both_nan | (d <= STRICT_ABS_FLOOR), 0.0, rel)
    bad = np.nonzero(rel > precision)[0]
    if bad.size == 0:
        return None
    i = int(bad[0])
    j = int(np.argmax(rel))
    return {
        "what": "array value beyond tolerance",
        "index": i,
        "oracle": float(oracle[i]),
        "candidate": float(candidate[i]),
        "relative": float(rel[i]),
        "worst_index": j,
        "worst_relative": float(rel[j]),
        "count": int(bad.size),
        "tolerance": precision,
    }


# ---------------------------------------------------------------- normalisation


class Normaliser:
    """Masks the input directory in locations, which differs between the oracle (/in in a Wine prefix,
    rendered file:///Z:\\in) and a candidate run on the host (the staging dir's `in` symlink).

    Every prefix in `prefixes` (and the Wine form of /in) is replaced by `<IN>`; inside the masked
    remainder, backslashes become forward slashes.
    """

    # pwiz writes file:///Z:\in for files but file://Z:\in\<name>.d for vendor directories (Bruker, Waters)
    WINE_PREFIXES = ("file:///Z:\\in", "file:///Z:/in", "file://Z:\\in", "file://Z:/in", "Z:\\in")

    def __init__(self, prefixes=()):
        ps = set(self.WINE_PREFIXES)
        for p in prefixes:  # exact staging `in` paths only
            p = str(p).rstrip("/")
            ps.add("file://" + p)
            ps.add("file:///" + p)  # POSIX pwiz form: "file:///" + absolute path -> file:////home/...
            ps.add(p)
        self.prefixes = sorted(ps, key=len, reverse=True)

    def location(self, value: str) -> str:
        for p in self.prefixes:
            if value == p or value.startswith(p + "/") or value.startswith(p + "\\"):
                return "<IN>" + value[len(p) :].replace("\\", "/")
        return value
