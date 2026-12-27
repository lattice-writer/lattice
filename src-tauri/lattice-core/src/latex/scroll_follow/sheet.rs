//! A PDF viewer's sheet against its pages read one after another. Pages in one
//! column are that already; two pages side by side are read left then right,
//! so their row is walked through once for each.

/// One row of the sheet: the reading offsets (PDF points) its pages cover, and
/// the heights on the sheet it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetRow {
    pub read: (f64, f64),
    pub sheet: (f64, f64),
}

/// The rows laid out, top to bottom, each starting where the one above ends on
/// both sides.
#[derive(Debug)]
pub struct Sheet(pub Vec<SheetRow>);

impl Sheet {
    /// The height on the sheet of reading offset `read`.
    pub fn height_of(&self, read: f64) -> Option<f64> {
        let row = self.0.iter().find(|row| read < row.read.1).or(self.0.last())?;
        Some(between(read, row.read, row.sheet))
    }

    /// The reading offset at height `height` of the sheet.
    pub fn read_at(&self, height: f64) -> Option<f64> {
        let row = self.0.iter().find(|row| height < row.sheet.1).or(self.0.last())?;
        Some(between(height, row.sheet, row.read))
    }

    /// Whether `read` is among the rows laid out: a book lays out one spread.
    pub fn holds(&self, read: f64) -> bool {
        matches!((self.0.first(), self.0.last()),
            (Some(first), Some(last)) if read >= first.read.0 && read <= last.read.1)
    }
}

fn between(value: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    if from.1 <= from.0 {
        return to.0;
    }
    to.0 + ((value - from.0) / (from.1 - from.0)).clamp(0.0, 1.0) * (to.1 - to.0)
}
