# Floats

One of the features [the GPUI app](../README.md) has so far.

Lists every figure and table the manuscript labels, in the order the document
reads them, so a `\ref{}` is found by its name and its caption rather than by
trying labels in the completion list.

The Floats panel opens from the palette's Floats, beside the document — the
way Comments does, not as a tab of the documents' panel — because a row is
dragged from it into the source it lists. Figures and Tables are tabs, each
carrying how many it holds; one tab is chosen per window and the panel keeps
it when it is closed and opened again.
A filter over the tabs matches labels and captions alike.
A row is the float's kind, its label and its caption on one line, and the
section it sits in under it once the panel is 340px wide or wider. The
section is the last heading of the float's own file above it, so a chapter
whose floats follow a `\section` in its parent shows no section.
With nothing to list at all, the panel says that a figure or table needs a
`label` to be listed; a tab with none of its kind says so, and a filter that
keeps none says that too.

Resting the pointer on a row opens the same card the source editor shows for
a `\ref{}`: the figure's image, the caption, what the last build numbered it,
and the file it is in. A click puts `\ref{label}` at the active editor's
caret, as Insert reference does; dragging the row into a LaTeX source puts it
where it is dropped, one undo step, in a `\caption{}` and inside math as
anywhere else — over a source the editor lights its ring and draws the drop
caret, as it does for a paper. A right-click copies the label, or
`\ref{label}`.

A `.tex` file's Visual page is a WebView island, so a drag over it never
reaches the editor: dragging works in the source, and the row's click works in
both because it writes at the source's caret.

The list is the project's reference index (`lattice-core`'s
`project::references`), which the completer and the hover card already read
for every `\label` with its kind and caption, and the reading order is the
outline's own `\input`/`\include` walk (`crate::outline`), so a chapter's
floats sit in the place the chapter is included. A float without a label is
listed nowhere: it is a float nothing can reference. A nested float (a
`figure` inside a `table`) is its own row, after the one that holds it.

## In the e2e scenario

The Floats panel (`scenario/e2e/floats.rs`), on a chapter the module gives
two figures and two tables and puts back afterwards: the palette's Floats
opening the panel beside the documents, Figures and Tables listing their own
floats in reading order, the pointer's card, the filter narrowing a tab by
label and by caption alone, a filter that keeps none, the panel coming back on
the tab it was left on, a row dragged into the source writing
`\ref{fig:alpha}` where it is dropped with the editor's ring and drop caret
lit, and a click on a row writing it at the source's caret, one undo step
back. It closes the panel afterwards.
With `LATTICE_E2E_SHOTS=DIR` it saves both tabs, the pointer's card, the
filtered list and the no-match state, light and dark.
