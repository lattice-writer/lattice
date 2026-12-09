# Windows (classic app)

Windows runs the classic Tauri app, not the native Mac app; this page covers the host, the installer and how it is built and checked.


Windows support currently covers project file operations, PDF reads, process
supervision, a ConPTY terminal and discovery of installed TeX distributions.
It requires Windows 10 version 1809 or later (Windows 11 recommended).

This is an experimental target. Releases whose Windows installer checks pass
also provide a per-user x64 NSIS installer, clearly marked experimental.
Download the `windows-x64-experimental-setup.exe` and its matching `.sha256`
from [GitHub Releases](https://github.com/lattice-writer/lattice/releases). Release
downloads need no GitHub account and have no Actions artifact expiry.
The installer is **unsigned**: SmartScreen may show an unknown-publisher warning.
Check the source and checksum before deciding whether to run it; do not disable
Windows security protections. See the matching `.README.txt` asset for setup.

There is no Windows auto-update: download each new version manually.
Authenticode signing and Windows updater support are separate future work.
The existing macOS/Linux release jobs are unchanged.
The embedded Agent remains disabled because its bibliography protection relies
on the macOS sandbox. One-click setup installs TeX Live for the current user
(no administrator prompt, cancellable) and the managed paper tools, and installs
a missing package with `tlmgr` or MiKTeX's package manager. The optional rtex
live preview is still macOS-only.

## TeX distributions

TeX Live and MiKTeX both work. MiKTeX's `latexmk` and `texcount` are Perl
scripts, and MiKTeX does not ship Perl: install one such as
[Strawberry Perl](https://strawberryperl.com/) or builds fail. MiKTeX also asks
before installing each missing package, and that dialog holds the build until
Lattice stops it after five minutes. In MiKTeX Console, set
**Settings → Always install missing packages on-the-fly**.

## Running from source

`pnpm tauri dev` needs the pinned Synara checkout described in
`CONTRIBUTING.md`. The first run stages Synara, which can take longer than the
180 seconds Tauri waits for the dev server, so stage it once on its own first:

```powershell
pnpm prepare:runtime:dev
pnpm tauri dev
```

## Installer builds and checks

See [the installer implementation](#installer-implementation) below for
triggers, isolated install/uninstall checks, public release assets and limits.
PR/manual builds provide a checked Actions ZIP (GitHub login required, 14-day
retention); only a successful upstream release can publish permanent assets.

To build locally after installing the prerequisites below:

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --bundles nsis --config src-tauri/tauri.windows.conf.json
```

The build stages a SHA-256-verified standalone Node with its redistribution
license and the frozen Open Slide runtime. It does not need a Synara checkout
and does not bundle its unavailable Agent server, Pandoc or uv. Interface fonts
are open-licensed. No private fonts, signing secrets or product-license keys
are loaded by the Windows workflow.

## Host checks

Install the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/),
the repository's pinned Rust toolchain, Node and pnpm. From the repository root:

```powershell
pnpm install --frozen-lockfile
New-Item -ItemType Directory -Force src-tauri/synara-runtime | Out-Null
Set-Content src-tauri/synara-runtime/placeholder.txt 'Compilation checks only'
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

The stub is sufficient for compilation and tests; it does not supply the bundled
Agent or presentation runtime. Link tests need Developer Mode or permission to
create Windows symbolic links. The Windows CI job runs these host checks without
packaging or publishing a binary. Its native tests exercise Unicode paths,
reparse-point refusal, atomic writes, file identities, process Job Objects and
ConPTY execution, resizing and window ownership.

## Installer implementation

Status: implementation of the proposal approved in
[#755](https://github.com/leo1oel/lattice/pull/755#issuecomment-6750626845),
following the experimental Windows host merged in #702.

### Downloads

Successful upstream releases receive four public, non-expiring assets:

- `Lattice_<version>_windows-x64-experimental-setup.exe`: unsigned x64 NSIS installer;
- matching `.sha256`, `.build-info.json` and `.README.txt` assets with the
  checksum, source commit, Actions run and installation/SmartScreen notes.

The names and asset labels explicitly say experimental. Users do not need a
GitHub account to download them. The application retains the upstream name,
identifier and release version. No Windows-specific version is introduced.

The installer is per-user and needs no administrator privileges. Microsoft Edge
WebView2 is required; NSIS offers the official bootstrapper if it is missing.
Windows 10 1809 or later is required; Windows 11 is recommended. LaTeX compiles
with a TeX distribution: Lattice's setup dialog installs TeX Live for the current
user (no administrator prompt), or install TeX Live or MiKTeX yourself. The
embedded Agent stays off, rtex is unavailable, and updates are manual.

This build is unsigned. SmartScreen may warn about the unknown publisher.
Verify the asset's origin and SHA-256 before deciding whether to run it;
do not disable SmartScreen or antivirus. Authenticode, signed updater artifacts,
Windows update metadata and enabling the updater remain separate future work.

### Independent workflow

`.github/workflows/windows-installer.yml` follows a successful upstream `Release`
workflow using `workflow_run`, checking out that run's exact `head_sha` and
verifying its tag still resolves to the same commit and version. A Windows
failure cannot prevent or retract the already published Mac release.

`workflow_dispatch` and packaging-related `pull_request` runs execute the same
checks without publishing. No `pull_request_target` code execution is used.
All successful builds also keep an Actions ZIP for 14 days; that convenience
download requires a GitHub login and expires. It is not the public release channel.

Builds have read-only repository permissions and no repository secrets. They use
the pinned Rust toolchain, Node/pnpm setup conventions, frozen pnpm lockfiles,
MSVC/Windows SDK on the hosted runner and a separate Windows release cache.
Open-licensed interface fonts are used. There are no private fonts or baked-in
product-license keys.

Only the final `attach` job gets `contents: write`, after all installation and
native checks passed. It downloads the exact artifact ID from that run and
executes publication code from the trusted workflow revision, never code in an
artifact or contributor revision. It checks metadata, executable signature
bytes and checksum again, rejects foreign/failed/manual/non-tag contexts, and
resolves the published release's tag to the tested commit before uploading.
Reruns replace only the four exact versioned Windows names. Mac/Linux assets,
release text and `latest.json` are not edited.

### Supported runtime preparation

The Windows Tauri overlay selects NSIS/current-user installation and disables
updater artifacts without changing the base configuration. Its preparation hook
stages only the runtimes Windows supports:

- a standalone `node.exe`, using the same pinned archive table and SHA-256
  verification as Synara, plus `licenses/Node-LICENSE.txt`;
- the existing Open Slide runtime, with frozen installation, link
  materialization, pruning and its real module-graph check.

Node remains under `synara-runtime/bin`, the location already resolved by the
native presentation supervisor. The manifest explicitly marks the Agent
unavailable; no compilation stub or Synara server is shipped. No Pandoc, uv,
Word export, ARM64 package or portable/MSI package is added.

### Gates before a download is published

On a disposable Windows runner, the workflow:

1. Builds exactly one NSIS installer and installs it silently into an isolated
   per-user directory. It refuses an existing Lattice installation/process.
2. Checks the installed application version, Node pin/version/license,
   presentation inventory, Agent-free manifest and loose-font rules.
3. Runs Open Slide's existing module-graph check with the **installed Node**.
4. Starts the **installed executable** from its installation directory and
   drives its real WebView2/IPC through Playwright CDP. On elevated hosted
   runners, WebView2 150+ ignores environment overrides, so a temporary HKLM
   additional-arguments value enables a loopback port for `research-writer.exe`
   only. The test refuses an existing value and removes its own value in
   `finally`; the script refuses to run outside a disposable Windows runner.
   No wildcard policy, application debug hook or installer setting is added.
5. Opens and reads the tutorial, verifies the Agent is unavailable, enters and
   leaves native fullscreen with F11, round-trips Unicode file replacement,
   executes a real ConPTY shell command and resize, and starts Open Slide
   through the installed native host's resource paths.
6. Uninstalls and checks that the executable and registration are gone.
7. Only then creates the checksum/metadata/instructions and uploads the checked
   installer. Failures retain diagnostic logs/screenshots, not an installer.

The runner does not install TeX or assert that a LaTeX build succeeds. That
integration check can be added separately once its CI cost is agreed. The
workflow also does not establish consumer SmartScreen reputation.

Before calling Windows support stable, manually test a clean Windows 11 account:
download without signing in, verify SHA-256, inspect publisher/SmartScreen
behavior, install without elevation, test WebView2 bootstrap if absent, open a
project, compile it with separately installed TeX Live, exercise window controls,
terminal and presentations, then uninstall and confirm project files remain.
A hosted-runner check is not a substitute for this clean-machine review.
