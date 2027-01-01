# Writing

## The editor

A `.tex` file opens in the source editor, with completion and diagnostics as you type. If the list that opens by itself gets in your way, turn off **Settings › Editor & builds › Show LaTeX completions while typing**: no list then opens until you press Ctrl+Space (⌥Esc on a Mac), in the source editor and in the Visual view alike, and typing still narrows a list you opened. ⌃Space works on a Mac too where macOS doesn't use it to switch input sources. If an input method or a system shortcut already takes your key, free it there first. Above it, switch between:

- **Source**: the LaTeX as written.
- **Visual**: the same file with headings, emphasis, equations, lists and figures drawn in place. You still edit the same text; switch back any time.

The choice applies to every `.tex` file and is remembered; it is also in the ⋯ menu above the editor.

![main.tex in Visual mode, with the title and abstract drawn in place](images/en-visual.webp)

Useful while writing:

- **Format keys**: `⌘B` bold, `⌘I` emphasis, `⌘⇧M` inline math, `⌘/` comment a line, `⌘⌥E` wrap in an equation, `⌘⇧E` wrap in an environment, `⌘⌥I` an itemize list, `⌘⌥M` math symbols. The full list is in **Keyboard shortcuts** (`⌘?`).
- **Find and replace**: `⌘F` in the file, `⌘⇧F` in the whole project.
- **Go to**: `⌘P` opens any file, `⌘G` a line, `⌘⇧O` a section or label.
- **Outline**: the marks at the right edge of the editor stand for the document's sections; rest the pointer on them for an **Outline** list with each section's number, title and PDF page, and click one to go there. The PDF toolbar's **Outline** button lists the same sections.
- **Citations**: `⌘⌥K` shows the card of the reference whose `\cite` key the cursor is on. See [Citations and papers](citations.md).
- Markdown notes, spreadsheets, HTML pages, slides and [boards](boards.md) live in the same project and open in their own editors. Typst documents have [a page of their own](typst.md).
- **Python code help** (Windows and Linux): a `.py` or `.pyi` file gets completions, hover documentation, signature help, go to definition (F12 or Ctrl-click), type errors from ty and lint findings from Ruff.
  The status bar shows the Python environment the file runs in and lets you switch it; the choice is remembered for the project.
  Format Document formats the file with Ruff.
  Both tools run through Lattice's managed `uv`, so the first use downloads them; turn the feature off with **Python code help** in Settings.
