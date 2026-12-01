# Floats

One of the features [the GPUI app](../README.md) has so far.

Lists every figure and table the manuscript labels, in the order the document
reads them, so a `\ref{}` is found by its name and its caption rather than by
trying labels in the completion list.

The Floats panel opens from the palette's Floats, as a tool panel in the
documents' panel beside TODOs and the submission checklist. Figures and
Tables are tabs, each carrying how many it holds; one tab is chosen per
window and the panel keeps it when it is closed and opened again.
A filter over the tabs matches labels and captions alike.
A row is the float's kind, its label and its caption on one line, and the
section it sits in under it once the panel is 340px wide or wider.
With nothing to list, the panel says that a float needs a `figure` or `table`
environment with a `caption` and a `label`; a filter that keeps none says so
on its own.

Resting the pointer on a row opens the same card the source editor shows for
a `\ref{}`: the figure's image, the caption, what the last build numbered it,
and the file it is in. A click puts `\ref{label}` at the active editor's
caret, as Insert reference does; dragging the row into a LaTeX source puts it
where it is dropped, one undo step, in a `\caption{}` and inside math as
anywhere else. A right-click copies the label, or `\ref{label}`.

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
opening the panel in the documents' panel, Figures and Tables listing their
own floats in reading order, the filter narrowing a tab by label and caption,
a filter that keeps none, and a click on a row writing `\ref{fig:alpha}` at
the source's caret, one undo step back.
With `LATTICE_E2E_SHOTS=DIR` it saves both tabs and the filtered list, light
and dark.
