//! q_freq: look up the Irish radio frequency allocation for a frequency,
//! according to ComReg's "Radio Frequency Plan for Ireland" (24/105R2).

mod bandplan;
mod freq;
mod plan;

use std::io::IsTerminal;
use std::process::ExitCode;

use bandplan::BandPlans;
use freq::{Query, Unit, format_in, parse_queries};
use plan::{Band, Plan, Row, SOURCE};

const USAGE: &str = "\
Usage: q_freq [OPTIONS] <FREQUENCY>...

Shows the frequency allocation in Ireland for the given frequency, from
ComReg's Radio Frequency Plan for Ireland (document 24/105R2). In an amateur
band it also shows the IARU Region 1 band plan (or the Irish 8 m / 5 m plan):
segment, maximum bandwidth, preferred mode and usage.

FREQUENCY is a number with an optional unit, with or without a space:
  Hz, k/kHz, M/MHz, G/GHz (case-insensitive, so Mhz and KHZ work too).
  A number without a unit is taken as MHz.

Examples:
  q_freq 144.6MHz
  q_freq 7.1 M
  q_freq 433.92            (assumed MHz)
  q_freq 2.4GHz 5.8GHz 868M

Options:
  -s, --short    Only show the summary of the allocation and band plan
  -h, --help     Show this help
  -V, --version  Show the version";

struct Style {
    on: bool,
}

