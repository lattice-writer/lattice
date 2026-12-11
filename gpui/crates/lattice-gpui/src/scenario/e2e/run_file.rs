//! Running a code file (`src/run_file.rs`, `shell/commands/run_file_flow.rs`,
//! `terminal/panel/run.rs`): with a shell script in front the build chip's
//! command (⌘R) types the file's command into a Terminal tab named for the
//! file, shows no PDF and no "no .tex file" notice, and Stop interrupts it;
//! a second run reuses the tab; a name full of shell characters reaches the
//! program as one argument in the writer's own zsh; a document in front
//! still builds; a command the writer kept for a file replaces the default.
//! Shell scripts stand in for Python so the check needs no interpreter.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::{Fixture, Steps};
use crate::{
    scenario::Run,
    shell::commands::{RunCurrentFile, StopRun},
};

/// What the first tab named for `file` has on screen, and its key.
fn tab_text(
    shell: &gpui::Entity<crate::shell::Shell>,
    file: &str,
    cx: &gpui::App,
) -> Option<(usize, String)> {
    let panel = shell.read(cx).terminal().read(cx);
    let session = panel
        .sessions()
        .iter()
        .find(|session| session.file.as_deref() == Some(file))?;
    let text = session
        .screen
        .as_ref()?
        .read(cx)
        .terminal()
        .read(cx)
        .get_content();
    Some((session.key, text))
}

impl Run {
    async fn run_file(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        std::fs::write(root.join("hello.sh"), "echo hello-from-run-file\n")?;
        std::fs::write(
            root.join("slow.sh"),
            "trap 'echo got-interrupt; exit 130' INT\necho slow-started\nwhile true; do sleep 1; done\n",
        )?;
        let awkward = "it's a $HOME `name` (1).sh";
        std::fs::write(
            root.join(awkward),
            "printf 'args=%s first=[%s]\\n' \"$#\" \"$0\"\n",
        )?;

        // The chip, ⌘R and the palette run the file in front.
        self.open(cx, &root.join("hello.sh"), None)?;
        self.pause(cx, Duration::from_millis(500)).await;
        let runnable = cx.update(|cx| self.shell.read(cx).runnable_file(cx).is_some());
        let tabs_before = cx.update(|cx| self.shell.read(cx).terminal().read(cx).sessions().len());
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let printed = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.contains("hello-from-run-file"))
            })
            .await;
        let (labels, pdf_shown) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let labels: Vec<String> = shell
                .terminal()
                .read(cx)
                .sessions()
                .iter()
                .map(|session| session.label())
                .collect();
            (labels, shell.view_on_screen("pdf", cx))
        });
        steps.check(
            "Run on a shell script types its command into a Terminal tab named for the file and raises no PDF",
            runnable
                && printed
                && labels.iter().any(|label| label == "hello.sh")
                && labels.len() == tabs_before + 1
                && !pdf_shown,
            json!({ "runnable": runnable, "printed": printed, "tabs": labels, "pdf_shown": pdf_shown }),
        );

        // The chip is back to Run once the script has ended, and a second run
        // reuses the tab.
        let ended = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                !shell
                    .read(cx)
                    .build_panel()
                    .read(cx)
                    .is_file_running("hello.sh")
            })
            .await;
        let key = cx.update(|cx| tab_text(&self.shell, "hello.sh", cx).map(|(key, _)| key));
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let twice = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.matches("hello-from-run-file").count() >= 2)
            })
            .await;
        let after = cx.update(|cx| {
            (
                self.shell.read(cx).terminal().read(cx).sessions().len(),
                tab_text(&self.shell, "hello.sh", cx).map(|(key, _)| key),
            )
        });
        steps.check(
            "a finished run leaves the chip on Run, and the next run types into the same tab",
            ended && twice && after.0 == tabs_before + 1 && after.1 == key,
            json!({ "ended": ended, "ran_twice": twice, "tabs": after.0, "key": [key, after.1] }),
        );

        // Stop: SIGINT reaches the script, which says so and ends.
        self.open(cx, &root.join("slow.sh"), None)?;
        self.pause(cx, Duration::from_millis(500)).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let started = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "slow.sh", cx)
                    .is_some_and(|(_, text)| text.contains("slow-started"))
                    && shell
                        .read(cx)
                        .build_panel()
                        .read(cx)
                        .is_file_running("slow.sh")
            })
            .await;
        self.dispatch_to_shell(cx, &StopRun)?;
        let interrupted = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                tab_text(shell, "slow.sh", cx)
                    .is_some_and(|(_, text)| text.contains("got-interrupt"))
                    && !shell
                        .read(cx)
                        .build_panel()
                        .read(cx)
                        .is_file_running("slow.sh")
            })
            .await;
        steps.check(
            "while a script runs the chip reads Stop, and Stop interrupts it and returns to Run",
            started && interrupted,
            json!({ "started": started, "interrupted": interrupted }),
        );

        // A name full of shell characters is one argument in the writer's zsh.
        self.open(cx, &root.join(awkward), None)?;
        self.pause(cx, Duration::from_millis(500)).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let one_argument = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, awkward, cx)
                    .is_some_and(|(_, text)| text.contains(&format!("args=0 first=[{awkward}]")))
            })
            .await;
        steps.check(
            "a file name with quotes, spaces, a dollar sign and backticks runs as itself in the login shell",
            one_argument,
            json!({ "awkward": awkward, "ran": one_argument }),
        );

        // The writer's own command replaces the default and is kept by
        // project and path, never read from the project.
        let key_root = root.to_string_lossy().into_owned();
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(
                    &key_root,
                    "hello.sh",
                    Some("echo custom-for-{file}".into()),
                )
            })
        });
        self.open(cx, &root.join("hello.sh"), None)?;
        self.pause(cx, Duration::from_millis(500)).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let custom = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.contains("custom-for-hello.sh"))
            })
            .await;
        let kept = cx.update(|cx| {
            crate::settings::get(cx)
                .run_command(&key_root, "hello.sh")
                .map(str::to_owned)
        });
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(&key_root, "hello.sh", None)
            })
        });
        let forgotten = cx.update(|cx| {
            crate::settings::get(cx)
                .run_command(&key_root, "hello.sh")
                .is_none()
        });
        steps.check(
            "a command kept for a file runs in its place, and restoring the default forgets it",
            custom && kept.as_deref() == Some("echo custom-for-{file}") && forgotten,
            json!({ "ran_custom": custom, "kept": kept, "forgotten": forgotten }),
        );

        // A document in front is not runnable: the chip builds it.
        self.open(cx, &root.join("chapters/intro.tex"), None)?;
        self.pause(cx, Duration::from_millis(500)).await;
        let document_runs = cx.update(|cx| self.shell.read(cx).runnable_file(cx).is_some());
        steps.check(
            "a .tex file in front is not run, so the chip still builds it",
            !document_runs,
            json!({ "runnable": document_runs }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `run_file` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 40,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/run_file.rs",
        "gpui/crates/lattice-gpui/src/shell/commands/run_file_flow.rs",
        "gpui/crates/lattice-gpui/src/terminal/panel/run.rs",
        "src-tauri/lattice-core/src/run_file.rs",
    ],
    run: |run, cx, steps, fixture: &Fixture| Box::pin(run.run_file(cx, steps, &fixture.root)),
};
