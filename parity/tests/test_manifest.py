import json

from msparity import config
from msparity.fixtures import load_manifest


def test_manifest_loads_and_cells_are_unique():
    m = load_manifest()
    cells = m.cells()
    assert len({c.key for c in cells}) == len(cells)
    assert len(m.fixtures) >= 20
    for f in m.fixtures:
        assert f.sha256 and len(f.sha256) == 64, f.id
        assert f.size and f.size > 0, f.id
        assert f.licence, f.id
        assert not str(f.path or "").startswith("/home"), "use ~ or ${PWIZ}, not absolute home paths"


def test_every_spectrum_filter_has_a_cell_or_a_reason():
    m = load_manifest()
    names = {c.args[1].split()[0] for c in m.cells() if c.kind == "filter" and c.args[0] == "--filter"}
    filters = json.loads(config.FILTERS_JSON.read_text())
    all_names = {f["name"] for f in filters["spectrum_filters"]}
    assert all_names - names <= {"diaUmpire"}  # needs an external params file
    assert names <= all_names


def test_required_flag_sets_present():
    m = load_manifest()
    args = {c.cell_id: c.args for c in m.cells(fixtures="pwiz-mzml-thermo-bsa-ft-hcd")}
    for want in (
        ["--32", "--zlib", "--noindex"],
        ["--64"],
        ["-n"],
        ["--mzXML"],
        ["--mgf"],
        ["--ms1"],
        ["--ms2"],
        ["--cms2"],
        ["--text"],
        [],
    ):
        assert tuple(want) in args.values(), want


def test_vendor_tolerance_defaults():
    m = load_manifest()
    assert m.fixture("pwiz-thermo-bsa-ft-hcd").diff_precision == 1e-2
    assert m.fixture("pwiz-waters-mse-short").diff_precision == 1e-5
    assert m.fixture("pwiz-bruker-diapasef").diff_precision == 1e-6
    assert m.fixture("pwiz-mzml-thermo-bsa-ft-hcd").diff_precision == 1e-6  # mzML input: default


def test_oracle_ub_cells_marked():
    m = load_manifest()
    ub = {c.key: c.ub_reason for c in m.cells() if c.ub_reason}
    assert "pwiz-mzml-bruker-pasef-6frames::filter-MS2Denoise" in ub
    assert "pwiz-mzml-bruker-pasef-6frames::f2-zeroSamples-addMissing-3" in ub
    assert len(ub) == 12  # 5 PASEF filter cells + 4 MSX overlap_only demux cells + 3 turbocharger crashes
    assert "pwiz-mzml-waters-mse-short::filter-turbocharger" in ub
    assert "pwiz-demux-msx::demux-overlap-only" in ub
    assert all(ub.values())


def test_agent_filter_cellsets_present():
    m = load_manifest()
    keys = {c.key for c in m.cells()}
    assert "pwiz-mzml-thermo-ltqvelos::f1-threshold-bpi" in keys
    assert "pwiz-mzml-waters-mse-short::f2-titleMaker-all-mgf" in keys
    assert "pwiz-mzml-thermo-bsa-ft-hcd::f4-MS2Deisotope-hires" in keys
