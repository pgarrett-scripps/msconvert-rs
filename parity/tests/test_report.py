from msparity.report import classify, render


def _cell(tier, **kw):
    base = {"fixture": "f", "cell": "c", "vendor": "thermo", "input_format": "thermo-raw", "tier": tier}
    base.update(kw)
    return base


def test_tier_b_location_and_creation_date():
    loc = _cell("B", files={"x.mzML": {"format": "mzML", "tier": "B"}})
    ms2 = _cell("B", files={"x.ms2": {"format": "MS2", "tier": "B"}})
    assert classify("f::c", loc).id == "b-input-location"
    assert classify("f::c", ms2).id == "b-creation-date"


def test_tier_a_split_by_first_differing_line():
    meta = _cell(
        "A", files={"x.mzML": {"format": "mzML", "tier": "A", "tier_b": {"oracle": '<userParam value="1.5"/>'}}}
    )
    arr = _cell("A", files={"x.mzML": {"format": "mzML", "tier": "A", "tier_b": {"oracle": "<binary>eJw</binary>"}}})
    assert classify("f::c", meta).id == "a-metadata-last-digit"
    assert classify("f::c", arr).id == "a-array-last-bits"


def test_unclassified_fail_is_listed():
    cell = _cell("fail", first_difference="something new")
    assert classify("f::c", cell) is None
    text = render({"cells": {"f::c": cell, "g::c": _cell("C")}}, "m.json")
    assert "Unclassified" in text and "`f::c`" in text and "`g::c`" not in text
