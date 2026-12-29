//! Parsing of user-supplied frequencies such as `144.6MHz`, `144.6 Mhz`,
//! `7.1M`, `433k`, `2.4 GHz` or a bare `144.6` (taken as MHz).

use std::fmt;

/// A unit multiplier recognised on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Hz,
    KHz,
    MHz,
    GHz,
    THz,
}

impl Unit {
    pub fn factor(self) -> f64 {
        match self {
            Unit::Hz => 1.0,
            Unit::KHz => 1e3,
            Unit::MHz => 1e6,
            Unit::GHz => 1e9,
            Unit::THz => 1e12,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Unit::Hz => "Hz",
            Unit::KHz => "kHz",
            Unit::MHz => "MHz",
            Unit::GHz => "GHz",
            Unit::THz => "THz",
        }
    }

    /// Parses a unit suffix, case-insensitively, so that the common
    /// misspellings (`Mhz`, `MHZ`, `khz`, `KHz`, `Ghz`...) are all accepted.
    pub fn from_suffix(s: &str) -> Option<Unit> {
        match s.to_ascii_lowercase().as_str() {
            "hz" => Some(Unit::Hz),
            "k" | "khz" => Some(Unit::KHz),
            "m" | "mhz" => Some(Unit::MHz),
            "g" | "ghz" => Some(Unit::GHz),
            "t" | "thz" => Some(Unit::THz),
            _ => None,
        }
    }

    /// Picks the unit the plan itself would use for a frequency of this size.
    pub fn natural_for(hz: f64) -> Unit {
        if hz < 1e3 {
            Unit::Hz
        } else if hz < 1e6 {
            Unit::KHz
        } else if hz < 1e9 {
            Unit::MHz
        } else {
            Unit::GHz
        }
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One frequency requested by the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// The text as typed (normalised whitespace), for messages.
    pub text: String,
    /// Frequency in Hz.
    pub hz: f64,
    /// The unit used to interpret the number.
    pub unit: Unit,
    /// True if no unit was given and MHz was assumed.
    pub assumed_unit: bool,
}

/// Splits command-line text into frequency queries.
///
/// The arguments are joined first, so `144.6 MHz` (two shell words) and
/// `144.6MHz` both work, as does a list such as `144.6M 433.92 MHz 2.4G`.
pub fn parse_queries(input: &str) -> Result<Vec<Query>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut queries = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }

        let start = i;
        while i < chars.len()
            && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',' || chars[i] == '_')
        {
            i += 1;
        }
        let number: String = chars[start..i].iter().collect();

        // Optional whitespace between the number and its unit.
        let mut j = i;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let unit_start = j;
        while j < chars.len() && chars[j].is_alphabetic() {
            j += 1;
        }
        let suffix: String = chars[unit_start..j].iter().collect();

        if number.is_empty() {
            // Not starting with a number: grab the whole word for the message.
            let mut k = start;
            while k < chars.len() && !chars[k].is_whitespace() {
                k += 1;
            }
            let word: String = chars[start..k].iter().collect();
            return Err(format!("'{word}' is not a frequency"));
        }

        let value = parse_number(&number)?;

        let (unit, assumed_unit) = if suffix.is_empty() {
            (Unit::MHz, true)
        } else {
            match Unit::from_suffix(&suffix) {
                Some(u) => (u, false),
                None => {
                    return Err(format!(
                        "unknown unit '{suffix}' in '{number}{suffix}' (use Hz, k/kHz, M/MHz, G/GHz)"
                    ));
                }
            }
        };

        let text = if suffix.is_empty() {
            number.clone()
        } else {
            format!("{number} {suffix}")
        };
        queries.push(Query {
            text,
            hz: value * unit.factor(),
            unit,
            assumed_unit,
        });

        i = if suffix.is_empty() { i } else { j };
        // Anything glued directly onto the token (e.g. "144.6MHz!") is an error.
        if i < chars.len() && !chars[i].is_whitespace() && !chars[i].is_ascii_digit() {
            return Err(format!("unexpected '{}' after '{}'", chars[i], number));
        }
    }

    Ok(queries)
}

fn parse_number(s: &str) -> Result<f64, String> {
    let mut t = s.replace('_', "");
    // Accept a decimal comma ("144,6") as long as there is no decimal point too.
    if t.contains(',') {
        if t.contains('.') || t.matches(',').count() > 1 {
            return Err(format!("'{s}' is not a valid number"));
        }
        t = t.replace(',', ".");
    }
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(v),
        _ => Err(format!("'{s}' is not a valid number")),
    }
}

/// Formats `hz` in `unit` without trailing zeros, e.g. `144.6` or `8.3`.
pub fn format_in(hz: f64, unit: Unit) -> String {
    let v = hz / unit.factor();
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(s: &str) -> Query {
        let q = parse_queries(s).unwrap();
        assert_eq!(q.len(), 1, "{s}");
        q.into_iter().next().unwrap()
    }

    #[test]
    fn units_and_spacing() {
        for s in [
            "144.6MHz",
            "144.6 MHz",
            "144.6Mhz",
            "144.6 mhz",
            "144.6M",
            "144.6 M",
            "144.6m",
            "144600k",
            "144600 kHz",
            "144600KHZ",
            "0.1446G",
            "0.1446 GHz",
            "144600000Hz",
            "144,6 MHz",
        ] {
            let q = one(s);
            assert!((q.hz - 144.6e6).abs() < 1e-3, "{s} -> {}", q.hz);
            assert!(!q.assumed_unit, "{s}");
        }
    }

    #[test]
    fn bare_number_is_mhz() {
        let q = one("144.6");
        assert_eq!(q.hz, 144.6e6);
        assert!(q.assumed_unit);
    }

    #[test]
    fn multiple() {
        let q = parse_queries("144.6 MHz 433.92 2.4G 7100k").unwrap();
        let hz: Vec<f64> = q.iter().map(|q| q.hz).collect();
        assert_eq!(hz, vec![144.6e6, 433.92e6, 2.4e9, 7.1e6]);
        assert_eq!(
            q.iter().map(|q| q.assumed_unit).collect::<Vec<_>>(),
            vec![false, true, false, false]
        );
    }

    #[test]
    fn errors() {
        assert!(parse_queries("144.6 MegaHz").is_err());
        assert!(parse_queries("MHz").is_err());
        assert!(parse_queries("1.2.3 MHz").is_err());
        assert!(parse_queries("144.6MHz!").is_err());
    }

    #[test]
    fn formatting() {
        assert_eq!(format_in(144.6e6, Unit::MHz), "144.6");
        assert_eq!(format_in(8300.0, Unit::KHz), "8.3");
        assert_eq!(format_in(146e6, Unit::MHz), "146");
    }
}
