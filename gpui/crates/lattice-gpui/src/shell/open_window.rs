//! Making a window and its shell.

use std::path::PathBuf;

use gpui::{
    AnyWindowHandle, App, AppContext as _, Entity, Global, WindowBounds, WindowOptions, px, size,
};

use super::{Shell, windows};

/// Set while a window left behind the one in front takes its project.
#[derive(Default)]
struct Behind(bool);

impl Global for Behind {}

/// Whether what opens now stays behind: a window a project's layout restores
/// then (its PDF's, its Agent's) must not activate the workspace, which would
/// bring it in front of the window the writer is in.
pub(crate) fn leaving_behind(cx: &App) -> bool {
    cx.try_global::<Behind>().is_some_and(|behind| behind.0)
}

pub(crate) fn leave_behind<R>(cx: &mut App, take: impl FnOnce(&mut App) -> R) -> R {
    cx.default_global::<Behind>().0 = true;
    let taken = take(cx);
    cx.default_global::<Behind>().0 = false;
    taken
}

impl Shell {
    pub fn open_window(
        root: Option<PathBuf>,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Shell>)> {
        Self::open_window_with(root, None, cx)
    }

    /// A window at `place`, else where the last one was left (1440×900 by
    /// default) when it is the launch's first (`windows::launch_bounds`).
    pub fn open_window_with(
        root: Option<PathBuf>,
        place: Option<windows::Place>,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Shell>)> {
        Self::open_window_as(root, place, true, cx)
    }

    /// [`Shell::open_window_with`]. Without `front`, a Mac window is not put
    /// on screen and takes no keyboard: the caller orders it
    /// (`native::order_behind`). Other systems show it either way.
    pub(super) fn open_window_as(
        root: Option<PathBuf>,
        place: Option<windows::Place>,
        front: bool,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Shell>)> {
        let (bounds, display_id) = match place {
            Some(place) => (WindowBounds::Windowed(place.bounds), place.display),
            None => windows::launch_bounds(cx),
        };
        // GPUI puts a full-screen window into full screen whether or not it
        // shows it, which can switch the screen to that space.
        let bounds = if front {
            bounds
        } else {
            WindowBounds::Windowed(bounds.get_bounds())
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id,
            window_min_size: Some(size(px(windows::MIN_WIDTH), px(windows::MIN_HEIGHT))),
            titlebar: windows::titlebar_options(),
            focus: front,
            show: front || !cfg!(target_os = "macos"),
            ..Default::default()
        };
        let (window, shell) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        })?;
        window.update(cx, |_, window, cx| {
            let closing = shell.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                closing
                    .update(cx, |shell, cx| shell.should_close(window, cx))
                    .unwrap_or(true)
            });
        })?;
        shell.update(cx, |_, cx| {
            cx.on_app_quit(|shell, cx| {
                for editor in shell.open_editors() {
                    editor.update(cx, |editor, cx| editor.write_before_quit(cx));
                }
                shell.settle_images_at_quit(cx);
                async {}
            })
            .detach();
        });
        windows::register(window, &shell, cx);
        window.update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| match root {
                Some(root) => shell.open_project(root, window, cx),
                None => shell.show_welcome(None, window, cx),
            });
        })?;
        Ok((window, shell))
    }
}
