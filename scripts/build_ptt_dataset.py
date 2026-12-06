#!/usr/bin/env python3
"""Build the initial BC Property Transfer Tax (PTT) dataset for Sunshine Scanner.

Reads the official municipal monthly CSVs published on the BC Data Catalogue
(Open Government Licence - British Columbia), keeps the selected mainland
communities, and writes two files to data/ptt/:

  ptt_sunshine_coast_monthly.csv  one row per community per month
  ptt_sources.csv                 one row per source file (provenance, sha256)

The proxy scope for the product's target (detached homes on 0.25 to 1 acre)
is PTT's single-family residential class (n_res_1fam) and acreage class
(n_res_acreage_trans). PTT has no lot-size field, so both are reported
separately, for any lot size, and are never described as the target itself.
See data/ptt/README.md and plan/BC-PTT-DATASET-EVALUATION.md.

Usage:
  py scripts/build_ptt_dataset.py            # use cached files in downloads/
  py scripts/build_ptt_dataset.py --refresh  # re-download everything first

Only the Python standard library is used.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import re
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CACHE = ROOT / "downloads"
OUT = ROOT / "data" / "ptt"

# 2019 onward share one column layout. 2017-2018 use different columns and
# 2016 has no Sunshine Coast rows, so they are not used.
YEARS = range(2019, 2027)
PACKAGE_URL = "https://catalogue.data.gov.bc.ca/api/3/action/package_show?id=property-transfer-tax-data-{year}"
REGIONAL_DISTRICT = "27 - Sunshine Coast"

# Selected communities (BC Assessment jurisdiction code -> label). Extend this
# mapping to add communities.
SELECTED = {
    "524": "Town of Gibsons",
    "570": "District of Sechelt",
}
# Deliberately excluded geographies, kept here so the reason is not lost.
EXCLUDED = {
    "746": "Sechelt Rural: includes Gambier and Keats Islands (islands are out of scope)",
    "346": "Sechelt Indian Government District (shishalh Nation lands are out of scope)",
}

REQUIRED_COLUMNS = [
    "RegionalDistrict", "Municipality", "Year", "Month", "tot_mkt_trans",
    "n_res_trans", "n_res_1fam", "n_res_strata", "n_res_fam",
    "n_res_strata_rental", "n_res_acreage_trans", "n_res_unkn",
    "n_comm_tran", "n_farm_tran", "n_recr_tran", "n_forest_tran", "n_unkn_tran",
]
RES_COMPONENTS = ["n_res_1fam", "n_res_strata", "n_res_fam",
                  "n_res_strata_rental", "n_res_acreage_trans", "n_res_unkn"]
TOTAL_COMPONENTS = ["n_res_trans", "n_comm_tran", "n_farm_tran",
                    "n_recr_tran", "n_forest_tran", "n_unkn_tran"]

OUT_FIELDS = [
    "period", "year", "month", "geography_code", "geography_name",
    "regional_district",
    "n_res_1fam", "n_res_acreage", "n_res_total", "n_res_unknown",
    "n_unknown_class", "n_all_classes",
    "collection_method", "source_file", "source_resource_modified", "retrieved_at",
]
SOURCE_FIELDS = [
    "source_file", "dataset_slug", "resource_url", "resource_modified",
    "retrieved_at", "bytes", "sha256", "rows_in_file", "rows_used",
]


def http_get(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(url, headers={"User-Agent": "sunshine-scanner/0.1 (personal research)"})
    with urllib.request.urlopen(req, timeout=120) as resp, open(dest, "wb") as f:
        f.write(resp.read())


def load_package(year: int, refresh: bool) -> dict:
    path = CACHE / f"pkg_{year}.json"
    if refresh or not path.exists():
        http_get(PACKAGE_URL.format(year=year), path)
    return json.loads(path.read_text(encoding="utf-8"))["result"]


def municipal_csv_resource(pkg: dict) -> dict:
    for res in pkg["resources"]:
        label = f"{res.get('name', '')} {res.get('url', '')}".lower()
        if "unicip" in label and res.get("format", "").lower() == "csv":
            return res
    raise SystemExit(f"No municipal monthly CSV resource found for {pkg.get('name')}")


def read_rows(path: Path):
    with open(path, encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        reader.fieldnames = [h.strip() for h in reader.fieldnames]
        missing = [c for c in REQUIRED_COLUMNS if c not in reader.fieldnames]
        if missing:
            raise SystemExit(f"{path.name}: missing expected columns {missing}")
        for row in reader:
            yield {k: (v.strip() if isinstance(v, str) else v) for k, v in row.items()}


def to_int(value: str, field: str, context: str):
    """Parse a count. 'nr' (not released) becomes None and is never zero."""
    if value in ("", "nr"):
        return None
    try:
        return int(value)
    except ValueError:
        raise SystemExit(f"{context}: {field}={value!r} is not an integer")


def parse_geography(municipality: str):
    m = re.match(r"^(\d+)\s*-\s*(.+)$", municipality)
    return (m.group(1), m.group(2).strip()) if m else (None, municipality)


def iso(ts: float) -> str:
    return datetime.fromtimestamp(ts, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--refresh", action="store_true", help="re-download package metadata and CSVs")
    args = ap.parse_args()

    out_rows, source_rows = [], []

    for year in YEARS:
        pkg = load_package(year, args.refresh)
        res = municipal_csv_resource(pkg)
        csv_path = CACHE / f"municipal_monthly_{year}.csv"
        if args.refresh or not csv_path.exists():
            http_get(res["url"], csv_path)
        data = csv_path.read_bytes()
        sha = hashlib.sha256(data).hexdigest()
        retrieved_at = iso(csv_path.stat().st_mtime)
        modified = (res.get("last_modified") or "")[:19]
        if modified:
            modified += "Z"

        in_file = used = 0
        for row in read_rows(csv_path):
            in_file += 1
            if row["RegionalDistrict"] != REGIONAL_DISTRICT:
                continue
            code, name = parse_geography(row["Municipality"])
            if code not in SELECTED:
                continue
            used += 1
            ctx = f"{csv_path.name} {row['Municipality']} {row['Year']}-{row['Month']}"
            vals = {c: to_int(row[c], c, ctx) for c in REQUIRED_COLUMNS
                    if c not in ("RegionalDistrict", "Municipality")}

            # Class counts must be exclusive and exhaustive (verified for all
            # 2019-2026 rows). Fail loudly if a future release breaks that.
            if None not in [vals[c] for c in RES_COMPONENTS + ["n_res_trans"]]:
                if sum(vals[c] for c in RES_COMPONENTS) != vals["n_res_trans"]:
                    raise SystemExit(f"{ctx}: residential components do not add up to n_res_trans")
            if None not in [vals[c] for c in TOTAL_COMPONENTS + ["tot_mkt_trans"]]:
                if sum(vals[c] for c in TOTAL_COMPONENTS) != vals["tot_mkt_trans"]:
                    raise SystemExit(f"{ctx}: class counts do not add up to tot_mkt_trans")

            if int(row["Year"]) != year:
                raise SystemExit(f"{ctx}: Year column does not match file year {year}")
            month = int(row["Month"])
            out_rows.append({
                "period": f"{year}-{month:02d}",
                "year": year,
                "month": month,
                "geography_code": code,
                "geography_name": name,
                "regional_district": row["RegionalDistrict"],
                "n_res_1fam": vals["n_res_1fam"],
                "n_res_acreage": vals["n_res_acreage_trans"],
                "n_res_total": vals["n_res_trans"],
                "n_res_unknown": vals["n_res_unkn"],
                "n_unknown_class": vals["n_unkn_tran"],
                "n_all_classes": vals["tot_mkt_trans"],
                "collection_method": "automated",
                "source_file": csv_path.name,
                "source_resource_modified": modified,
                "retrieved_at": retrieved_at,
            })

        source_rows.append({
            "source_file": csv_path.name,
            "dataset_slug": pkg["name"],
            "resource_url": res["url"],
            "resource_modified": modified,
            "retrieved_at": retrieved_at,
            "bytes": len(data),
            "sha256": sha,
            "rows_in_file": in_file,
            "rows_used": used,
        })

    keys = [(r["geography_code"], r["period"]) for r in out_rows]
    if len(keys) != len(set(keys)):
        raise SystemExit("Duplicate community-month rows found")
    found = {r["geography_code"] for r in out_rows}
    if found != set(SELECTED):
        raise SystemExit(f"Expected communities {sorted(SELECTED)} but found {sorted(found)}")

    out_rows.sort(key=lambda r: (r["geography_code"], r["period"]))
    OUT.mkdir(parents=True, exist_ok=True)
    for path, fields, rows in (
        (OUT / "ptt_sunshine_coast_monthly.csv", OUT_FIELDS, out_rows),
        (OUT / "ptt_sources.csv", SOURCE_FIELDS, source_rows),
    ):
        with open(path, "w", encoding="utf-8", newline="") as f:
            w = csv.DictWriter(f, fieldnames=fields, lineterminator="\n")
            w.writeheader()
            for r in rows:
                w.writerow({k: ("" if r[k] is None else r[k]) for k in fields})
        print(f"wrote {path.relative_to(ROOT)} ({len(rows)} rows)")

    print("\nAnnual totals (n_res_1fam / n_res_acreage), months present:")
    for code in sorted(SELECTED):
        print(f"  {code} {SELECTED[code]}")
        for year in YEARS:
            rs = [r for r in out_rows if r["geography_code"] == code and r["year"] == year]
            f = sum(r["n_res_1fam"] or 0 for r in rs)
            a = sum(r["n_res_acreage"] or 0 for r in rs)
            print(f"    {year}: {f:4d} / {a:3d}  ({len(rs)} months)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
