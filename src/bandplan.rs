//! Amateur radio band plans (IARU Region 1 HF/VHF/UHF and the Irish 8 m / 5 m
//! plans), transcribed into `data/ham_band_plans.txt` and embedded in the binary.

use crate::freq::{Unit, format_in};

static BAND_PLANS: &str = include_str!("../data/ham_band_plans.txt");

pub struct Plan {
    pub title: String,
    pub source: String,
}

pub struct Usage {
    pub text: String,
    /// Frequency range (Hz) the line refers to, if it starts with one.
    pub range: Option<(f64, f64)>,
}

pub struct Segment {
    /// Edges in Hz; equal for a single-frequency segment.
    pub lo: f64,
    pub hi: f64,
    pub bandwidth: String,
    pub mode: String,
    pub usage: Vec<Usage>,
    pub notes: Vec<String>,
}

pub struct Band {
    pub plan: usize,
    pub name: String,
    pub unit: Unit,
    pub notes: Vec<String>,
    pub segments: Vec<Segment>,
}

pub struct BandPlans {
    pub plans: Vec<Plan>,
    pub bands: Vec<Band>,
}

/// What a band plan says about one frequency.
pub struct Match<'a> {
    pub plan: &'a Plan,
    pub band: &'a Band,
    pub segments: Vec<&'a Segment>,
    /// When no segment contains the frequency: the segments either side of it.
    pub between: (Option<&'a Segment>, Option<&'a Segment>),
}

impl Segment {
    /// The maximum bandwidth in Hz, when the plan gives a number.
    pub fn bandwidth_hz(&self) -> Option<f64> {
        let mut parts = self.bandwidth.split_whitespace();
        let value: f64 = parts.next()?.parse().ok()?;
        let unit = Unit::from_suffix(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(value * unit.factor())
    }

    /// How far from a single listed frequency still counts as "on" it.
    fn tolerance(&self) -> f64 {
        match self.bandwidth_hz() {
            Some(bw) => bw / 2.0,
            None if self.lo < 30e6 => 1e3,
            None => 5e3,
        }
    }

    pub fn contains(&self, hz: f64) -> bool {
        if self.lo == self.hi {
            (hz - self.lo).abs() <= self.tolerance()
        } else {
            self.lo <= hz && hz <= self.hi
        }
    }

    /// True if the usage line refers to (a range including) `hz`.
    pub fn usage_matches(&self, usage: &Usage, hz: f64) -> bool {
        match usage.range {
            Some((a, b)) if a == b => (hz - a).abs() <= self.tolerance(),
            Some((a, b)) => a <= hz && hz <= b,
            None => false,
        }
    }

    pub fn label(&self, unit: Unit) -> String {
        if self.lo == self.hi {
            format!("{} {unit}", format_in(self.lo, unit))
        } else {
            format!(
                "{} - {} {unit}",
                format_in(self.lo, unit),
                format_in(self.hi, unit)
            )
        }
    }
}

impl Band {
    pub fn lo(&self) -> f64 {
        self.segments
            .iter()
            .map(|s| s.lo)
            .fold(f64::INFINITY, f64::min)
    }

