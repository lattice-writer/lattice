# Lattice User Guide

Lattice is a writing app for LaTeX and Typst papers on the Mac. Your paper stays an ordinary folder on disk; Lattice adds the PDF beside it, your papers and citations, version history, Overleaf sync and an AI agent.

This guide covers the main tasks, one page each, for Lattice on the Mac. Lattice ships often, so the guide is updated with every release; **Help › What's New in Lattice** lists what changed in the version you run. Lattice's own menu opens it from **Help › User Guide**. 中文版：[Lattice 使用指南](zh-CN/README.md)。

## Getting started

- [Getting started](getting-started.md): install Lattice and TeX, open or create a project, the Get started checklist.
- [Panels and workspaces](workspaces.md): arrange panels, save layouts, rename or delete a workspace.

## Writing

- [Writing](writing.md): the editor, Source and Visual, outlines, code files and notes.
- [Boards](boards.md): whiteboards in your project.
- [History and Compare versions](history.md): undo any change, save versions, compare two of them, track changes.

## Building and PDF

- [Building and fixing errors](building.md): `⌘S`, the PDF beside your source, build problems, auxiliary files, exporting.
- [Typst documents](typst.md): write and build `.typ` files.

## Citations and Papers

- [Citations and papers](citations.md): `⌘⇧K` and `⌘⇧L`, how `bibcite` resolves and verifies references, the Papers library, Zotero and Check references.

## Agent

- [The Agent](agent.md): Claude Code, Codex or your own model, working on your paper, building custom panels and customizing the window.
- [A CLI with Lattice's tools](agent-cli.md): lend a terminal CLI your project's files, selection, build diagnostics and bibliography over MCP.

## Overleaf and Remote

- [Overleaf sync](overleaf.md): open an Overleaf project, upload one, how sync and `.overleafignore` behave, and Git bridge sync.
- [Web UI and remote access](web-ui.md): run Lattice headlessly on a Linux server behind Lattice-web-ui, or hand a workspace to your browser.

## Settings

- [Settings and shortcuts](settings-and-shortcuts.md): where each setting lives (including Terminal and Interface), and the keys worth learning.
- [Plugins and themes](plugins-and-themes.md): themes, code themes, command plugins, API level 2 panels and Agent-built panels.

## Troubleshooting

- [Troubleshooting and FAQ](troubleshooting.md): what to try when something goes wrong, and how to report it.

## Developing plugins

For people who want to write a plugin or a theme and list it in the Lattice market.

- [Your first plugin](plugin-development.md): build a hello-world plugin, run it from its folder, read its logs.
- [Plugin manifest and API](plugin-reference.md): permissions, calling Lattice, results and actions.
- [Publishing a plugin](plugin-publishing.md): reproducible packs, the registry pull request, review, signing, updates and the kill switch.
- [Making a theme](theme-development.md): write a `lattice-theme.json`, try it, publish it.

> Screenshots show Lattice in light mode, with the bundled tutorial paper open. Your window may differ slightly by version and theme. On Windows and Linux, Lattice is still the classic app, which looks much the same but differs in places this guide doesn't cover.
