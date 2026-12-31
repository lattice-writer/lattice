# Building and fixing errors

## Build

Press `⌘S` to save and build. By default Lattice also builds on its own after you stop typing; **Settings › Editor & builds › Automatic build** switches that to **Manual only**, which leaves building to `⌘S` and the build button. The build button above the editor shows the result and how long it took; click it to build again, or `⇧`-click it for a clean rebuild.

From the command palette (`⌘K`):

- **Clean rebuild** deletes the build's intermediate files and builds from scratch. Try it when a build behaves strangely.
- **Clean aux files** only deletes them.
- **Stop build** stops a build that is running. Lattice then doesn't build those files on its own again until you change one of them; `⌘S` and the build button still build at once.
- **Build current document** builds the `.tex` file you are in once, as its own document, when it has its own `\documentclass`: a supplement or rebuttal beside the paper set with **Set as main document**. Its PDF takes the PDF panel, the paper's PDF moves to a tab of its own, and the main document stays as you set it, so the next **Build** or automatic build compiles the paper again. An `⌥`-click on the build button does the same.

The ⋯ menu above the editor has **Build current document**, **Clean rebuild** and **Stop the build** too. **Build current document** is greyed out in a file with no `\documentclass` of its own (a chapter) and in a Typst file; hover over it to see why.

With a project open, **Settings › Editor & builds › Builds** also has the **Compile engine** (pdfLaTeX, XeLaTeX or LuaLaTeX; a `latexmkrc` in the project overrides it once you allow it), **Allow shell escape** (see below), and **Stop on first error** (off by default, so TeX carries on past errors as Overleaf does). When the main document builds with LuaLaTeX you get **Live preview** too, which shows your edits in the PDF as you type; it downloads its engine the first time. With an allowed `latexmkrc`, Live preview goes by this setting rather than a document's own choice.

**Allow shell escape** decides what LaTeX may run while it builds.
Off, the default, it runs only the programs your TeX installation lists as safe, among them the one that converts EPS figures to PDF, so those figures show without changing anything.
This holds for a project someone else sent you too.
On, a document can run any command, which packages such as minted 2 and TikZ externalization need, so turn it on only for projects you trust.
When a build stops because it needs shell escape and it is off, **Allow shell escape on this Mac** (**Allow shell escape on this computer** on Windows and Linux) beside the error turns it on and builds again.

Turning it on applies only on the computer where you did it.
Renaming the project folder or moving it on the same disk keeps it on; a copy, a move to another disk and another computer start with it off.
A copy of a project you turned it on for is simply off, since the switch writes nothing into the project.
A project whose file already asks for it, such as one a coauthor sent you with it set in an earlier version of Lattice, builds with it off and asks once with a notice: **Allow on this Mac** (**Allow on this computer** on Windows and Linux) or **Keep off**, and closing the notice keeps it off.
Nothing inside the project folder can turn it on.

One exception covers the update to this behavior: a project that was already in your recent projects, with the setting on, when you first ran a version that keeps it on your computer stays on without asking.

### The project's latexmkrc

A `.latexmkrc` or `latexmkrc` in the project folder is a script that can run any program on your computer, whichever way **Allow shell escape** is set, so a build leaves it out until you allow it.
The build still reads your own latexmk configuration, such as `~/.latexmkrc`.
A notice asks the first time a build leaves the file out: **Allow on this Mac** (**Allow on this computer** on Windows and Linux) builds again with it, and **Keep off**, or closing the notice, keeps it off.
The build's messages say that it did not run, with the same button to allow it later.

What you allow is the file as it is.
Saving it yourself in Lattice's editor keeps your answer.
A change from anywhere else, such as Git, Overleaf, a co-author typing, the agent or another editor, asks again.
Like the shell escape answer, this one stays on your computer: a copy of the project asks again, and nothing inside the folder can allow it.
A project that was already in your recent projects when you first ran a version that asks keeps running its file without a question.

latexmk reads only the file at the top of the project folder, so one in a subfolder never runs in a build.

### One document with its own engine

A document that needs another engine, such as a Chinese edition that loads xeCJK beside an English paper built with pdfLaTeX, can keep its own.
Open the ⋯ menu above the editor and choose **Engine for this main file** (in the Windows and Linux app, the small arrow beside **Build**).
The menu names the main document Build compiles and whether it follows the project default, so from a chapter you choose for the paper that includes it.
Another main file open in the editor is listed there too, with a choice of its own.
The choice is kept on this computer only: Git and Overleaf never see it, and it follows a rename or move made in Lattice.
A rename made elsewhere, on Overleaf for instance, returns the file to the project default, and Lattice asks you to choose its engine again.
Changing a document's engine builds it again, and the PDF made before the change stays hidden until that build has written a new one.
A project's allowed `latexmkrc` that sets the engine still wins.
A build that stops because xeCJK, fontspec or a pdfTeX-only command needs another engine offers the switch on the problem itself, for that document; with an allowed `latexmkrc` there is no such button.
A pdfTeX-only command switches the whole project instead until some document has an engine of its own.

## The PDF beside your source

Each build updates the PDF panel in place. To move between the two:

- In the PDF, **double-click** a sentence to jump to the source line that wrote it.
- In the source, press `⌘⇧J` (**Jump to PDF**) to show the current line in the PDF, or right-click the line and choose **Jump to location in PDF**.
- Click a line number in the source to show that line in the PDF.
- To scroll the two together, turn on **Sync scrolling** with the link button in the PDF toolbar or from the command palette (`⌘K`). Whichever side you scroll leads and the other follows. It is off until you turn it on and needs one successful build. When you scroll the PDF into another `.tex` or `.typ` file and pause there, the source changes to that file in a preview tab; your other tabs and unsaved changes stay as they are. This is in the Mac app.

In the Mac app, Shift-click or Shift-drag in the PDF to extend the text you have selected: the start stays and the end moves, across lines, columns and pages.

In the Mac app, `⌘C` on selected PDF text writes the formulas inside the selection as LaTeX and leaves the prose as it is.
For a saved arXiv paper it uses the author's own LaTeX where the two can be matched.
A notice says how many formulas were written and offers the text alone, and `⇧⌘C` (**Edit › Copy Without LaTeX**) copies the plain characters.

![After a double-click in the PDF, the editor shows the paragraph that produced it](images/en-synctex.webp)

The PDF can also move to a window of its own for a second screen: **Open the PDF in a separate window** in the command palette (`⌘K`), and **Return the PDF to the workspace** to bring it back.

### Find a page: thumbnails and page labels

The PDF can show a column of **page thumbnails** at its left, with the page in view outlined as you scroll. Click a thumbnail to go there; **Back** and **Forward** return you to where you were, as after a link. The column is open when the PDF area is 640 px wide or more and closed when narrower, until you choose: **Page thumbnails** in the ⋯ menu, or **Show / Hide PDF page thumbnails** in the command palette (`⌘K`). The choice, and the column's width (drag its right edge, 96 to 240 px), are kept for every PDF and window.

A PDF with page labels (hyperref writes them, so a thesis can number its front matter i, ii, iv and its body from 1) shows the label with the position in the page box, such as `iv (4 / 120)`, and only `iv` when the toolbar is narrow. Type a label to jump there: a typed page is matched against the labels first, exactly as written, then taken as a position. The thumbnails carry the same names. A PDF without labels reads and types as before.

On a dark page, photographs and coloured pictures keep their own colours; text, charts and drawings on white, and scans as big as the page, still turn dark.

### Two pages side by side

A wide screen, or the PDF's own window, can show two pages at once. The PDF toolbar's ⋯ menu has **Single page**, **Two pages side by side** and **Two pages side by side continuous**, and the command palette (`⌘K`) has the same three. The pages pair as a book opens: page 1 stands alone, then pages 2-3, 4-5 and so on, and a last page left without a partner is centred on its own row.

- **Single page** is the column the PDF has always had, and the default.
- **Two pages side by side** shows one spread at a time, centred. A scroll, a page turn or a page number moves to the next spread, and a spread never turns by half.
- **Two pages side by side continuous** stacks every spread in one column, so you scroll as usual while each spread stays on its own row.

Both pages of a spread share one zoom and one **Fit page to width**, which in these modes fits the pair rather than each page. Go to page, the page field and a jump from the source land on the spread that holds the page, and the page field keeps showing the page you asked for. The choice is one for the app rather than the project, so every window and every document opens the same way; Typst documents and the PDF's own window read spreads too.

Two pages cost more memory. On a Retina screen, a two-page letter spread at 100% holds about 15.5 MB of page images where one page holds 7.8 MB. A spread whose two pages together would pass the page-image cap is drawn at a lower resolution for both pages at once, so the two are never differently sharp.

## Auxiliary files

A LaTeX build leaves `.aux`, `.log`, SyncTeX and other files beside your document. The Project panel hides them either way (**Show hidden files** shows them).

To keep them out of the folder itself, turn on **Settings › Editor & builds › Hide auxiliary files**. From the next build, they go to the project's hidden `.research/build` folder and only the PDF stays beside the document. A document that fails there, because a package ignores TeX's output directory (minted 2.x, for example), builds beside itself instead. **Auxiliary files › Clean** on the same page deletes them.

## Read and fix a build problem

When a build fails, the build button turns red and a card opens over the PDF. Each problem names its file and line, shows the source around it, and says in plain words what LaTeX objected to. The card can float over the page or dock below it.

![A failed build: Unknown command \undefinedmacro on line 22, with the source excerpt and Ask the agent](images/en-build-error.webp)

- Click a problem to jump to its line. `F8` and `⇧F8` step through problems from the keyboard.
  A problem in a file outside the project, such as a package of your TeX distribution, can't be clicked; `F8` skips it, and a failed build goes to the first error in your own files.
- **Messages** lists the problems; **Log** shows the raw LaTeX log, with **Copy log**.
- **Ask the agent** hands one problem to the Agent; **Fix all** asks it to fix every problem. Both are greyed while a build or a repair runs, and in an Overleaf project you can't edit or haven't been confirmed to edit yet; hold the pointer over one to see why.
- Some problems come with a fix of their own: **Install** for a missing package, **Switch to pdfLaTeX**, **Use XeLaTeX for this file and rebuild** when a document loads xeCJK, or **Update TeX packages**.

## Export

- **Export for arXiv…** (project menu or **File**) writes one ZIP that builds on its own.
- **Export ZIP** writes the whole project, which Overleaf can import.
- The PDF toolbar's menu has **Save PDF as…**, and **Export review PDF…**, which writes the PDF with the annotations you pick as ordinary PDF comments. A note whose document this PDF doesn't show is marked **Not on this PDF**, and a banner names that document; on the live PDF, **Build main.tex** (with that document's name) builds it and places the notes again.