- **Code files**: Python, TypeScript, JavaScript, Rust, Go, C and C++, Java, R, Lua, shell scripts, YAML, TOML, JSON, Makefiles, Dockerfiles, CSS, HTML and BibTeX open with syntax highlighting. Click the build/run chip above a runnable code file to run it directly in a Lattice terminal tab. A fenced code block in a Markdown note is highlighted in the same languages and in the same colors as a file of that language, from the [code theme](plugins-and-themes.md#code-themes).
- **Markdown tables**: drag a column border in the visual editor to resize the column, or double-click it to fit the column to its content. Drag a row's bottom border to make the row taller, or double-click it to give the row its content's height again. Widths and heights are remembered for the next time you open the file, and the `.md` file itself stays plain Markdown.
- **Number columns in Markdown tables**: in the native Lattice, a column you haven't aligned yourself whose cells are all plain numbers sits on the right with its decimal points aligned, in Preview and in the exported PDF. It takes at least two numbers with the same number of decimals, and the file itself doesn't change.
- **Writing in the Markdown editor**: in **Settings › Editor & builds**, **Typewriter mode** keeps the line you are writing in the middle of the pane (the command palette's **Turn on typewriter mode** switches it too), and **Smart punctuation** curls the quotes you type and turns `--`, `---` and `...` into an en dash, an em dash and an ellipsis, leaving code and math as typed; **Backspace** right after a change gives the plain characters back. Both are off until you turn them on. In the native Lattice, misspellings get macOS's red underline while **Check spelling** is on, and macOS never corrects a word for you. The caret jumps straight to where an arrow key or a click puts it and blinks the way the Mac's own caret does, and it keeps its height while an input method such as Pinyin composes. Chinese and Japanese text gets a thin space next to Latin letters and digits, and the first of two punctuation marks in a row is set at half width, drawn only, so the file keeps exactly what you typed.
- **Folding lists in a Markdown note**: in the native Lattice's visual editor, click the bullet or number of an item that has nested lists to hide them, and click again to bring them back; hold **⌥** to fold or unfold all of its descendants too. The thin line under an unfolded item does the same, and a folded item of a checklist shows a `+N` count, because clicking its checkbox ticks it done instead. `⌘.` folds the item the caret is in (from a leaf item, its parent), and `⌘⇧.` folds every item, or unfolds them all when they are all folded; both work in a read-only note too. Folding never changes the file: the text stays in the `.md`, the caret skips over hidden lines, and copying, cutting, dragging or moving an item with `⌘⇧↑` / `⌘⇧↓` takes its hidden children along. Lattice remembers what you folded for each file, also after you rename or move it. Very large read-only papers open in a lighter view first; pressing a bullet there (or `⌘.`) opens the full editor, and the next press folds. The classic Lattice app doesn't fold lists.
- **Moving blocks and columns in a Markdown note** (native Mac app): every paragraph, list row, picture and other block shows a plus and a grip when you hover it. Drag the grip to move the block anywhere, including into and out of lists and quotes, or to the left or right edge of another block to make two to four columns; drag the line between columns to change their widths. **⌘D** duplicates the selected blocks, holding **⌥** while dropping copies instead of moving, and clicking a grip opens a menu to duplicate, turn into another type or delete.
- **Moving list items by dragging**: in the visual editor, drag an item by its bullet or number. The height of the pointer picks the place and its sideways travel picks the depth, and the drop line shows the list and level the item will land in. You can drop into any other list in the document, make the item the first or last child of another item, or move it back out to a shallower level. **Tab** on the first item of a list that directly follows another list nests it under that list's last item.
- **Exporting a Markdown file as a PDF**: in the native Lattice, open a Markdown file's **⋯** menu and choose **Export PDF…** to save the file as Preview shows it, with its images, diagrams and equations, to a PDF you name in a save panel. An equation wider than the page is shrunk to fit it, including one in a table cell. A dark window still prints on light paper, and a heading stays on the same page as the figure or text under it. The classic Lattice app doesn't export Markdown PDFs.
- **Writing an outline**: in the same editor, **Enter** at the end of an unfolded item that has children starts its first child (at the end of a folded one, a new item after the whole subtree), and in an empty item it adds another empty item below it at the same level, so empty items can stand in a row (**Shift-Tab** moves an item a level out, and at the top level turns it into a paragraph); **Backspace** at the start of an item with children joins it to the previous visible item and the children follow, and in an empty item it removes only that item and puts the cursor at the end of the line above; `⌘⇧↑` / `⌘⇧↓` at the edge of a nested list moves the item into the neighbouring parent at the same depth; and **Tab** under a folded sibling unfolds it so the item lands where you can see it.
- **Images and other blocks in a list**: in the visual editor, type `/` at the end of a list item's text and choose a heading, **Image**, **Code Block**, **Quote**, **Table** or **Separator**, and the block goes under that item's text, indented with the item at whatever level it is, instead of turning the item into something else. An image chosen in an empty item sits on the item's own line, next to its bullet. A callout or accordion goes below the list, because Markdown keeps those only outside lists. In the native Lattice, **Enter** at the end of such an item's text starts the next item after its blocks.
- **Checkboxes in a list**: in the visual editor, type `[ ] ` at the start of a list item's text, press `⌘⇧9`, or choose **Task List** after `/` or in the toolbar, and that item gets a checkbox where it stands, at the same level; with several items selected, each of them gets one.
  In a bullet or numbered list the item keeps its bullet or number, with the box after it, and **Enter** at the end of its text starts a plain item, so the list goes on; in a checklist of its own, where every item has a box and none has a bullet, **Enter** starts another box.
  Choosing **Bullet List** or **Ordered List** in an item takes its box away and keeps it at its level, and choosing a heading, **Quote** or **Code Block** in the toolbar turns the item's text into that block without moving the item; **Text** turns it back.
  Click a box to tick it: the item's line is struck through, and the item with everything under it (its notes, nested items, images and code) turns grey, as in Dynalist.
  The file keeps standard Markdown, `- [ ]` and `- [x]`.
- **Citing papers in a Markdown note**: type `@` in the visual editor and pick a paper from your library, or drag one in from the Papers panel; Lattice writes `@key`.
  In the Mac app, hover the citation to see its title, authors and venue, with **Open paper** and **Copy key**.
- **Web pages embedded in a Markdown note**: an `<iframe>` naming an HTML page in your project runs inside Preview.
  An HTML block that is just one iframe naming a page in your project is fitted to the page: as wide and tall as its content, with no scroll bar.
  It grows and shrinks with the visual editor's font size in Settings, up to the width of the line.
  Hover over it and drag the bar on its left or right edge to make the whole page larger or smaller, text and pictures together; double-click the bar to have it follow the font size again.
  A page narrower than the line can be aligned left, center or right.
  An iframe pointing anywhere else keeps the size its source gives it, and also has a bar on its bottom edge for the height.
- **Pasting and resizing images in a Markdown note**: in the visual editor, paste a screenshot or a copied image with `⌘V`, or drag an image file onto the page, and Lattice saves it in the project's `figures` folder and puts it where the cursor is, on a line of its own.
  In a list item it goes under the item's text, indented with the item; an empty line or an empty list item takes it as its own line; in a table cell it sits in the cell.
  An image you haven't resized is shown small enough to fit on screen whole, however tall the picture is.
  Hover over an image and drag the bar on its left or right edge to make it smaller or larger, as in Notion; the width is saved in the `.md` file.
  Click an image to see it larger, and click it again, click anywhere around it, press its close button in the top right corner or press **Esc** to close it.
- **Selecting several blocks in a Markdown note**: in the visual editor, press in the empty space beside the text, or above or below it (anywhere in the pane), and drag a box over the blocks you want. Every paragraph, heading, list item or other block it touches is highlighted on its own while you drag, and letting go selects them. Drag the grip or bullet of any of them, or press `⌘⇧↑` / `⌘⇧↓`, to move them together; **Tab** and **Shift-Tab** indent list items; **Backspace** deletes them; `⌘C` and `⌘X` copy or cut them; and the toolbar above them turns them into another block type or puts a text style on all of them at once. **Enter** puts the cursor at the end of the last block and **Escape** at the start of the first. Near the top or bottom of the pane the page scrolls under the box, and **Escape** while dragging puts the box away. A click in the empty space without a drag still puts the cursor on the nearest line.
- **Annotating a block**: the grip menu of every block and list row starts with **Annotate**, and a picture or HTML page also has its own button. A note on a picture or page stays with it when you resize, align or move it.
- **Selecting part of a formula**: in the visual editor, drag inside a formula, or from text into it, to select only those symbols, then copy, replace, delete or annotate them.
- **Spreadsheets**: Control-click or right-click opens a cell's menu; `⌘`-click adds another range to the selection.

Lattice saves as you type. The status bar shows the line and column, whether the file is saved, and the word count.

## Timed drafting

In the Mac app you can lock a file so that you can only write forward for a while.
Choose **Timed drafting…** from the editor's **⋯** menu, the command palette (**⌘K**) or the **Edit** menu, pick 5 to 90 minutes or **No time limit**, and press **Start**.
Writing begins at the caret, in any text file (`.tex`, `.md`, `.typ`, `.txt` and the rest).
In a Markdown file you can write straight into the preview or the Split view's page, and in a `.tex` file you can stay in the LaTeX Visual view; other visual views and previews, such as an HTML one, switch to the source until the session ends.
In the Markdown page, typed Markdown such as `## ` or `- ` takes effect as it would in the source, and formatting, block dragging and typing shortcuts that rewrite text are off.
The `/`, `[[` and `@` menus don't open there, and a table takes no new rows or line breaks.

While it runs:

- Typing, input methods, **Return** and pasting add text at the writing point. You can't delete, cut, undo, replace or change text already there. Reading, selecting, copying and finding work as usual.
- Completion lists only entries that start with what you have typed, and choosing one adds the rest at the writing point. A command that takes an argument stops after its `{`. Entries that would also edit elsewhere are left out, and brackets are not closed for you.
- Changes from Overleaf collaborators and the Agent still arrive. Project-wide replace skips the file, and tracked changes can be accepted but not rejected.
- The status bar shows the time left (or the time written) and the words you have written. A Chinese character, an English word and a number each count as one; punctuation and LaTeX commands don't count. It also shows under a Markdown preview, and a narrow column hides its other items to make room.
- The file is saved every 5 seconds without building, and builds as usual once you stop typing.

In the LaTeX Visual view, typing a bracket, `$`, `\begin` or `\item` adds only what you typed, without pairs or completions, **Tab** does nothing, and text can't be dragged.

**End** in the status bar finishes early, after you confirm. When the session ends you can edit again, and a card shows how much you wrote. Closing the file or quitting ends the session.

## Select text to work on it

Selecting text in the editor shows a small toolbar: **Proofread** (`⌘⌥P`), **Polish**, **Rewrite with an instruction** and **Annotate**. The first three ask the Agent for an edit with a reason for each change, which you accept or reject in place; **Annotate** leaves a note for later. See [The Agent](agent.md#work-with-it).

In a `.tex` file's **Visual** view, selecting text shows a formatting toolbar instead: **Bold**, **Italic**, **Underline**, **Strikethrough** and **Quote**. A format already applied shows as pressed, and pressing it again takes it off. It doesn't show for a selection that crosses a paragraph, a command, an environment or math, and **Escape** puts it away.

The PDF beside your source, and jumping between the two, are on [Building and fixing errors](building.md#the-pdf-beside-your-source).
