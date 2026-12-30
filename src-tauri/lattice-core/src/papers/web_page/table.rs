//! Tables, with merged cells recorded the way the editor keeps them.

use super::{code, has_class, named, Converter};
use scraper::ElementRef;

/// The widest span honoured; a page may claim any number.
const WIDEST: usize = 60;

impl Converter {
    pub(super) fn table(&self, table: ElementRef, out: &mut Vec<String>) {
        let rows: Vec<ElementRef> = table
            .descendent_elements()
            .filter(|e| {
                e.value().name() == "tr"
                    && !self.gone(e)
                    && super::ancestors(e)
                        .find(|p| p.value().name() == "table")
                        .is_some_and(|p| p.id() == table.id())
            })
            .collect();
        // A table laying out a highlighted listing is that listing.
        let gutter = |e: &ElementRef| {
            super::ancestors(e)
                .any(|p| has_class(&p, &["gutter", "linenos", "line-numbers", "rouge-gutter"]))
        };
        if let Some(listing) =
            table.descendent_elements().find(|e| e.value().name() == "pre" && !gutter(e))
        {
            out.push(code::block(listing));
            return;
        }
        fn cells<'a>(row: &ElementRef<'a>) -> Vec<ElementRef<'a>> {
            row.child_elements().filter(|c| named(c, &["td", "th"])).collect()
        }
        // One column is page layout, not a table.
        if rows.iter().all(|row| cells(row).len() <= 1) {
            for row in &rows {
                for cell in cells(row) {
                    out.extend(self.blocks(cell));
                }
            }
            return;
        }
        let mut grid: Vec<Vec<Option<String>>> = vec![Vec::new(); rows.len()];
        let mut spans = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            let mut x = 0;
            for cell in cells(row) {
                while grid[y].get(x).is_some_and(Option::is_some) {
                    x += 1;
                }
                let span = |name: &str| {
                    let span = cell.attr(name).and_then(|v| v.parse::<usize>().ok());
                    span.unwrap_or(1).clamp(1, WIDEST)
                };
                let (width, height) = (span("colspan"), span("rowspan").min(rows.len() - y));
                let text = self
                    .blocks(cell)
                    .join("<br>")
                    .replace("\\|", "\\Vert ")
                    .replace('|', "\\|")
                    .replace("  \n", "<br>")
                    .replace("\n\n", "<br>")
                    .replace('\n', " ");
                if width * height > 1 {
                    spans.push(serde_json::json!([y, x, height, width]));
                }
                for line in &mut grid[y..y + height] {
                    if line.len() < x + width {
                        line.resize(x + width, None);
                    }
                    line[x..x + width].fill(Some(text.clone()));
                }
                x += width;
            }
        }
        let width = grid.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return;
        }
        if let Some(caption) = table.child_elements().find(|c| c.value().name() == "caption") {
            out.extend(self.caption(caption));
        }
        let line = |row: &Vec<Option<String>>| {
            let cells: Vec<&str> =
                (0..width).map(|i| row.get(i).and_then(Option::as_deref).unwrap_or("")).collect();
            format!("| {} |", cells.join(" | "))
        };
        let mut markdown = String::new();
        if !spans.is_empty() {
            let spans = serde_json::json!({ "spans": spans });
            markdown.push_str(&format!("<!-- lattice-table:{spans} -->\n"));
        }
        markdown.push_str(&line(&grid[0]));
        markdown.push_str(&format!("\n|{}", " --- |".repeat(width)));
        for row in &grid[1..] {
            markdown.push('\n');
            markdown.push_str(&line(row));
        }
        out.push(markdown);
    }
}
