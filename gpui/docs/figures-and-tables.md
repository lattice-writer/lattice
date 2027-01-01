# Figures and tables

One of the features [the GPUI app](../README.md) has so far.

Inserts figures and tables as the Tauri app does.
Insert table (the palette, in a LaTeX file) opens the table generator over the window: data pasted as CSV or TSV (auto-detected, or chosen) replaces the grid; rows, columns, decimal places, booktabs rules and a `table` float with its caption and label are set beside it; each column's alignment heads it and each cell is plain text, escaped for LaTeX, or LaTeX as written.
Review source changes shows the diff before Insert table writes it at the caret on a line of its own.
The table it writes is managed: its grid rides above it as a `% lattice-table-v1` comment, byte for byte the Tauri app's, so the caret in it opens it again to Update table; a table edited by hand, or a hand-written one, is left to the source editor, and an edit made while the generator is open refuses its write.
A figure goes in at the start of the line under the pointer when it is dropped: a figure or other binary file's row dragged from the Project tree onto the editor (a text file's row inserts nothing), which lights the editor and draws the drop caret where the pointer is, or figures dragged in from Finder, which are copied into `figures/` first.
⌘V with an image (and no text) on the clipboard, or the palette's Paste clipboard image as figure (which saves the image into `figures/` first), puts one at the start of the caret's line.
A file that takes no edits (read-only, or under a timed draft) takes no paste or drop of a figure or image: a notice says which of the two it is, nothing is saved into the project and no preamble question is asked.
In a LaTeX file, lattice-core prepares it (an SVG as PDF, a WebP as PNG) and Insert figure asks its width, placement, caption and label; in a Markdown file it goes in at once as an image linked from the file.
On a Markdown list item's line it stays in the item, where the visual editor puts it, since at the start of the line it would end the list: under the item's text at that text's column, on the line of an item with no text yet, and on the line of a block nested in an item, before that line at its indentation (`insert/figure.rs`, as the Tauri app's `figure-insertion.ts`).
In a Markdown file, a figure saved this way is recorded and moves out of the project once nothing mentions it ([markdown.md](markdown.md)); the tree's own import and paste, and a LaTeX file's figures, are left alone.

One drawing (`.svg`, `.drawio` or `.dio`) dropped from Finder onto a LaTeX editor becomes an editable figure instead (`shell/drawing_drop.rs`): lattice-core copies it into `figures/`, renders it with Inkscape or draw.io beside its source and writes an entry file naming it, so Edit figure source finds it again.
Its `\input` goes in under the point it was dropped at, read once the import is done so text typed meanwhile moves it, as a whole `figure` float on an empty body line (`insert/editable_figure.rs`), with the packages a root document's preamble lacks; a file that is not the root gets a notice listing the preamble lines to add.
A pasted figure's `preamble` lines go in too, judged as the Tauri app judges them (`insert/figure_preamble.rs`, `docs/editable-figures.md`): lines that only define are added, and any others are shown first, where Cancel inserts nothing and writes no files.
Pasting an editable figure into a `.tex` file replaces the selection, and one ⌘Z brings the text back.
When an entry file changes on disk, the root documents that include it get what it now needs (`insert/figure_needs.rs`, `docs/editable-figures.md` "When the drawing changes"): missing packages and definitions are added with a notice, and when a lacking preamble line does more than define, none of the entry's lines is written and a notice shows them, once until they change.
A root that a draft or a read-only role holds back is completed once the draft ends or the file can be written again.
When an Inkscape or draw.io drawing changes on disk, or the page line of a draw.io entry does, the figure is rendered again (`shell/figure_refresh.rs`), with lattice-core's rules and the Tauri app's notice: unless the project allows shell escape and someone here made the figure, it waits for Update figure.
A root being drafted or read-only is left as it is, and the notice says why beside the lines it lacks.
Without Inkscape or draw.io the drawing is still copied and a notice says which program to install, leaving the source as it was.
Unlike the Tauri app, which uses the LaTeX editor last focused, the figure goes into the editor it was dropped on.

## In the e2e scenario

Inserting tables and figures (`scenario/e2e/insert.rs`): Insert table opening the generator on a chapter, a 2 by 2 table reviewed and written as a managed table on a line of its own, the caret in it opening it again to edit, an edit made meanwhile refusing the write, a table edited by hand left to the source editor; a project image inserted through Insert figure; and ⌘V with an image in the editor saving it into `figures/` and offering it as a figure.
A drawing dropped from Finder (`scenario/e2e/drops/drawing_drop.rs`): a `.drawio` dropped on `main.tex` with the platform's own file-drop events is copied into `figures/`, and with no draw.io on the machine the notice says to install it and the source is untouched; two `.svg` dropped there together take the usual figure path to the Insert figure dialog, with no notice to install a drawing program.
With `LATTICE_E2E_SHOTS=DIR` and the `offscreen-shots` feature it saves the window at the generator, its review, its refusal and unsupported messages, the Insert figure dialog and the pasted figure.