impl Style {
    fn bold(&self, s: &str) -> String {
        if self.on {
            format!("\x1b[1m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }

    fn dim(&self, s: &str) -> String {
        if self.on {
            format!("\x1b[2m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
}

/// Rust ignores SIGPIPE, so `q_freq ... | head` would panic on a closed pipe;
/// restore the default so the process just exits quietly like other tools.
#[cfg(unix)]
fn reset_sigpipe() {
    const SIGPIPE: i32 = 13;
    const SIG_DFL: usize = 0;
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // SAFETY: called once at start-up, before any other threads exist.
    unsafe {
        signal(SIGPIPE, SIG_DFL);
    }
}

#[cfg(not(unix))]
fn reset_sigpipe() {}

fn main() -> ExitCode {
    reset_sigpipe();
    let mut short = false;
    let mut words = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("q_freq {} (data: {SOURCE})", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-s" | "--short" => short = true,
            a if a.starts_with('-')
                && a.len() > 1
                && !a[1..].starts_with(|c: char| c.is_ascii_digit() || c == '.') =>
            {
                eprintln!("q_freq: unknown option '{a}'\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => words.push(arg),
        }
    }

    if words.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    let queries = match parse_queries(&words.join(" ")) {
        Ok(q) => q,
        Err(e) => {
            eprintln!("q_freq: {e}");
            return ExitCode::from(2);
        }
    };

    let style = Style {
        on: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
    };
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(60, 160);

    let plan = Plan::load();
    let band_plans = BandPlans::load();
    let mut ok = true;
    for (n, q) in queries.iter().enumerate() {
        if n > 0 {
            println!();
        }
        if !show_query(&plan, &band_plans, q, short, width, &style) {
            ok = false;
        }
    }

    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn show_query(
    plan: &Plan,
    band_plans: &BandPlans,
    q: &Query,
    short: bool,
    width: usize,
    style: &Style,
) -> bool {
    if q.assumed_unit {
        println!(
            "{}",
            style.dim(&format!("(no unit given for '{}', assuming MHz)", q.text))
        );
    }

    let shown = format!("{} {}", format_in(q.hz, q.unit), q.unit);
    let bands = plan.lookup(q.hz);
    if bands.is_empty() {
        let hi = plan.highest() as f64;
        let hi_unit = Unit::natural_for(hi);
        eprintln!(
            "q_freq: {shown} is outside the plan, which covers up to {} {hi_unit}",
            format_in(hi, hi_unit)
        );
        return false;
    }

    if bands.len() > 1 {
        println!("{shown} is exactly on the edge between two bands.");
    }

    for (n, band) in bands.iter().enumerate() {
        if n > 0 {
            println!();
        }
        show_band(&shown, band, short, width, style);
    }

    if let Some(m) = band_plans.lookup(q.hz) {
        println!();
        show_band_plan(q.hz, &m, short, width, style);
    }
    true
}

/// Shows the amateur band plan segment(s) for `hz`. Usage lines that refer
/// to this very frequency are marked with an arrow.
fn show_band_plan(hz: f64, m: &bandplan::Match, short: bool, width: usize, style: &Style) {
    let unit = m.band.unit;
    println!(
        "Amateur band plan: {}  {}",
        style.bold(&m.band.name),
        style.dim(&format!("[{}]", m.plan.title))
    );

    if m.segments.is_empty() {
        let near: Vec<String> = [m.between.0, m.between.1]
            .iter()
            .flatten()
            .map(|s| s.label(unit))
            .collect();
        print_field(
            "Segment:",
            &[format!("none: between the segments {}", near.join(" and "))],
            2,
            18,
            width,
            style,
        );
    }

    for (n, seg) in m.segments.iter().enumerate() {
        let marked: Vec<bool> = seg.usage.iter().map(|u| seg.usage_matches(u, hz)).collect();
        let any_marked = marked.iter().any(|&x| x);
        let usage: Vec<String> = seg
            .usage
            .iter()
            .zip(&marked)
            // Short output keeps the lines about this frequency and the
            // general ones, but not those about other frequencies.
            .filter(|(u, mk)| !short || **mk || u.range.is_none())
            .map(|(u, &mk)| match (any_marked, mk) {
                (true, true) => style.bold(&format!("▶ {}", u.text)),
                (true, false) => format!("  {}", u.text),
                _ => u.text.clone(),
            })
            .collect();
        let bandwidth = if seg.bandwidth.is_empty() {
            "not specified"
        } else {
            &seg.bandwidth
        };
        let mode = if seg.mode.is_empty() { "-" } else { &seg.mode };

        if short {
            let mut items = vec![format!(
                "{}: {mode}, max bandwidth {bandwidth}",
                seg.label(unit)
            )];
            items.extend(usage);
            print_field("Segment:", &items, 2, 18, width, style);
            continue;
        }

        if n > 0 {
            println!();
        }
        print_field("Segment:", &[seg.label(unit)], 2, 18, width, style);
        print_field(
            "Max bandwidth:",
            &[bandwidth.to_string()],
            2,
            18,
            width,
            style,
        );
        print_field("Mode:", &[mode.to_string()], 2, 18, width, style);
        if !usage.is_empty() {
            print_field("Usage:", &usage, 2, 18, width, style);
        }
        if !seg.notes.is_empty() {
            print_field("Note:", &seg.notes, 2, 18, width, style);
        }
    }

    if !short && !m.band.notes.is_empty() {
        println!();
        print_field("Band notes:", &m.band.notes, 2, 18, width, style);
    }
    if !short {
        let source = format!("ham_band_plans/{}", m.plan.source);
        print_field("Source:", &[source], 2, 18, width, style);
    }
}

fn show_band(shown: &str, band: &Band, short: bool, width: usize, style: &Style) {
    let page = match band.page {
        Some(p) => format!("page {p}"),
        None => format!("PDF page {}", band.pdf_page),
    };
    println!(
        "{shown} is in the band {}  {}",
        style.bold(&band.label()),
        style.dim(&format!("[ComReg 24/105R2, {page}]"))
    );

    let summary = |cells: &mut dyn Iterator<Item = &String>| {
        let mut seen: Vec<String> = Vec::new();
        for cell in cells {
            let (text, notes) = split_footnotes(cell);
            let mut entries: Vec<String> = text
                .split("\nIRL")
                .enumerate()
                .map(|(i, t)| {
                    if i == 0 {
                        join_lines(t)
                    } else {
                        join_lines(&format!("IRL{t}"))
                    }
                })
                .collect();
            // The Irish footnote IRL1 marks short range devices: real national usage.
            entries.extend(
                notes
                    .iter()
                    .filter(|n| n.starts_with("IRL"))
                    .map(|n| irl_label(n)),
            );
            for t in entries {
                if !t.is_empty() && !seen.contains(&t) {
                    seen.push(t);
                }
            }
        }
        if seen.is_empty() {
            "-".to_string()
        } else {
            seen.join("; ")
        }
    };
    let itu = summary(&mut band.rows.iter().map(|r| &r.itu));
    let national = summary(&mut band.rows.iter().map(|r| &r.national));
    print_field("ITU allocation:", &[itu], 2, 18, width, style);
    print_field("National usage:", &[national], 2, 18, width, style);

    if short {
        return;
    }

    let mut itu_notes: Vec<String> = Vec::new();
    let mut eu_notes: Vec<String> = Vec::new();
    let mut irl_notes: Vec<String> = Vec::new();

    for row in &band.rows {
        let fields = row_fields(row);
        let mut printable = Vec::new();
        for (label, cell) in fields {
            let (text, notes) = split_footnotes(cell);
            for n in notes {
                let list = if n.starts_with("ECA") {
                    &mut eu_notes
                } else if n.starts_with("IRL") {
                    &mut irl_notes
                } else {
                    &mut itu_notes
                };
                if !list.contains(&n) {
                    list.push(n);
                }
            }
            let items = cell_items(&text);
            if !items.is_empty() {
                printable.push((label, items));
            }
        }
        if printable.is_empty() {
            continue;
        }
        println!();
        for (label, items) in printable {
            print_field(label, &items, 4, 14, width, style);
        }
    }

    let mut parts = Vec::new();
    if !itu_notes.is_empty() {
        parts.push(format!("ITU {}", itu_notes.join(", ")));
    }
    if !eu_notes.is_empty() {
        parts.push(format!("European {}", eu_notes.join(", ")));
    }
    if !irl_notes.is_empty() {
        let irl: Vec<String> = irl_notes.iter().map(|n| irl_label(n)).collect();
        parts.push(format!("Irish {}", irl.join(", ")));
    }
    if !parts.is_empty() {
        println!();
        print_field("Footnotes:", &parts, 2, 18, width, style);
    }
}

fn row_fields(row: &Row) -> [(&'static str, &str); 6] {
    [
        ("ITU:", &row.itu),
        ("European:", &row.european),
        ("National:", &row.national),
        ("Legislation:", &row.legislation),
        ("CEPT:", &row.cept),
        ("Notes:", &row.notes),
    ]
}

/// Prints `label` followed by `items`, one per line, wrapped to `width`.
fn print_field(
    label: &str,
    items: &[String],
    indent: usize,
    label_width: usize,
    width: usize,
    style: &Style,
) {
    let pad = indent + label_width;
    let mut first = true;
    for item in items {
        for (k, line) in wrap(item, width.saturating_sub(pad).max(20))
            .iter()
            .enumerate()
        {
            if first {
                let l = format!("{label:<label_width$}");
                println!("{:indent$}{}{line}", "", style.bold(&l));
                first = false;
            } else if k == 0 {
                println!("{:pad$}{line}", "");
            } else {
                // Continuation of a wrapped item.
                println!("{:pad$}  {line}", "");
            }
        }
    }
}

/// Word-wraps `text` to `width` columns, keeping its leading indentation on
/// the first line (used to align band plan usage lines with the marked one).
fn wrap(text: &str, width: usize) -> Vec<String> {
    let indent = &text[..text.len() - text.trim_start().len()];
    let mut lines = Vec::new();
    let mut cur = indent.to_string();
    let mut has_words = false;
    for word in text.split_whitespace() {
        if has_words && cur.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
            has_words = false;
        }
        if has_words {
            cur.push(' ');
        }
        cur.push_str(word);
        has_words = true;
    }
    if has_words {
        lines.push(cur);
    }
    lines
}

/// Describes an Irish footnote; IRL1 is the only one the plan uses.
fn irl_label(note: &str) -> String {
    if note == "IRL1" {
        "IRL1 (short range devices, see ComReg 02/71R)".to_string()
    } else {
        note.to_string()
    }
}

/// A footnote reference: ITU "5.211", "5.317A"; European "ECA36"; Irish "IRL1".
fn is_footnote(word: &str) -> bool {
    let word = word.trim_end_matches(',');
    if let Some(rest) = word.strip_prefix("5.") {
        let digits = rest.trim_end_matches(|c: char| c.is_ascii_uppercase());
        return !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    }
    for prefix in ["ECA", "IRL"] {
        if let Some(rest) = word.strip_prefix(prefix) {
            let digits = rest.trim_end_matches(|c: char| c.is_ascii_uppercase());
            return !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

/// Separates lines made up only of footnote references from the rest of a cell.
fn split_footnotes(cell: &str) -> (String, Vec<String>) {
    let mut text = Vec::new();
    let mut notes = Vec::new();
    for line in cell.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if !words.is_empty() && words.iter().all(|w| is_footnote(w)) {
            notes.extend(words.iter().map(|w| w.trim_end_matches(',').to_string()));
        } else {
            text.push(line);
        }
    }
    (text.join("\n"), notes)
}

/// Joins the line fragments of a table cell back into text. A line ending in
/// a hyphen attached to a word ("T/R 25-" + "08") is joined without a space.
fn join_lines(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !out.is_empty() {
            let glue = out.ends_with('-') && !out.ends_with(" -") && !out.ends_with("--");
            if !glue {
                out.push(' ');
            }
        }
        out.push_str(line);
    }
    out
}

/// Lines that start a new entry in a cell listing several documents.
fn starts_item(line: &str, prev: &str) -> bool {
    const STARTERS: [&str; 12] = [
        "S.I.",
        "SI ",
        "National Legislation",
        "European Legislation",
        "National & European",
        "Decision ",
        "Commission ",
        "ERC/",
        "ECC/",
        "Recommendation ",
        "See ",
        "ComReg document",
    ];
    if STARTERS.iter().any(|s| line.starts_with(s)) {
        return true;
    }
    // A bare EU act, e.g. "(EU) 2022/173", unless it completes "Decision".
    if line.starts_with("(EU) ") && !prev.ends_with("Decision") {
        return true;
    }
    // ComReg document numbers such as "02/12R (as revised)" in a list.
    let is_doc_number = line.len() > 5
        && line.as_bytes()[..2].iter().all(u8::is_ascii_digit)
        && line.as_bytes()[2] == b'/'
        && line.as_bytes()[3].is_ascii_digit();
    let prev_lower = prev.to_ascii_lowercase();
    is_doc_number
        && !(prev_lower.ends_with("document")
            || prev_lower.ends_with("documents")
            || prev_lower.ends_with("and"))
}

/// Splits a cell into entries (e.g. one per piece of legislation). A heading
/// ending in ':' keeps its first entry on the same line.
fn cell_items(text: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut depth: i32 = 0;
    let mut prev = String::new();
    let mut after_heading = false;

    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // "European Legislation" is a heading even without its colon.
        let line = if line.ends_with("Legislation") {
            format!("{line}:")
        } else {
            line.to_string()
        };
        let line = line.as_str();
        let new_item = !cur.is_empty() && depth <= 0 && !after_heading && starts_item(line, &prev);
        if new_item {
            items.push(join_lines(&cur));
            cur.clear();
        }
        cur.push_str(line);
        cur.push('\n');
        depth += line.matches('(').count() as i32 - line.matches(')').count() as i32;
        after_heading = line.ends_with(':');
        prev = line.to_string();
    }
    if !cur.is_empty() {
        items.push(join_lines(&cur));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnotes() {
        assert!(is_footnote("5.211"));
        assert!(is_footnote("5.317A"));
        assert!(is_footnote("ECA36"));
        assert!(is_footnote("IRL1"));
        assert!(!is_footnote("5.x"));
        assert!(!is_footnote("AMATEUR"));
        let (t, n) = split_footnotes("AMATEUR\n5.282 5.283\nECA36");
        assert_eq!(t, "AMATEUR");
        assert_eq!(n, vec!["5.282", "5.283", "ECA36"]);
    }

    #[test]
    fn joining() {
        assert_eq!(
            join_lines("Recommendation T/R 25-\n08"),
            "Recommendation T/R 25-08"
        );
        assert_eq!(
            join_lines("MOBILE except\naeronautical mobile (R)"),
            "MOBILE except aeronautical mobile (R)"
        );
    }

    #[test]
    fn items() {
        let it = cell_items(
            "National Legislation:\nS.I. 251 of 2012\nS.I. 34 of 2014\nEuropean Legislation\nDecision 2009/766/EC (as\namended by Decision\n2011/251/EU)",
        );
        assert_eq!(
            it,
            vec![
                "National Legislation: S.I. 251 of 2012",
                "S.I. 34 of 2014",
                "European Legislation: Decision 2009/766/EC (as amended by Decision 2011/251/EU)",
            ]
        );
        let it = cell_items("ComReg documents:\n00/07aR (as revised)\n02/12R (as revised)");
        assert_eq!(
            it,
            vec![
                "ComReg documents: 00/07aR (as revised)",
                "02/12R (as revised)"
            ]
        );
        let it = cell_items("See ComReg document\n09/45, as revised");
        assert_eq!(it, vec!["See ComReg document 09/45, as revised"]);
    }
}