    pub fn hi(&self) -> f64 {
        self.segments
            .iter()
            .map(|s| s.hi)
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

impl BandPlans {
    pub fn load() -> BandPlans {
        parse(BAND_PLANS).unwrap_or_else(|e| panic!("embedded band plan data: {e}"))
    }

    pub fn lookup(&self, hz: f64) -> Option<Match<'_>> {
        let band = self.bands.iter().find(|b| {
            let tol = b
                .segments
                .iter()
                .map(|s| if s.lo == s.hi { s.tolerance() } else { 0.0 })
                .fold(0.0, f64::max);
            b.lo() - tol <= hz && hz <= b.hi() + tol
        })?;
        let segments: Vec<&Segment> = band.segments.iter().filter(|s| s.contains(hz)).collect();
        let mut between = (None, None);
        if segments.is_empty() {
            between.0 = band
                .segments
                .iter()
                .filter(|s| s.hi < hz)
                .max_by(|a, b| a.hi.total_cmp(&b.hi));
            between.1 = band
                .segments
                .iter()
                .filter(|s| s.lo > hz)
                .min_by(|a, b| a.lo.total_cmp(&b.lo));
        }
        Some(Match {
            plan: &self.plans[band.plan],
            band,
            segments,
            between,
        })
    }
}

fn parse(text: &str) -> Result<BandPlans, String> {
    let mut plans: Vec<Plan> = Vec::new();
    let mut bands: Vec<Band> = Vec::new();

    for (n, raw) in text.lines().enumerate() {
        let err = |msg: &str| format!("line {}: {msg}: {raw:?}", n + 1);
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with(char::is_whitespace);
        let line = line.trim();

        if indented {
            let seg = bands
                .last_mut()
                .and_then(|b| b.segments.last_mut())
                .ok_or_else(|| err("usage without a segment"))?;
            if let Some(note) = line.strip_prefix("note:") {
                seg.notes.push(note.trim().to_string());
            } else {
                let unit = bands.last().map(|b| b.unit).unwrap_or(Unit::MHz);
                let usage = parse_usage(line, unit).ok_or_else(|| err("bad usage line"))?;
                let seg = bands
                    .last_mut()
                    .and_then(|b| b.segments.last_mut())
                    .unwrap();
                let usage = match usage.range {
                    // Ignore numbers that are not frequencies within this segment.
                    Some((a, b))
                        if b < seg.lo - seg.tolerance() || a > seg.hi + seg.tolerance() =>
                    {
                        Usage {
                            range: None,
                            ..usage
                        }
                    }
                    _ => usage,
                };
                seg.usage.push(usage);
            }
        } else if let Some(rest) = line.strip_prefix("plan:") {
            let (title, source) = rest
                .split_once('|')
                .ok_or_else(|| err("expected 'plan: title | source'"))?;
            plans.push(Plan {
                title: title.trim().to_string(),
                source: source.trim().to_string(),
            });
        } else if let Some(rest) = line.strip_prefix("band:") {
            let (name, unit) = rest
                .split_once('|')
                .ok_or_else(|| err("expected 'band: name | unit'"))?;
            let unit = Unit::from_suffix(unit.trim()).ok_or_else(|| err("bad unit"))?;
            if plans.is_empty() {
                return Err(err("band before any plan"));
            }
            bands.push(Band {
                plan: plans.len() - 1,
                name: name.trim().to_string(),
                unit,
                notes: Vec::new(),
                segments: Vec::new(),
            });
        } else if let Some(note) = line.strip_prefix("note:") {
            bands
                .last_mut()
                .ok_or_else(|| err("note before any band"))?
                .notes
                .push(note.trim().to_string());
        } else {
            let band = bands
                .last_mut()
                .ok_or_else(|| err("segment before any band"))?;
            let fields: Vec<&str> = line.split('|').map(str::trim).collect();
            if fields.len() != 3 {
                return Err(err("expected 'lo - hi | bandwidth | mode'"));
            }
            let (lo, hi) = match fields[0].split_once(" - ") {
                Some((a, b)) => (parse_num(a), parse_num(b)),
                None => (parse_num(fields[0]), parse_num(fields[0])),
            };
            let (Some(lo), Some(hi)) = (lo, hi) else {
                return Err(err("bad frequency range"));
            };
            if lo > hi {
                return Err(err("range is reversed"));
            }
            let f = band.unit.factor();
            band.segments.push(Segment {
                lo: lo * f,
                hi: hi * f,
                bandwidth: fields[1].to_string(),
                mode: fields[2].to_string(),
                usage: Vec::new(),
                notes: Vec::new(),
            });
        }
    }

    if let Some(b) = bands.iter().find(|b| b.segments.is_empty()) {
        return Err(format!("band {} has no segments", b.name));
    }
    Ok(BandPlans { plans, bands })
}

fn parse_num(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    s.parse().ok()
}

/// Parses a usage line, taking an explicit "[lo-hi]" prefix or else a
/// frequency or range at the start of the text.
fn parse_usage(line: &str, unit: Unit) -> Option<Usage> {
    if let Some(rest) = line.strip_prefix('[') {
        let (range, text) = rest.split_once(']')?;
        let range = match range.split_once('-') {
            Some((a, b)) => (parse_num(a)?, parse_num(b)?),
            None => (parse_num(range)?, parse_num(range)?),
        };
        let f = unit.factor();
        return Some(Usage {
            text: text.trim().to_string(),
            range: Some((range.0 * f, range.1 * f)),
        });
    }
    Some(Usage {
        text: line.to_string(),
        range: leading_range(line, unit),
    })
}

/// Reads a number made of digits and dots from the start of `s`.
fn take_number(s: &str) -> Option<(&str, &str)> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let num = s[..end].trim_end_matches('.');
    if num.is_empty() || !num.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some((num, &s[num.len()..]))
}

/// Reads a "kHz"/"MHz" word from the start of `s`.
fn take_unit(s: &str) -> Option<(Unit, &str)> {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(s.len());
    match Unit::from_suffix(&s[..end]) {
        Some(u) if end >= 2 => Some((u, &s[end..])),
        _ => None,
    }
}

/// The frequency or range a usage line starts with, in Hz: "3690 kHz - ...",
/// "14195 ±5 kHz - ...", "144.500 ...", "50.310 - 320 ..." (shorthand for
/// 50.310 - 50.320), "2304 - 2306 ...".
fn leading_range(line: &str, unit: Unit) -> Option<(f64, f64)> {
    let (n1, rest) = take_number(line)?;
    // The number must stand alone, not start a word such as "8x25".
    if !(rest.is_empty() || rest.starts_with([' ', ':', ','])) {
        return None;
    }
    let lo: f64 = n1.parse().ok()?;

    if let Some((u, _)) = take_unit(rest) {
        // "3690 kHz - SSB QRP ...": a single frequency with its own unit.
        return Some((lo * u.factor(), lo * u.factor()));
    }

    let rest = rest.trim_start();
    if let Some(r) = rest.strip_prefix('±') {
        let (d, r) = take_number(r.trim_start())?;
        let d: f64 = d.parse().ok()?;
        let u = take_unit(r).map_or(unit, |(u, _)| u);
        return Some(((lo - d) * u.factor(), (lo + d) * u.factor()));
    }

    let after_dash = rest.strip_prefix('-').or_else(|| rest.strip_prefix('–'));
    let f = unit.factor();
    let Some(r) = after_dash else {
        return Some((lo * f, lo * f));
    };
    let Some((n2, r)) = take_number(r.trim_start()) else {
        return Some((lo * f, lo * f));
    };
    // Shorthand: "50.310 - 320" means 50.310 - 50.320 (the second number
    // replaces the last decimals of the first).
    let n2 = match n1.split_once('.') {
        Some((_, frac)) if !n2.contains('.') && n2.len() <= frac.len() => {
            format!("{}{n2}", &n1[..n1.len() - n2.len()])
        }
        _ => n2.to_string(),
    };
    let hi: f64 = n2.parse().ok()?;
    if hi < lo {
        return Some((lo * f, lo * f));
    }
    let u = take_unit(r).map_or(unit, |(u, _)| u);
    Some((lo * u.factor(), hi * u.factor()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_parses() {
        let bp = BandPlans::load();
        assert_eq!(bp.plans.len(), 5);
        assert!(bp.bands.len() >= 20);
        for b in &bp.bands {
            for s in &b.segments {
                assert!(b.unit == Unit::KHz || b.unit == Unit::MHz);
                assert!(s.lo <= s.hi, "{}", b.name);
            }
        }
    }

    #[test]
    fn leading_ranges() {
        let k = Unit::KHz;
        let m = Unit::MHz;
        assert_eq!(
            leading_range("3690 kHz - SSB QRP Centre of Activity", k),
            Some((3690e3, 3690e3))
        );
        assert_eq!(
            leading_range("14195 ±5 kHz - Priority for DX-peditions", k),
            Some((14190e3, 14200e3))
        );
        let (a, b) = leading_range("50.310 - 320 EME centre of activity", m).unwrap();
        assert!((a - 50.31e6).abs() < 1.0 && (b - 50.32e6).abs() < 1.0);
        let (a, b) = leading_range("51.810 - 990 FM/DV repeaters", m).unwrap();
        assert!((a - 51.81e6).abs() < 1.0 && (b - 51.99e6).abs() < 1.0);
        assert_eq!(
            leading_range("2304 - 2306 Narrow band segment", m),
            Some((2304e6, 2306e6))
        );
        assert_eq!(
            leading_range("144.600 Data Centre of activity", m),
            Some((144.6e6, 144.6e6))
        );
        assert_eq!(leading_range("Digimodes", k), None);
        assert_eq!(leading_range("8x25 kHz channels", m), None);
    }

    fn usage_at(hz: f64) -> Vec<String> {
        let bp = BandPlans::load();
        let m = bp.lookup(hz).expect("in a band plan");
        let mut out = Vec::new();
        for s in m.segments {
            for u in &s.usage {
                if s.usage_matches(u, hz) {
                    out.push(u.text.clone());
                }
            }
        }
        out
    }

    #[test]
    fn hf_80m() {
        let bp = BandPlans::load();
        let m = bp.lookup(3660e3).unwrap();
        assert_eq!(m.band.name, "80 m (3.5 MHz)");
        assert_eq!(m.segments.len(), 1);
        let s = m.segments[0];
        assert_eq!(s.label(Unit::KHz), "3650 - 3700 kHz");
        assert_eq!(s.bandwidth, "2700 Hz");
        assert_eq!(s.mode, "All modes");
        assert_eq!(s.usage[0].text, "3690 kHz - SSB QRP Centre of Activity");
        assert!(usage_at(3660e3).is_empty());
        assert_eq!(
            usage_at(3690e3),
            vec!["3690 kHz - SSB QRP Centre of Activity"]
        );
    }

    #[test]
    fn overlapping_segments() {
        let bp = BandPlans::load();
        assert_eq!(bp.lookup(3610e3).unwrap().segments.len(), 2);
        assert_eq!(bp.lookup(50.55e6).unwrap().segments.len(), 2);
    }

    #[test]
    fn vhf_marks() {
        assert_eq!(
            usage_at(144.6e6),
            vec!["144.600 Data Centre of activity (MGM, RTTY, ...)"]
        );
        assert_eq!(usage_at(145.5e6), vec!["145.500 FM calling"]);
        assert_eq!(
            usage_at(50.315e6),
            vec!["50.310 - 320 EME centre of activity"]
        );
        assert_eq!(
            usage_at(14197e3),
            vec!["14195 ±5 kHz - Priority for DX-peditions"]
        );
    }

    #[test]
    fn single_frequency_and_gaps() {
        let bp = BandPlans::load();
        let m = bp.lookup(29.6e6).unwrap();
        assert_eq!(m.segments[0].usage[0].text, "FM Calling channel");
        let m = bp.lookup(144.97e6).unwrap();
        assert!(m.segments.is_empty());
        assert!((m.between.0.unwrap().hi - 144.9625e6).abs() < 1.0);
        assert!((m.between.1.unwrap().lo - 144.975e6).abs() < 1.0);
        assert!(bp.lookup(100e6).is_none());
    }
}

#[cfg(test)]
mod audit {
    use super::*;

    /// Every usage line that starts with a digit should resolve to a range
    /// inside its segment, or carry an explicit [..] prefix.
    #[test]
    fn numeric_usage_lines_resolve() {
        let bp = BandPlans::load();
        let mut bad = Vec::new();
        for b in &bp.bands {
            for s in &b.segments {
                for u in &s.usage {
                    if u.text.starts_with(|c: char| c.is_ascii_digit()) && u.range.is_none() {
                        bad.push(format!("{}: {}", b.name, u.text));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "unresolved usage lines:\n{}",
            bad.join("\n")
        );
    }
}
