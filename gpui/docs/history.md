# History

One of the features [the GPUI app](../README.md) has so far.

Keeps the project's history as the Tauri app does, in its History tool panel (the titlebar's History button, or Open project history in the palette), opened as a tab of the documents' panel: Lattice's own activity and the project's Git versions on one timeline by day (Everything, Versions, Activity with its You / Agent / Citations filter), each run of automatic versions folded into one line, a row's tools behind its time until the pointer reaches it.
A row opens in place: a version's files, the open file's changes read as prose passages (↑ ↓ between them) or as its source diff (GPUI Kit's diff, Pierre's look), Compare with now and the restores (a file, or the project, saved as a version first, after asking, the question saying in a project linked to Overleaf that syncing then replaces it there too); an activity entry's diff and its restores.
A restore, a reverted entry or a saved version brings the project up to date as the Tauri app's does: the tree read again, every open file checked against disk at once, and the paper built.
The days' names stay in view over their rows as the timeline scrolls, pushed up by the next day's, and a Markdown file's diff is coloured as Markdown (headings, list and quote marks, inline code, links, strong and emphasised text).
Save version names a version; version tracking starts from the panel.
Compare… compares any two versions (the From / To picker, the changed words counted, each passage under its section and line) and exports the PDF with those changes marked through latexdiff, beside a preview of the marked page.
A file Git leaves with conflict markers is offered to the conflict resolver (also Resolve conflicts… in the palette), which keeps one side, the other or both in each spot (1, 2, 3), lets the result be edited before saving, and writes it only over the text it was resolved against.
The Agent's checkpoints are rows of the timeline too, with the Agent's activity: each names its turn's files and the lines they gained and lost, opens on its thread and each file's kind and counts, and undoes the turn's file changes through the Agent, only for the thread the Agent panel has open (the others say to open that task first).
An Undo that kept newer edits where they overlap the Agent's change says so and opens the resolver on the first file it marked; each file it marked, however it is opened, resolves between the current text and the text from before the Agent.

## Track changes

The titlebar's Track changes turns on the project's local review mode: every text file the tree lists, up to 4 MB, is copied as its base into `.research/review/` (lattice-core's `project::tracking`), and from then on every difference between a file's base and its text is a tracked change.
The classic app shares the folder and still tracks only `.tex` and `.bib`; review mode it turned on gets a base for every other file the first time this app reads it.
The changes are worked out rather than recorded (`history/review_mode/diff.rs`): the changed lines, then the words inside them, so a corrected word reads as that word, Chinese a character at a time.
Who made them is recorded as they happen (`history/review_mode/store/observe.rs`, lattice-core's `Authorship`): typing is You, a disk write while the Agent panel's turn runs is the Agent's, an MCP client's write carries its name, and any other write is from outside Lattice.
An editor tells the store of a disk version before its buffer takes it, so a reload is never signed as typing.
Each is marked in the source as Overleaf's suggestions are: inserted words on a soft green block, removed words struck through on a soft red one at the point they left, both twice as strong on the change the caret is on, with a hover card naming who made it, drawing the change and offering Accept and Reject for it.
The review bar stands over every view of the file, counts its changes and the project's changed files, steps to the previous and next and on into the next changed file, accepts or rejects (the one at the caret and then puts the caret on the next, selecting nothing, or all of them), shows the PDF with or without the changes marked, and stops tracking (asking first while changes wait).
Its file count lists the changed files (`editor_panel/review_files.rs`): new ones go to the Trash on rejection, deleted ones come back, and Reject all files asks first.
A board, sheet or deck is accepted or rejected whole; a rejected board is replaced rather than merged, since the merge would keep the rejected elements' higher versions.
An accept moves the base, written to disk 400 ms later, and is an undo step like a reject: ⌘Z takes it back while nothing was typed or undone since.
With Settings › Editor & builds › Mark the Agent's changes on, tracking runs without the toggle and the writer's own typing moves the base (what is typed inside a waiting change, or joined to one of its words, stays with that change, and in a Visual page a sentence typed straight before one sometimes does too), so only other parties' changes wait.
A Git switch of versions and a restore from History make what they bring the original.
A Git merge or pull, and an Overleaf sync, move an original only by what they changed, so changes waiting there keep waiting; a Git merge is applied by the reading that finds HEAD moved (`history/review_mode/store/sync.rs`).
A rename keeps its original.
The Overleaf sync without Git cannot tell that a co-author both renamed and edited a file nobody here had changed: it arrives as a deleted file and a new one, and what waited for review there is taken as accepted.
Text a co-author's live edit puts in moves the base with it instead of reading as the writer's change, and when it lands in text the writer had changed the bar says "A co-author edited text you changed. Both versions are kept."; a sync that pulls or merges files moves their bases the same way.
While review mode is on, the PDF panel shows the PDF with the changes marked (latexdiff against the bases, built after each build of the paper and each accept, 600 ms later; added words on pale green, deleted ones grey and struck through on pale red, where the exported PDF uses blue and red), with the "Marking changes…" pill while it builds; when it cannot be made, the paper's own PDF stays with the reason above it.
The PDF in its own window shows the paper's own, and a double-click on the marked PDF jumps nowhere.
Stop tracking changes deletes the bases and leaves the files as they are.

## In the e2e scenario

The project's history (`scenario/e2e/history.rs`): History opened from the titlebar's command as a tab of the documents' panel, version tracking started and a named version saved, that version's file changes read as prose passages, Compare… against now, a restore of the project that asks first (saying nothing of Overleaf in a project not linked to it) and puts the saved text back, the open file reloading with its changed line washed and the paper building, the conflict resolver writing the chosen side without markers, and a merge Git stops on raising the conflict notice, which goes once the merge is aborted.
Track changes (`scenario/e2e/track_changes.rs`): the toggle copying the bases and putting up the bar, a word typed over another read as one change and a sentence added as a second, Accept at the caret written to the base on disk and taken back by ⌘Z, the PDF with the changes marked (or the reason without latexdiff), and Reject all and Stop tracking leaving the base's text and no bases behind.
Tracked files (`scenario/e2e/track_changes_files.rs`): a Markdown file changed on disk and rejected, a rejected new file and deletion taken back, a file written after the list was shown left alone, a rename by case or by a sync keeping the original, a restored version becoming it, a Git merge moving it once, a branch switch replacing it, and the setting marking others' writes but not typing.
The Agent's checkpoints (`scenario/e2e/agent/agent_checkpoints.rs`): a thread's first snapshot listed and building nothing, a fresh checkpoint building the PDF and reporting the build to its turn, only the open thread's rows undoing, and an Undo's conflict markers opening the resolver on the Agent's sides.
