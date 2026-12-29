#!/usr/bin/env python3
"""Extract the frequency allocation tables from ComReg's 'Radio Frequency Plan
for Ireland' (ComReg 24/105R2) into data/bands.json, which q_freq embeds.

Usage: extract_plan.py <ComReg-24105R2.pdf> <out.json>
Requires: pdfplumber
"""
import json
import re
import sys

import pdfplumber

UNIT = {"Hz": 1, "kHz": 1e3, "MHz": 1e6, "GHz": 1e9}
HDR = re.compile(r"Frequency Band\s*\((kHz|MHz|GHz)\)")
NUM = r"(\d[\d ]*(?:\.\d+)?)"
BAND = re.compile(NUM + r"\s*(Hz|kHz|MHz|GHz)?\s*-\s*" + NUM + r"\s*(Hz|kHz|MHz|GHz)?")


# Known typos in the source document: (lo, hi) as printed -> corrected (lo, hi).
ERRATA = {
    (395_000_000, 399_990_000): (395_000_000, 399_900_000),  # printed "395 - 399.9900 MHz"
}


def clean(s):
    if not s:
        return ""
    # The PDF has a few mis-encoded non-breaking spaces ("Â" / "Â\xa0").
    s = s.replace("\u00c2\u00a0", " ").replace("\u00c2", " ").replace("\u00a0", " ")
    s = s.replace("\u2013", "-")
    lines = [" ".join(l.split()) for l in s.split("\n")]
    return "\n".join(l for l in lines if l)


def parse_band(text, unit):
    t = text.replace("\n", " ")
    t = re.sub(r"-\s*continued\s*-", "", t, flags=re.I).strip()
    m = BAND.search(t)
    if not m:
        return None
    lo, lu, hi, hu = m.groups()
    hu = hu or unit
    lu = lu or hu
    f = lambda v: float(v.replace(" ", ""))
    lo, hi = round(f(lo) * UNIT[lu]), round(f(hi) * UNIT[hu])
    lo, hi = ERRATA.get((lo, hi), (lo, hi))
    return lo, hi, "continued" in text.lower()


def main(pdf_path, out_path):
    bands = []
    cur = None
    with pdfplumber.open(pdf_path) as pdf:
        for pno, page in enumerate(pdf.pages):
            # The document's own page number is printed in the page footer,
            # e.g. "81   Radio Frequency Plan for Ireland   27.5 MHz to 10000 MHz".
            top = page.crop((0, page.height - 45, page.width, page.height)).extract_text() or ""
            pm = re.search(r"(\d+)\s+Radio Frequency Plan", top)
            doc_page = int(pm.group(1)) if pm else None
            for table in page.extract_tables():
                if not table or not table[0] or not table[0][0]:
                    continue
                hm = HDR.search(table[0][0].replace("\n", " "))
                if not hm:
                    continue
                unit = hm.group(1)
                for row in table[1:]:
                    row = [clean(c) for c in row]
                    if len(row) < 7:
                        row += [""] * (7 - len(row))
                    first = row[0]
                    if first:
                        pb = parse_band(first, unit)
                        if pb is None:
                            print(f"page {pno + 1}: unparsed band cell {first!r}", file=sys.stderr)
                        else:
                            lo, hi, cont = pb
                            if cont and cur and cur["lo"] == lo and cur["hi"] == hi:
                                pass  # continuation of the previous band
                            else:
                                cur = {"lo": lo, "hi": hi, "unit": unit, "page": doc_page, "pdf_page": pno + 1, "rows": []}
                                bands.append(cur)
                    if cur is None:
                        continue
                    cells = row[1:7]
                    if any(cells):
                        cur["rows"].append(cells)
    with open(out_path, "w") as f:
        json.dump(bands, f, indent=0, ensure_ascii=False)
    print(f"{len(bands)} bands", file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
