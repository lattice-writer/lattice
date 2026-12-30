# Annotations

One of the features [the GPUI app](../README.md) has so far.

Keeps the writer's notes on passages of the project's sources, as the Tauri app does, in `.research/annotations.json` beside the project, the file both apps read and write through lattice-core.
Annotate selection (the palette), or Annotate on the [selection toolbar](selection-toolbar.md), opens the note's composer beside the selected passage: the quote in two grey lines with its file and line, a line for what should change, the intent chips (Rewrite, Shorten, Clarify, Add a citation, Fix) and Save (⌘↵).
Esc or a click outside closes it, and a note with words in it is offered back with "Note discarded" and Undo, on its passage, in the file it was written on.
In a project linked to Overleaf, either Annotate starts an Overleaf comment thread instead, as the Tauri app does.

Each open note's passage reads as an amber block with rounded corners, blue while the agent's proposal waits and violet while its question does, with its numbered pin in the gutter over the fold column on the line its passage starts (ringed when more notes start there).
The stroke is a tint about 1.2 times the height of the type, reaching a tenth of it above and below the letters, with its rule under that, clear of the descenders; the PDF and the visual editor leave the same room.
The pointer resting on a passage shows its comment card: the pin, the author and the time, the note and its replies, a button that opens the Annotations panel, Resolve and Reply….
The source, LaTeX Visual, the visual Markdown editor and the PDF show that card, resolve and reply from it, and draw the pin in the same colours and size, which follow a change of appearance at once.
A press on a pin opens the card of every note on its line where it is and keeps it until Esc or a click outside; the panel opens only from the card's button.
A note on text finds its passage again after edits by its quote and the text around it, and is left unplaced when that text has gone or repeats.
A note on one picture or one HTML page (`![…](…)`, `<img>` or `<iframe>`) stays on it through a new size, alignment or file, a move, a copy, and a delete that is undone (`resolveCommentAnchor` in `src/editor/comments/comment-anchor.ts`, `resolve_anchor` in `src-tauri/lattice-mcp/src/notes.rs`, which answer alike).
It is found at its stored offsets while the text on at least one side of it still matches, else between the same text before and after, else by its own source, else as the only picture or page showing the same file, and never as a copy of its source in code or a comment; when none of these names one block, it is left unplaced.
A block showing another file counts as the noted one re-pathed only if it starts where the noted one did, stands between the same text, and says the same besides its file (description without its inline marks, title, width and alignment, however they are written); while the noted one is still shown elsewhere, it must also not be the block that stood beside the noted one.
A note that finds its block changed or moved saves the block's current source and place, so `list_annotations` names the current path.
The text a block's note keeps around it takes in the whole of a neighbouring picture or page that 32 characters would cut, so deleting the noted one leaves the note unplaced rather than on a neighbour in the same folder.
A neighbour written in more than 1024 characters, as an embedded `data:` picture is, is not taken in and that side stays at 32, so deleting the noted one can still leave the note on the next, as it can when two copies of one picture follow it.
A note written on a sample of a picture's source, in code or a comment, is a note on text, and stays where it was while the text on one side of it still matches.
Copies of one picture read alike: moving one of two can leave the note on the other, and deleting the noted one moves the note to the one left.
A picture moved or deleted whose exact place another one takes, between the same words and saying the same besides its file, can read as the noted one with a new path, and take the note.
Pointing one of two copies of a picture at the file of the block beside it reads as that block moved into its place, and the note goes to the other copy.
One change that gives a picture a new path and also edits text elsewhere, as a replace-all does, can leave its note unplaced: when it moves where the picture starts, or changes any of the text the note keeps around it.
A picture's or page's own buttons hold Annotate; its composer and its card in the panel call it by its file ("Picture · plot.png", "HTML page · demo.html"), and offer no intent chips, which rework words.
A Markdown file's Split and Preview mark the same notes in the visual editor, whichever view they were written in: each passage in its status colour, its numbered pin in the margin left of the text (right of right-to-left text) on the passage's first line, taking no room from the words.
Notes starting on one line share a ringed pin, and a block's add and drag handles stand left of it.
A note on a whole picture, row of pictures, HTML page or block, Mermaid diagram or display formula frames that block in its status colour instead, lays nothing over it, and puts the number in the margin beside its top.
Only the number opens such a note's card: the pointer on the block shows none, and a click on a picture or page does what it does without a note.
There a click in the passage only places the caret, so the passage is edited as any text.
The card there sits over the whole passage and its pin, stays where it is while the pointer moves along them, and stays open while the pointer crosses the gap up to it, closing once the pointer is off that way.
A passage is annotated there too: Annotate first in the menu of any block's grip (`⠿`), Annotate on the visual editor's own selection toolbar, or Annotate selection while the selection is the visual editor's (always in Preview, and in Split while the source has none), opens the same note form in the page beside the passage (under a drawn block), with Save (⌘↵) and Save and revise now (⇧⌘↵).
The app cannot draw over the page, so the page draws the form (`src/editor/comments/annotation-form.tsx`) and the panel saves the note on the file's text as the source's Save does (`editor_panel/annotations/preview.rs`), refusing it with "The selected text changed" when an edit has moved the passage meanwhile.
A selection across blocks (list items, paragraphs, headings) quotes whole source lines where it takes in a line's first or last character, so a note on two list items keeps the first one's indent and marker (`  - *`), as the same selection in the source would.
Esc or a click outside closes it, and the words come back when the same passage is annotated again.
Comment on Overleaf stays the source's: the visual editor's Annotate writes a local note in a linked project too, as the source toolbar's Annotate does.

