# q_freq

Look up the Irish radio frequency allocation for a frequency, from ComReg's
*Radio Frequency Plan for Ireland* (document 24/105R2, `ComReg-24105R2.pdf`).

```
$ q_freq 144.6MHz
144.6 MHz is in the band 144 - 146 MHz  [ComReg 24/105R2, page 82]
  ITU allocation:   AMATEUR; AMATEUR-SATELLITE
  National usage:   Amateur (Primary); Amateur-Satellite (Primary)

    ITU:          AMATEUR
    European:     AMATEUR
    National:     Amateur (Primary)
    Legislation:  National Legislation: S.I. 192 of 2009
    Notes:        See ComReg document 09/45, as revised
    ...
```

Frequencies take an optional unit, with or without a space: `Hz`, `k`/`kHz`,
`M`/`MHz`, `G`/`GHz`, case-insensitive (so `Mhz` works). A bare number is taken
as MHz, and the output says so. Several frequencies can be given at once.
`-s` shows only the band and its usage summary.

A frequency exactly on a band edge (e.g. `7.1M`) shows both bands.

### Amateur band plans

In an amateur band, the output also shows the band plan segment: band name,
maximum bandwidth, preferred mode and usage, plus segment and band notes.
Usage lines that refer to the queried frequency (a centre of activity, a
calling channel, a sub-range) are marked with `▶`:

```
$ q_freq -s 145.5M
...
Amateur band plan: 2 m (144 MHz)  [IARU Region 1 VHF Band Plan (effective December 2020, VGC Novi Sad)]
  Segment:          145.206 - 145.5625 MHz: FM/Digital Voice, max bandwidth 12 kHz
                    ▶ 145.500 FM calling
```

Sources (in `ham_band_plans/`): IARU Region 1 HF, VHF and UHF band plans
(2020), and the Irish 8 m (40 MHz) and 5 m (54-69.9 MHz) band plans (V3.0,
2018). They are transcribed by hand into `data/ham_band_plans.txt`; the
format and the corrections made to the source are described at the top of
that file. A single listed frequency counts as matched within half the
segment's maximum bandwidth.

## Source documents

The PDFs are not in the repository (they are publicly available); put them
here to regenerate the data:

- `ComReg-24105R2.pdf`: ComReg document 24/105R2, *Radio Frequency Plan for Ireland* (comreg.ie)
- `ham_band_plans/IARU-R1-Bandplan-{HF,VHF,UHF}-2020.pdf`: IARU Region 1 band plans (iaru-r1.org)
- `ham_band_plans/Irish_8m_5m_band_plans.pdf`: Irish 8 m and 5 m band plans, V3.0 (IRTS)

## Build

    cargo build --release        # binary: target/release/q_freq
    cargo install --path .       # or install into ~/.cargo/bin

## Data

The table is extracted from the PDF into `data/bands.json`, which is embedded
in the binary at compile time. To regenerate it (e.g. for a new revision of the
plan):

    python3 -m venv venv && venv/bin/pip install pdfplumber
    venv/bin/python tools/extract_plan.py ComReg-24105R2.pdf data/bands.json
    cargo test

`tools/extract_plan.py` reads the ruled tables page by page, merges bands that
continue over a page break ("-continued-") and fixes a known typo in the
source (`ERRATA`). The tests check that the bands cover 0 Hz to 3000 GHz
without gaps.
