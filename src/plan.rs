//! The frequency allocation table, extracted from ComReg document 24/105R2
//! ("Radio Frequency Plan for Ireland") by `tools/extract_plan.py` and
//! embedded into the binary.

use serde::Deserialize;

use crate::freq::{Unit, format_in};

pub const SOURCE: &str = "ComReg 24/105R2, Radio Frequency Plan for Ireland (18 December 2026)";

static BANDS_JSON: &str = include_str!("../data/bands.json");

/// One row of a band's table: the columns after "Frequency Band".
#[derive(Debug, Deserialize)]
#[serde(from = "[String; 6]")]
pub struct Row {
    pub itu: String,
    pub european: String,
    pub national: String,
    pub legislation: String,
    pub cept: String,
    pub notes: String,
}

impl From<[String; 6]> for Row {
    fn from(c: [String; 6]) -> Self {
        let [itu, european, national, legislation, cept, notes] = c;
        Row {
            itu,
            european,
            national,
            legislation,
            cept,
            notes,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Band {
    /// Lower edge, Hz.
    pub lo: u64,
    /// Upper edge, Hz.
    pub hi: u64,
    /// Unit the plan uses for this band ("kHz", "MHz" or "GHz").
    pub unit: String,
    /// Page number as printed in the document.
    pub page: Option<u32>,
    /// Page number in the PDF file.
    pub pdf_page: u32,
    pub rows: Vec<Row>,
}

impl Band {
    pub fn unit(&self) -> Unit {
        Unit::from_suffix(&self.unit).unwrap_or(Unit::MHz)
    }

    /// The band as the plan writes it, e.g. "144 - 146 MHz".
    pub fn label(&self) -> String {
        let u = self.unit();
        format!(
            "{} - {} {}",
            format_in(self.lo as f64, u),
            format_in(self.hi as f64, u),
            u
        )
    }
}

pub struct Plan {
    pub bands: Vec<Band>,
}

impl Plan {
    pub fn load() -> Plan {
        let mut bands: Vec<Band> =
            serde_json::from_str(BANDS_JSON).expect("embedded band table is valid JSON");
        bands.sort_by_key(|b| b.lo);
        Plan { bands }
    }

    #[cfg(test)]
    pub fn lowest(&self) -> u64 {
        self.bands.first().map_or(0, |b| b.lo)
    }

    pub fn highest(&self) -> u64 {
        self.bands.last().map_or(0, |b| b.hi)
    }

    /// The bands containing `hz`. A frequency on the boundary between two
    /// bands belongs to both, so up to two bands are returned.
    pub fn lookup(&self, hz: f64) -> Vec<&Band> {
        self.bands
            .iter()
            .filter(|b| b.lo as f64 <= hz && hz <= b.hi as f64)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_contiguous() {
        let plan = Plan::load();
        assert!(plan.bands.len() > 500);
        assert_eq!(plan.lowest(), 0);
        assert_eq!(plan.highest(), 3_000_000_000_000);
        for w in plan.bands.windows(2) {
            assert_eq!(w[0].hi, w[1].lo, "gap after {}", w[0].label());
        }
        for b in &plan.bands {
            assert!(b.lo < b.hi, "{}", b.label());
            assert!(!b.rows.is_empty(), "{}", b.label());
        }
    }

    #[test]
    fn two_metre_band() {
        let plan = Plan::load();
        let found = plan.lookup(144.6e6);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label(), "144 - 146 MHz");
        assert_eq!(found[0].rows[0].national, "Amateur (Primary)");
    }

    #[test]
    fn band_edge_returns_both() {
        let plan = Plan::load();
        let found: Vec<String> = plan.lookup(144e6).iter().map(|b| b.label()).collect();
        assert_eq!(found, vec!["143.65 - 144 MHz", "144 - 146 MHz"]);
    }
}