The Annotations panel (the titlebar's Annotations button, with the count of open notes, the status bar's Annotations counter, or Show annotations in the palette) lists the notes by file and section, each with its pin, its quote as the PDF reads it, its note, its status and where and when it was made.
The files come in order of their names and the notes in each in reading order, whichever file is open: a file no editor holds is read as saved, so opening a note's file from its card moves no card.
One fill glides from card to card under the pointer, across the gaps between them; the note last opened keeps its own ground instead.
Open, Resolved and All filter it, and Filter annotations narrows it by the words, the quote, the file or the author.
A card opens its passage in the editor (in a Markdown file's Preview, in its visual editor); resolving or reopening it, replying to it, and (for its author) editing or deleting it answer on the card, and a resolve, a reopen or a delete offers Undo in a toast.

The agent revises the passages the notes are on, a round at a time.
Revise from annotations (the panel's foot, ⇧⌘↵ in the panel, or the palette) asks it about every open note, and Save and revise now (⇧⌘↵ in the composer) about the note just written, three notes at a time, each in a read-only task of its own.
A note on a whole picture or row of pictures, or on an HTML page or block, goes to the Agent panel instead (`annotations/rounds/panel_handoff.rs`), since what it asks to change is mostly a file the passage only shows: the page, or the script that draws the picture.
The panel is shown and its composer sends "Revise from annotation 2" (with all the numbers when there are more, then any words typed as an answer or for trying again), queued behind a turn already running.
The Agent reads the notes with its annotation tools and edits the files under the permission mode chosen in the panel, so there is no proposal to accept, and its edits are undone by turn there.
The note stays open until it is resolved.
Save alone sends nothing, and a note on text, a Mermaid diagram or a display formula is asked as above.
While it works, the note reads "Revising…" and the panel shows the round's progress.
Its answer is a proposal, kept with the note in `.research/annotations.json` and offered with Review N proposals, or a question, which waits on the note's card with a field for the answer and Answer and revise.
A question a program connected over MCP asked (`docs/guide/agent-cli.md`) takes Send to <program> instead, and the answer goes to that program's `wait_for_activity`, never to the in-app agent.
The card then keeps the question and the answer, flashes Answer sent, and the note reads Answered.
Under the answer it says whether the program has received it, which is the first `wait_for_activity` call that hands it over (kept as `received` on the note's revision), is still to receive it, or is not connected now.
A program connected over MCP can be given a note instead of the in-app agent.
The note's composer shows Send to <program> beside Save and revise now (one button for each program connected, in the source editor and the PDF), saving the note and handing it over; an open note's card, in the Annotations panel and on its passage, offers the same.
That records the note as addressed to the program in its revision (state `requested`, the program's name in `agent`, and the time), in `.research/annotations.json`, which older builds read as an ordinary open note.
Revise from annotations and Save and revise now skip it, so the in-app agent never answers a note a program holds.
A program that subscribed to the `lattice://requests` resource is also sent `notifications/resources/updated` once the note is saved (`mcp_host::notify_requested`), so it need not be inside `wait_for_activity`.
The program finds it as a `request` event from `wait_for_activity` (annotation id, number, path, quote, note, intent, author), once under the same `since` cursor, and `list_annotations` names the program it went to (`requestedOf`); once that program or any other proposes or asks, the proposal's `program` names it, null for the in-app agent.
It may reply, propose (a proposal on a note addressed to it replaces the request) or edit the file directly.
The card says Sent while the request waits, then that the program received it (kept as `received` on the revision, the first `wait_for_activity` that hands it over), or that the program is not connected now; Send to the Agent instead takes the request back and asks the in-app agent.
Reviewing a proposal opens its card under the passage: the passage read with the agent's edits (each a toggle, and any that would change protected LaTeX held back, a citation offered for "Add a citation"), and the agent's reason.
A proposal a program connected over MCP made is signed with the name it connected under ("claude-code: …", "Proposed by claude-code" when it gave no reason, "claude-code suggests leaving the passage as it is."), and the in-app agent's with "Agent: …", in the source and in Preview alike.
The card ends where the lines do, inside the panel, and the passage is washed blue in exactly its mark's shape, so it reads as one colour from its first row to its last.
Accept (⌘↵) writes the edits still chosen as one undo step and resolves the note, Reject (⌫) keeps the passage, Try again… asks for another with what should change instead, and ↑ and ↓ move between the proposals waiting.
In a Markdown file's Preview the view lands on the passage's first line, the caret at its start, and the page draws the same card under the passage, across the text column (`src/editor/markdown/visual-proposal.tsx`, `gpui/islands/markdown/proposal.tsx`); it takes the keys, and its choices go to the same review (`md:review`, `md:review-action`).
In Split the source's card beside it is the one shown.
A round is a version: once no proposal waits, its files' text before and after it is kept, and the round is recorded in the project's history as one entry; when it accepted a proposal, the notice saying so offers Compare.
Revision rounds, in the panel's head once a round has settled and from that Compare, opens the rounds sheet: the rail lists Now (with a dot when the files changed since the last round), each round newest first with when it settled, how many annotations it asked about and what became of them, and the text before revisions; choosing one compares it side by side with the version before it, or an older one chosen under the comparison, each changed paragraph tagged with the accepted annotations behind it, the words dropped struck and the words added washed, ↑ ↓ stepping between them.
A round opens in History on its entry, and any version but Now can be restored after asking (in a project linked to Overleaf, saying that syncing then replaces the files there too): the open files' edits are saved first, the files are written as one history entry, and the project is brought up to date as after any restore.

## In the e2e scenario

Local annotations (`scenario/e2e/annotations.rs`): a passage of the chapter selected and annotated from the palette's Annotate selection, the note typed with native keys and saved with ⌘↵ into `.research/annotations.json`; its passage marked, its pin drawn beside its line and the status bar counting it; Show annotations opening the panel, which lists it; a second note typed and closed with Esc offered back as "Note discarded"; and the first resolved, taking it from the open list and the counter.

Block notes (`scenario/e2e/markdown_block_notes.rs`): a picture and an HTML page of a Markdown file annotated from their grips' menus; Save alone sending the Agent panel nothing; Save and revise now, and Revise from annotations, showing the panel and sending its page the blocks' numbers, while a note on text waits as a proposal; and a stand-in for the Agent reading the note with `list_annotations` and editing the page, which the Markdown page draws.

Revision rounds (`scenario/e2e/annotation_rounds.rs`): a note saved with Save and revise now, whose stand-in reply from the agent is kept as its proposal in round 1; the proposal's card opened under its passage, ⌘↵ writing it, resolving the note and settling the round as a version, and ⌘Z taking it back; the panel offering Revision rounds only once the round has settled; the Round 1 saved notice's Compare opening the rounds sheet, which compares round 1 with the text before it, the revised paragraph tagged with the note, and its Open in History showing the round's entry, opened; restoring Round 1 after asking (without the Overleaf wording, which a linked project's question carries), writing the round's text and reloading the open editor, restoring it again saying the files already read so and writing nothing, and restoring Before revisions putting the text back; then the agent's question on a second note, the answer sent from the note's field in the panel asking again and clearing the field, ⌘↵ on the card with every edit held back writing and deciding nothing, and ⌫ rejecting the proposal.
