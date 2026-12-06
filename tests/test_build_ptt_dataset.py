"""Tests for scripts/build_ptt_dataset.py and the dataset it produces.

Run from the project root:
    py -m unittest discover -s tests -v

The script tests are offline. They build small synthetic PTT files in a
temporary folder, so they need neither the network nor the real downloads.
DatasetInvariantTests also checks the committed dataset in data/ptt/.
"""
import contextlib
import csv
import hashlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "build_ptt_dataset.py"
COMMITTED = ROOT / "data" / "ptt" / "ptt_sunshine_coast_monthly.csv"

SPEC = importlib.util.spec_from_file_location("build_ptt_dataset", SCRIPT)
build = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(build)

YEAR = 2024
SC = "27 - Sunshine Coast"
GIBSONS = "524 - Town of Gibsons"
SECHELT = "570 - District of Sechelt"
SECHELT_RURAL = "746 - Sechelt Rural"
SIGD = "346 - Sechelt Indian Govt Dist(SD46)"

# The real files have 51 columns. These tests use the ones the script reads,
# plus a trailing-space column like the published files have.
HEADER = [
    "DevelopmentRegion", "RegionalDistrict", "Municipality", "Year", "Month",
    "tot_mkt_trans", "n_res_trans", "n_res_1fam", "n_res_strata", "n_res_fam",
    "n_res_strata_rental", "n_res_acreage_trans", "n_res_unkn",
    "n_comm_tran", "n_farm_tran", "n_recr_tran", "n_forest_tran", "n_unkn_tran",
    "n_tot_corp_tran", "sum_FMV", "perc_invest_foreign_res ",
]


def make_row(rd, muni, month, year=YEAR, **counts):
    """Build one consistent source row. Totals are computed from components."""
    c = dict(n_res_1fam=0, n_res_strata=0, n_res_fam=0, n_res_strata_rental=0,
             n_res_acreage_trans=0, n_res_unkn=0, n_comm_tran=0, n_farm_tran=0,
             n_recr_tran=0, n_forest_tran=0, n_unkn_tran=0)
    overrides = {k: counts.pop(k) for k in list(counts) if k in ("tot_mkt_trans", "n_res_trans", "n_tot_corp_tran")}
    c.update(counts)
    res = sum(c[k] for k in ("n_res_1fam", "n_res_strata", "n_res_fam",
                             "n_res_strata_rental", "n_res_acreage_trans", "n_res_unkn"))
    row = {
        "DevelopmentRegion": "Mainland/Southwest", "RegionalDistrict": rd,
        "Municipality": muni, "Year": year, "Month": month,
        "n_res_trans": res,
        "tot_mkt_trans": res + c["n_comm_tran"] + c["n_farm_tran"] + c["n_recr_tran"]
        + c["n_forest_tran"] + c["n_unkn_tran"],
        "n_tot_corp_tran": "nr", "sum_FMV": "1000000.00", "perc_invest_foreign_res ": "0.0000 ",
    }
    row.update(c)
    row.update(overrides)
    return row


class ScriptTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)
        self.cache = self.tmp / "downloads"
        self.out = self.tmp / "data" / "ptt"
        self.cache.mkdir(parents=True)
        # Point the script at the temporary folders and a single test year.
        patches = {"ROOT": self.tmp, "CACHE": self.cache, "OUT": self.out, "YEARS": range(YEAR, YEAR + 1)}
        self._saved = {k: getattr(build, k) for k in patches}
        for k, v in patches.items():
            setattr(build, k, v)
        self.addCleanup(lambda: [setattr(build, k, v) for k, v in self._saved.items()])
        self._saved_argv = sys.argv
        sys.argv = ["build_ptt_dataset.py"]
        self.addCleanup(lambda: setattr(sys, "argv", self._saved_argv))

    # helpers -----------------------------------------------------------
    def write_inputs(self, rows, header=None, year=YEAR):
        pkg = {"result": {
            "name": f"property-transfer-tax-data-{year}",
            "resources": [
                {"name": "Glossary", "format": "pdf", "url": "https://example.invalid/glossary.pdf"},
                {"name": f"Municipal Monthly {year}", "format": "csv",
                 "url": f"https://example.invalid/municipal_monthly_{year}.csv",
                 "last_modified": "2025-01-15T16:31:17.123456"},
            ],
        }}
        (self.cache / f"pkg_{year}.json").write_text(json.dumps(pkg), encoding="utf-8")
        path = self.cache / f"municipal_monthly_{year}.csv"
        header = header or HEADER
        with open(path, "w", encoding="utf-8-sig", newline="") as f:
            w = csv.DictWriter(f, fieldnames=header, extrasaction="ignore")
            w.writeheader()
            w.writerows(rows)
        os.utime(path, (1_700_000_000, 1_700_000_000))  # fixed mtime: 2023-11-14T22:13:20Z
        return path

    def standard_rows(self):
        rows = []
        for month in (1, 2):
            rows += [
                make_row(SC, GIBSONS, month, n_res_1fam=3 + month, n_res_acreage_trans=month, n_res_strata=7),
                make_row(SC, SECHELT, month, n_res_1fam=10, n_res_unkn=1, n_comm_tran=1),
                make_row(SC, SECHELT_RURAL, month, n_res_1fam=20, n_res_acreage_trans=5),
                make_row(SC, SIGD, month, n_res_1fam=1),
                make_row("26 - Squamish-Lillooet", "338 - District of Squamish", month, n_res_1fam=9),
            ]
        return rows

    def run_build(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            code = build.main()
        self.assertEqual(code, 0)
        return buf.getvalue()

    def read_output(self):
        with open(self.out / "ptt_sunshine_coast_monthly.csv", encoding="utf-8", newline="") as f:
            return list(csv.DictReader(f))

    # parsing helpers ---------------------------------------------------
    def test_to_int_parses_counts_and_keeps_nr_distinct_from_zero(self):
        self.assertEqual(build.to_int("12", "f", "ctx"), 12)
        self.assertEqual(build.to_int("0", "f", "ctx"), 0)
        self.assertIsNone(build.to_int("nr", "f", "ctx"))
        self.assertIsNone(build.to_int("", "f", "ctx"))

    def test_to_int_rejects_non_numeric_values(self):
        with self.assertRaises(SystemExit):
            build.to_int("12.5", "f", "ctx")
        with self.assertRaises(SystemExit):
            build.to_int("abc", "f", "ctx")

    def test_parse_geography_splits_code_and_name(self):
        self.assertEqual(build.parse_geography("524 - Town of Gibsons"), ("524", "Town of Gibsons"))
        self.assertEqual(build.parse_geography("Unknown"), (None, "Unknown"))

    # happy path --------------------------------------------------------
    def test_keeps_only_selected_communities(self):
        self.write_inputs(self.standard_rows())
        self.run_build()
        rows = self.read_output()
        self.assertEqual({r["geography_code"] for r in rows}, {"524", "570"})
        self.assertEqual(len(rows), 4)  # 2 communities x 2 months

    def test_excludes_sechelt_rural_and_shishalh_district(self):
        self.write_inputs(self.standard_rows())
        self.run_build()
        codes = {r["geography_code"] for r in self.read_output()}
        self.assertNotIn("746", codes)
        self.assertNotIn("346", codes)

    def test_maps_columns_and_formats_period(self):
        self.write_inputs(self.standard_rows())
        self.run_build()
        row = next(r for r in self.read_output() if r["geography_code"] == "524" and r["month"] == "2")
        self.assertEqual(row["period"], "2024-02")
        self.assertEqual(row["geography_name"], "Town of Gibsons")
        self.assertEqual(row["regional_district"], SC)
        self.assertEqual(row["n_res_1fam"], "5")        # 3 + month
        self.assertEqual(row["n_res_acreage"], "2")     # month
        self.assertEqual(row["n_res_total"], "14")      # 5 + 2 acreage + 7 strata
        self.assertEqual(row["n_all_classes"], "14")
        self.assertEqual(row["collection_method"], "automated")

    def test_exposes_unknown_class_counts(self):
        rows = self.standard_rows()
        rows.append(make_row(SC, GIBSONS, 3, n_res_1fam=1, n_res_unkn=4, n_unkn_tran=2))
        self.write_inputs(rows)
        self.run_build()
        row = next(r for r in self.read_output() if r["geography_code"] == "524" and r["month"] == "3")
        self.assertEqual(row["n_res_unknown"], "4")
        self.assertEqual(row["n_unknown_class"], "2")

    def test_output_is_sorted_by_community_then_period(self):
        rows = list(reversed(self.standard_rows()))
        self.write_inputs(rows)
        self.run_build()
        out = self.read_output()
        keys = [(r["geography_code"], r["period"]) for r in out]
        self.assertEqual(keys, sorted(keys))

    def test_records_provenance_and_source_manifest(self):
        path = self.write_inputs(self.standard_rows())
        self.run_build()
        row = self.read_output()[0]
        self.assertEqual(row["source_file"], "municipal_monthly_2024.csv")
        self.assertEqual(row["source_resource_modified"], "2025-01-15T16:31:17Z")
        self.assertEqual(row["retrieved_at"], "2023-11-14T22:13:20Z")

        with open(self.out / "ptt_sources.csv", encoding="utf-8", newline="") as f:
            sources = list(csv.DictReader(f))
        self.assertEqual(len(sources), 1)
        src = sources[0]
        self.assertEqual(src["sha256"], hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(int(src["bytes"]), path.stat().st_size)
        self.assertEqual(int(src["rows_in_file"]), 10)
        self.assertEqual(int(src["rows_used"]), 4)
        self.assertEqual(src["dataset_slug"], "property-transfer-tax-data-2024")

    def test_rerun_produces_identical_output(self):
        self.write_inputs(self.standard_rows())
        self.run_build()
        first = (self.out / "ptt_sunshine_coast_monthly.csv").read_bytes()
        self.run_build()
        self.assertEqual(first, (self.out / "ptt_sunshine_coast_monthly.csv").read_bytes())

    def test_withheld_value_becomes_blank_not_zero(self):
        rows = self.standard_rows()
        bad = make_row(SC, GIBSONS, 3, n_res_1fam=2)
        bad["n_res_acreage_trans"] = "nr"
        bad["n_res_trans"] = "nr"       # totals cannot be checked when a part is withheld
        bad["tot_mkt_trans"] = "nr"
        rows.append(bad)
        self.write_inputs(rows)
        self.run_build()
        row = next(r for r in self.read_output() if r["geography_code"] == "524" and r["month"] == "3")
        self.assertEqual(row["n_res_acreage"], "")
        self.assertEqual(row["n_res_1fam"], "2")

    # failure modes: bad data must stop the build ------------------------
    def test_fails_when_residential_components_do_not_add_up(self):
        rows = self.standard_rows()
        rows[0]["n_res_trans"] = rows[0]["n_res_trans"] + 1
        self.write_inputs(rows)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("residential components", str(ctx.exception))

    def test_fails_when_class_counts_do_not_add_up_to_total(self):
        rows = self.standard_rows()
        rows[0]["tot_mkt_trans"] = rows[0]["tot_mkt_trans"] + 3
        self.write_inputs(rows)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("tot_mkt_trans", str(ctx.exception))

    def test_fails_on_duplicate_community_month(self):
        rows = self.standard_rows()
        rows.append(make_row(SC, GIBSONS, 1, n_res_1fam=1))
        self.write_inputs(rows)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("Duplicate", str(ctx.exception))

    def test_fails_when_expected_column_is_missing(self):
        header = [h for h in HEADER if h != "n_res_acreage_trans"]
        self.write_inputs(self.standard_rows(), header=header)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("missing expected columns", str(ctx.exception))

    def test_fails_when_a_selected_community_is_absent(self):
        rows = [r for r in self.standard_rows() if r["Municipality"] != SECHELT]
        self.write_inputs(rows)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("Expected communities", str(ctx.exception))

    def test_fails_when_year_column_does_not_match_file(self):
        rows = self.standard_rows()
        rows[0]["Year"] = 2023
        self.write_inputs(rows)
        with self.assertRaises(SystemExit) as ctx, contextlib.redirect_stdout(io.StringIO()):
            build.main()
        self.assertIn("Year column", str(ctx.exception))

    def test_ignores_selected_codes_outside_the_sunshine_coast_district(self):
        rows = self.standard_rows()
        rows.append(make_row("03 - Capital", "524 - Town of Gibsons", 1, n_res_1fam=99))
        self.write_inputs(rows)
        self.run_build()
        self.assertEqual(sum(int(r["n_res_1fam"]) for r in self.read_output() if r["month"] == "1"
                             and r["geography_code"] == "524"), 4)

    # configuration -----------------------------------------------------
    def test_selection_and_exclusions_do_not_overlap(self):
        self.assertFalse(set(build.SELECTED) & set(build.EXCLUDED))
        self.assertIn("746", build.EXCLUDED)
        self.assertIn("346", build.EXCLUDED)


class DatasetInvariantTests(unittest.TestCase):
    """Sanity checks on the committed dataset. These check structure, not
    exact values, so a legitimate monthly update does not break them."""

    @classmethod
    def setUpClass(cls):
        if not COMMITTED.exists():
            raise unittest.SkipTest("data/ptt dataset has not been built yet")
        with open(COMMITTED, encoding="utf-8", newline="") as f:
            cls.rows = list(csv.DictReader(f))

    def test_only_selected_communities(self):
        self.assertEqual({r["geography_code"] for r in self.rows}, set(build.SELECTED))

    def test_no_duplicate_community_months(self):
        keys = [(r["geography_code"], r["period"]) for r in self.rows]
        self.assertEqual(len(keys), len(set(keys)))

    def test_counts_are_non_negative_integers_and_consistent(self):
        for r in self.rows:
            one, acre = int(r["n_res_1fam"]), int(r["n_res_acreage"])
            res, total = int(r["n_res_total"]), int(r["n_all_classes"])
            self.assertGreaterEqual(one, 0, r)
            self.assertGreaterEqual(acre, 0, r)
            self.assertLessEqual(one + acre, res, r)
            self.assertLessEqual(res, total, r)

    def test_periods_are_contiguous_for_each_community(self):
        for code in build.SELECTED:
            periods = sorted(r["period"] for r in self.rows if r["geography_code"] == code)
            index = [int(p[:4]) * 12 + int(p[5:7]) for p in periods]
            self.assertEqual(index, list(range(index[0], index[0] + len(index))), code)

    def test_every_row_has_provenance(self):
        for r in self.rows:
            for field in ("collection_method", "source_file", "source_resource_modified", "retrieved_at"):
                self.assertTrue(r[field], (field, r["period"]))

    def test_manifest_covers_every_source_file(self):
        manifest = COMMITTED.with_name("ptt_sources.csv")
        with open(manifest, encoding="utf-8", newline="") as f:
            listed = {r["source_file"] for r in csv.DictReader(f)}
        self.assertTrue({r["source_file"] for r in self.rows} <= listed)


if __name__ == "__main__":
    unittest.main()
