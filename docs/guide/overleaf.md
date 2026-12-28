# Overleaf sync

Lattice syncs with Overleaf both ways. Your co-authors keep working on Overleaf and don't need Lattice; their edits, comments, chat and tracked changes show up in Lattice as they happen.

## Connect

Open **Settings › Overleaf** and choose **Connect to Overleaf**. You sign in on Overleaf's own page; Lattice never sees your password. Once connected, the page shows **Connected as** your account, with **Sign out**.

![Settings › Overleaf with Connect to Overleaf, Sync mode and the delete rule](images/en-overleaf-settings.webp)

## Open an Overleaf project

1. Choose **Open from Overleaf** in the project menu or the **File** menu, or click the cloud button in the title bar (**Open a project from Overleaf**).
2. Search your projects, or paste a project's link. Projects shared with you as invitations are listed too; accept the invitation on Overleaf first. **Show archived** lists archived projects as well.
3. Under **Download to**, **Choose…** where the local copy goes (`Documents/Overleaf Projects` to start with), then **Open**, or **Open in this window** to open it as a tab of the window you're in.

Lattice downloads the project into an ordinary folder and keeps that folder linked. A project you already have a linked copy of says **Opens your local copy at** its folder, and opening it syncs that copy instead of downloading again. If the download folder already holds files that aren't linked to Overleaf, Lattice asks first: **Link this folder** links them, keeping files that differ side by side and overwriting nothing; **Download a new copy** downloads a fresh copy instead.

## Put a local project on Overleaf

With the project open, choose **Open from Overleaf** and, in the same dialog, **Upload this project to Overleaf**. Give it a name, choose **Upload and connect**, and confirm. The folder stays where it is and is linked to the new Overleaf project.

## How sync behaves

Set in **Settings › Overleaf**:

- **Sync mode**: **Live sync** sends and receives edits as you type. **Manual** syncs only when you choose **Sync now** (in the status bar): it first opens **Review changes**, which lists the files that would change with a diff of each, and **Apply** applies them. A badge says **New changes on Overleaf** when there is something to take in.
- **When you delete a file here**: **Ask before deleting** (the default), **Delete on Overleaf too**, or **Keep it on Overleaf**. Overleaf's history keeps a copy either way.
- **Pause syncing** stops syncing until you choose **Resume syncing**; the page also shows when it **Last synced**.

Behind a proxy, live sync goes through the same one as the rest of the Overleaf sync: `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`, or else your computer's network settings. On a Mac that includes a proxy configured by a PAC file and the list of hosts that bypass the proxy; on Windows and Linux a PAC file is not read.

To pause a project's sync, open the menu on the title bar's Overleaf button (the arrow beside the cloud) and choose **Pause sync**. While it is paused, the button shows a crossed-out cloud, its menu says **Sync paused** and offers **Resume sync** instead, and a click on the cloud itself resumes too.

The status bar says whether a file has reached Overleaf: **Saved and synced**, or **Saved, syncing…** while it is on its way. Click it to **Pause syncing**, or, while it reads **Saved, sync paused**, to **Resume syncing**. The project menu and the command palette (`⌘K`) have **Pause Overleaf sync** and **Resume Overleaf sync** too. A pause holds for that project until you resume, across restarts. Resuming syncs at once (in **Manual** mode it opens **Review changes**), and what changed on both sides while paused is merged as below.

When Overleaf answers "too many requests" and says how long to wait, live sync waits that long, between 30 seconds and 5 minutes. Meanwhile, pointing at the title bar's Overleaf button shows **Overleaf asked to wait, retrying in N s**, its dot turns amber, and the waiting sync goes out as soon as the wait ends.

When the same file changed on both sides between syncs, Lattice merges the two against the last synced version: prose (.tex, Markdown, text) sentence by sentence, other text files line by line. Edits to different sentences, even in the same paragraph, both survive. Only a spot you both rewrote is marked, in the file itself, with your text and Overleaf's tinted side by side and **Keep mine**, **Keep theirs** and **Keep both** on it; the sync opens the first marked file there. The text from before the merge is kept under `.research/overleaf-conflicts/`, which never syncs.

When a figure or another binary file changed on both sides, the newer copy stays and the other is set aside. A notice says whose copy stayed, with **Use mine** or **Use Overleaf's** to swap.

The PDF that a main document builds never syncs, for every main document in the project. A PDF your source includes as a figure still syncs.

Overleaf refuses some file names, such as one with a backslash or an asterisk, or one starting or ending with a space. Such a file stays on this Mac and everything else keeps syncing; a warning names the file and the rule it breaks. Rename it to sync it. Uploading a project with such a name to Overleaf asks you to rename them first.

## Keep files off Overleaf (`.overleafignore`)

A `.overleafignore` file at the project's root lists files and folders that stay on this Mac and never sync with Overleaf. It uses standard `.gitignore` pattern syntax, and `.overleafignore` itself never syncs either.

![How .overleafignore filters Overleaf sync](images/diagram-overleafignore.svg)

