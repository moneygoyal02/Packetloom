//! The text a person reads: sizes, tables and lines.

use std::fmt::Write as _;

/// A count of bytes in binary units, as the window shows it: `512 B`, `16.0 MiB`, `256 MiB`.
pub(crate) fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value < 100.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// Numbers with a thousands separator for a person: `100,000`.
pub(crate) fn count(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// A table whose columns are as wide as their widest cell, with two spaces between them. A
/// column marked as a number is written flush right.
pub(crate) struct Table {
    heads: Vec<(&'static str, bool)>,
    rows: Vec<Vec<String>>,
}

impl Table {
    /// `heads` are the headings, each with whether its column holds numbers.
    pub(crate) fn new(heads: Vec<(&'static str, bool)>) -> Self {
        Self {
            heads,
            rows: Vec::new(),
        }
    }

    pub(crate) fn row(&mut self, cells: Vec<String>) {
        debug_assert_eq!(cells.len(), self.heads.len());
        self.rows.push(cells);
    }

    pub(crate) fn render(&self) -> String {
        let widths: Vec<usize> = self
            .heads
            .iter()
            .enumerate()
            .map(|(column, (head, _))| {
                self.rows
                    .iter()
                    .map(|row| row[column].chars().count())
                    .chain(std::iter::once(head.chars().count()))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let mut text = String::new();
        let heads: Vec<String> = self.heads.iter().map(|(head, _)| (*head).to_owned()).collect();
        self.write_line(&mut text, &heads, &widths);
        for row in &self.rows {
            self.write_line(&mut text, row, &widths);
        }
        text
    }

    fn write_line(&self, text: &mut String, cells: &[String], widths: &[usize]) {
        let last = cells.len().saturating_sub(1);
        for (column, cell) in cells.iter().enumerate() {
            let (_, numeric) = self.heads[column];
            let padding = widths[column].saturating_sub(cell.chars().count());
            if numeric {
                let _ = write!(text, "{}{cell}", " ".repeat(padding));
            } else if column == last {
                // The last column is not padded: no line ends in spaces.
                let _ = write!(text, "{cell}");
            } else {
                let _ = write!(text, "{cell}{}", " ".repeat(padding));
            }
            if column != last {
                text.push_str("  ");
            }
        }
        text.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_written_as_the_window_writes_them() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1024), "1.0 KiB");
        assert_eq!(size(16 * 1024 * 1024), "16.0 MiB");
        assert_eq!(size(256 * 1024 * 1024), "256 MiB");
        assert_eq!(size(1536), "1.5 KiB");
        assert_eq!(size(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn counts_have_a_separator_every_three_digits() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1,000");
        assert_eq!(count(100_000), "100,000");
        assert_eq!(count(1_234_567), "1,234,567");
    }

    #[test]
    fn a_table_lines_its_columns_up_and_ends_no_line_in_spaces() {
        let mut table = Table::new(vec![("id", true), ("state", false), ("name", false)]);
        table.row(vec!["1".to_owned(), "queued".to_owned(), "a.bin".to_owned()]);
        table.row(vec!["12".to_owned(), "downloading".to_owned(), "b".to_owned()]);
        assert_eq!(
            table.render(),
            "id  state        name\n 1  queued       a.bin\n12  downloading  b\n"
        );
        assert!(table.render().lines().all(|line| !line.ends_with(' ')));
    }
}
