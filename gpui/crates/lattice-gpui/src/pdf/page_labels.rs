//! The page labels a PDF carries (`/PageLabels`, which hyperref writes): a
//! thesis's front matter reads i, ii, iv and its body starts again at 1, so
//! the toolbar shows "iv (4 / 120)" and a typed page is looked up by label
//! before it is taken as a position.

/// The labels of one document, by 0-based page index. Empty when the PDF has
/// none worth showing, so such a PDF reads and types as it always did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageLabels(Vec<String>);

impl PageLabels {
    /// From what PDFium reports for each page in order, `None` or empty where
    /// a page has no label. Labels that only repeat the page's position
    /// (1, 2, 3, ...) add nothing to "4 / 120" and are dropped, so a PDF
    /// numbering its pages the plain way keeps the plain toolbar.
    pub fn new(raw: Vec<Option<String>>) -> Self {
        let plain = raw.iter().enumerate().all(|(index, label)| {
            label
                .as_deref()
                .is_none_or(|label| label.is_empty() || label == (index + 1).to_string())
        });
        if plain {
            return Self::default();
        }
        Self(raw.into_iter().map(Option::unwrap_or_default).collect())
    }

    /// Whether any page has a label to show.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The label of page `index`, when it has one.
    pub fn get(&self, index: usize) -> Option<&str> {
        self.0
            .get(index)
            .map(String::as_str)
            .filter(|label| !label.is_empty())
    }

    /// What names page `index` to the writer: its label, else its number.
    pub fn name(&self, index: usize) -> String {
        self.get(index)
            .map_or_else(|| (index + 1).to_string(), str::to_owned)
    }

    /// The page a typed value means: the first page whose label is exactly
    /// `typed`, else the page at that position (1-based), clamped to the
    /// document as a typed page always was. `None` when it is neither.
    pub fn resolve(&self, typed: &str, count: usize) -> Option<usize> {
        let typed = typed.trim();
        if let Some(index) = self.0.iter().position(|label| label == typed)
            && !typed.is_empty()
        {
            return Some(index);
        }
        let position = typed.parse::<usize>().ok()?;
        Some(position.clamp(1, count.max(1)) - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thesis as hyperref writes it: front matter i–iv, body from 1.
    fn thesis() -> PageLabels {
        PageLabels::new(
            ["i", "ii", "iii", "iv", "1", "2", "3"]
                .map(|label| Some(label.to_owned()))
                .into(),
        )
    }

    #[test]
    fn a_label_is_found_before_a_position() {
        let labels = thesis();
        assert_eq!(labels.resolve("iv", 7), Some(3));
        // "2" is the sixth page's label, though it is also the second page.
        assert_eq!(labels.resolve("2", 7), Some(5));
    }

    #[test]
    fn a_number_without_a_label_is_a_position() {
        let labels = thesis();
        assert_eq!(labels.resolve("7", 7), Some(6));
        assert_eq!(labels.resolve("40", 7), Some(6));
        assert_eq!(labels.resolve("0", 7), Some(0));
        assert_eq!(labels.resolve("xx", 7), None);
        assert_eq!(labels.resolve("", 7), None);
    }

    #[test]
    fn labels_name_pages_and_fall_back_to_the_number() {
        let labels = thesis();
        assert_eq!(labels.name(3), "iv");
        assert_eq!(labels.name(4), "1");
        assert_eq!(labels.name(9), "10");
        assert_eq!(PageLabels::default().name(3), "4");
    }

    #[test]
    fn a_pdf_without_useful_labels_has_none() {
        assert!(PageLabels::new(vec![None, None, None]).is_empty());
        assert!(PageLabels::new(Vec::new()).is_empty());
        let counted = ["1", "2", "3"].map(|label| Some(label.to_owned()));
        assert!(PageLabels::new(counted.into()).is_empty());
        assert_eq!(PageLabels::default().resolve("2", 3), Some(1));
    }

    #[test]
    fn a_page_without_a_label_among_labelled_ones_keeps_its_number() {
        let labels = PageLabels::new(vec![None, Some("A-1".into()), Some("A-2".into())]);
        assert_eq!(labels.get(0), None);
        assert_eq!(labels.name(0), "1");
        assert_eq!(labels.resolve("A-2", 3), Some(2));
    }
}
