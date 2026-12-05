# A CLI with Lattice's tools

A coding CLI you run in Lattice's terminal — `claude`, `codex`, `agy` — keeps its own terminal interface, skills, subagents and slash commands, and that is usually why you run it there. What it does not have is your project as Lattice sees it: the open document and its caret, the build's diagnostics, the compiled PDF's page, the bibliography Lattice verifies. **Lattice tools in the terminal**, a section at the foot of **Settings › Agent › MCP**, lends it those through [MCP](https://modelcontextprotocol.io), the protocol claude code and other CLIs already speak for tools.

The host is **off** until you turn it on. Once on, Lattice listens on a socket in its own support folder — mode `0600`, in a folder only you can read, and only while Lattice runs with the host on. Turning it off closes the socket at once.

## Set it up

1. Open **Settings › Agent › MCP**, and under the connections, in **Lattice tools in the terminal**, turn **MCP host** on. Lattice tells you what a client may do before it does; every call is written to its log, which the same section opens.
2. Copy the **Setup command** the page shows and run it in Terminal:

   ```
   claude mcp add lattice -- "/Applications/Lattice.app/Contents/MacOS/lattice-mcp-bridge" "/Users/you/Library/Application Support/app.leo1oel.lattice/mcp/6f0c…e9.sock"
   ```

   The command names two things: the bridge, a small program that lives beside Lattice's own and only carries messages, and this session's socket. The path and the token in the socket's name are Lattice's own; the page fills both in, so copy it rather than typing it.
3. Start `claude` in Lattice's terminal (`⌃\``) and ask it to read a file, or run `/mcp` to see `lattice` connected. The tools appear as `mcp__lattice__read_file` and so on.

Another MCP client takes the same two arguments — the bridge, then the socket — wherever it registers servers. The socket changes when Lattice quits: the session ends, and a client registered with a path from an earlier session has to be pointed at the new one, which **Settings › Agent › MCP** shows again under **Lattice tools in the terminal**.

## What it can do

Reading:

- `read_file` — a text file of the open project.
- `read_document` — the document in front, its path, its text and the caret.
- `read_selection` — what you have selected, and the lines it spans.
- `compile_status` — how the last build ended, with each problem's file, line, severity and message.
- `pdf_position` — the page of the compiled PDF on screen and how many pages it has.
- `search_literature`, `cite`, `upgrade_bibliography` — the same literature lookup and bibliography changes the Agent's panel has: a citation is resolved and verified by Lattice, and `upgrade_bibliography` replaces preprints with their published records.

Writing:

- `write_file` — a text file in the open project, from scratch or over what is there.
- `reveal_line` — puts the caret on a line of the open document and scrolls it into view, so you see what the CLI is talking about.

Nothing else is reachable. A path outside the project is refused, and so is a `..` that would leave it. The bibliography's `.bib` file is not writable: entries go in through `cite` and `upgrade_bibliography`, which parse and verify them. There is no tool for a figure, a slide, the board or Overleaf, and no way to open another project.

One client at a time: while a CLI is connected, a second connection is refused with a message saying so, so a stray `claude` in another terminal cannot take over the one you are using.

## What is logged

Every call goes into Lattice's log (**Settings › Logs**, or **Open log** in the MCP host's section of **Settings › Agent › MCP**) as a line with the tool's name and the path it touched, and whether it was refused. The log holds no file contents.

## Where Lattice's own tools differ from the Agent's

The Agent's panel gets its tools from Synara, and Synara declares them in its own source, which Lattice ships as a pinned build. This host declares its tools in Lattice, so the two catalogs are written twice: the bibliography tools run the same code (Lattice resolves and verifies every citation either way), but a tool added to one list is not automatically in the other. A native CLI gets the writing surface above; the panel keeps the canvas, slide, figure and Overleaf tools it had.
