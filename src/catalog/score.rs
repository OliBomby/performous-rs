use std::fmt::Write;

// The message catalogs never installed localized numeric punctuation.
// Both the score table and the L presentation use the classic grouping.
pub(crate) const NUMBERS: Grouping = Grouping {
    sizes: &[],
    separator: ",",
};

pub(crate) struct Grouping {
    sizes: &'static [u8],
    separator: &'static str,
}

impl Grouping {
    pub(crate) fn score_column(&self, out: &mut String, points: u32) {
        out.clear();
        write!(out, "{points}").unwrap();
        self.group_digits(out);
        let padding = 10_usize.saturating_sub(out.len());
        out.insert_str(0, &"          "[..padding]);
    }

    pub(crate) fn group_digits(&self, out: &mut String) {
        // numpunct lists sizes from the units digit. The final group
        // repeats, unless it ends in zero or CHAR_MAX.
        if let Some(last) = self.sizes.last() {
            let mut end = out.len();
            for &size in self.sizes.iter().chain(std::iter::repeat(last)) {
                let size = usize::from(size);
                if size == 0 || size >= end {
                    break;
                }
                end -= size;
                out.insert_str(end, self.separator);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_column_pads_after_grouping_and_reuses_the_buffer() {
        let mut text = String::new();
        for (sizes, points, expected) in [
            (&[][..], 5000, "      5000"),
            (&[3], 5000, "     5,000"),
            (&[3], 1000, "     1,000"),
            (&[3], 999, "       999"),
            (&[3, 2], 12345678, "1,23,45,678"),
            (&[3, 127], 12345678, " 12345,678"),
            (&[3, 0], 12345678, " 12345,678"),
            (&[3], u32::MAX, "4,294,967,295"),
        ] {
            let grouping = Grouping {
                sizes,
                separator: ",",
            };
            grouping.score_column(&mut text, points);
            assert_eq!(text, expected);
        }
    }
}