### Quick way: from the file tree

To leave a file or folder out without writing patterns by hand, right-click it in the Project tree and choose **Don't sync to Overleaf**. Lattice appends its pattern to `.overleafignore`, and the row shows a crossed-out cloud. Right-clicking the same row and choosing **Sync to Overleaf again** removes the pattern.

### Pattern syntax reference

| Pattern | What stays local |
| --- | --- |
| `/notes.md` | Only `notes.md` at the project root |
| `drafts/` | Any folder named `drafts` and everything inside it |
| `*.log` | Every file ending in `.log` anywhere in the project |
| `figures/raw/**` | Everything nested under `figures/raw/` |
| `!drafts/final.tex` | Re-include a specific file matched by an earlier rule |
| `# comment` | Ignored comment line |

Example `.overleafignore` at the root of a paper project:

```gitignore
# Scratch notes and local drafts
/notes.md
drafts/

# Raw data and heavy scripts you don't need on Overleaf
data/raw/
scripts/

# Keep one specific file synced even though drafts/ is ignored
!drafts/appendix-proof.tex
```

### How `.overleafignore` behaves during sync

- **Never deletes automatically**: leaving a file out never deletes it on either side, whatever **When you delete a file here** is set to. Your local copy stays, and if Overleaf already has a copy, Overleaf keeps it too: the next sync says **Overleaf still has a copy**.
- **Optional cleanup on Overleaf**: that notice offers **Remove from Overleaf**, which deletes Overleaf's copy only if nobody has edited it there since the last sync. If a co-author changed it since, Lattice leaves it untouched and tells you.
- **Co-author additions**: if a co-author adds or edits a file on Overleaf that matches one of your rules, Lattice does not download it and names it in the sync summary.
- **Re-including later**: remove the rule (or choose **Sync to Overleaf again**), and the next sync merges both sides' edits against the last version you agreed on.

> [!WARNING]
> If `.overleafignore` excludes a file your main document needs to build — such as an `\input` chapter, a figure or your `.bib` file — Lattice warns you that Overleaf's compile won't find it. Excluding a separate copy of the paper (such as an arXiv export folder with its own `main.tex`) does not trigger a warning.

> [!TIP]
> You never need to list `.research/` or your main document's compiled PDF in `.overleafignore` — Lattice already keeps both off Overleaf automatically.

## Comments, suggestions and chat

Comments and suggestions from Overleaf appear in the margin of the source and in the Overleaf panel (**Comments**, **Suggestions**, **Chat** and **Local notes**, the notes kept on this computer, such as those an outside program leaves). For a linked project, **View › Margin Review** chooses how much the margin shows: **Auto**, **Markers Only** or **Off**.

To comment for your co-authors, select a passage in the source and choose **Comment on Overleaf** in the toolbar beside it. You write the comment in a small box beside the passage, so the sentence stays in view; send it with `⌘↵` and you are back in the text where you left off. The comment is anchored on that passage on Overleaf. If you cut or delete a commented passage, its comment loses its place, as on Overleaf: the margin no longer marks it and the Comments panel shows it as **(this comment's text was removed)**. Undo, or pasting the same text back where it was, puts the comment back on it. **Annotate** in the same toolbar saves a note only you see. A saved note's card has **Share to Overleaf**, which posts the note as an Overleaf comment on its passage. The text of a note and its replies can be selected and copied with `⌘C`.

## Sync through git

If your Overleaf plan includes the git integration, a linked project can sync through Overleaf's git bridge instead. Lattice then syncs the project's own git repository, so your commits and their history reach Overleaf.

1. In Overleaf, create a git token under **Account Settings › Git integration**.
2. With the project open, go to **Settings › Overleaf › Git sync**, set **Sync files with** to **Git bridge**, paste the token into **Git token** and choose **Save**. The token is kept in the macOS keychain; **Remove token** deletes it from there.

In this mode you commit your own work, and **Sync with Overleaf** fetches Overleaf's commits, merges them and pushes yours, without opening **Review changes** first. Lattice never commits your edits for you: files with uncommitted changes are listed after a sync, and they don't go to Overleaf. Live editing, chat and Overleaf comments are off, and syncing is always manual; **Annotate** still keeps notes on this Mac. In the history's **Versions** view, commits that are on Overleaf but not yet merged are marked **On Overleaf, not merged yet**.

When you and a co-author changed the same lines, the merge stops and the file opens in the editor at the first marked spot. Each spot offers **Keep mine**, **Keep theirs** and **Keep both**. A notice then stays up until you choose one of its two buttons:

- **Finish merge** commits the merge and sends it to Overleaf. It refuses while a file still has conflict markers. A figure or PDF that changed on both sides keeps your version.
- **Cancel merge** asks first, then puts the project back as it was before the sync and drops the spots you resolved. Overleaf keeps its changes, and the next sync merges them again.

To find the marked spots again later, choose **Sync with Overleaf**: it opens the file at the first spot still marked.
