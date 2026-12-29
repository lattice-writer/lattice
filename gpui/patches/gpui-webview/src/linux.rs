//! Linux hosts Wry's WebKitGTK view in an X11 child window of the GPUI window.
//!
//! GTK cannot embed into a Wayland surface it does not own, so the GPUI application must
//! run on X11 (natively or through XWayland).

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use gpui::{
    App, Bounds, FocusHandle, Global, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Subscription, Window, WindowId, point, px,
};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle,
};
use x11::xlib;

/// How often pending GTK events are dispatched between GPUI frames.
const GTK_POLL_INTERVAL: Duration = Duration::from_millis(16);

/// Marks that GTK is initialized and its main loop is driven by GPUI, and holds every webview
/// built since with the GPUI window it was built in, to take out of GPUI's windows before the
/// application quits or when that window closes.
struct GtkMainLoop {
    webviews: RefCell<Vec<(WindowId, Weak<wry::WebView>)>>,
}

impl Global for GtkMainLoop {}

/// Initialize GTK on the X11 backend once and drive its main loop from GPUI.
pub(crate) fn ensure_gtk(cx: &mut App) -> wry::Result<()> {
    if cx.has_global::<GtkMainLoop>() {
        return Ok(());
    }

    if !gtk::is_initialized_main_thread() {
        // Wry downcasts the default GDK display to X11.
        gtk::gdk::set_allowed_backends("x11");
        gtk::init().map_err(|error| wry::Error::Io(std::io::Error::other(error)))?;
    }

    cx.set_global(GtkMainLoop {
        webviews: RefCell::new(Vec::new()),
    });
    // GPUI destroys its windows, and every X11 window inside them, as it quits; Wry's views
    // live on past that until the application is torn down, and GTK's next request for one
    // (a resize, its destruction) names a window that no longer exists, which GDK aborts the
    // process on. Quit observers run before the windows are destroyed.
    cx.on_app_quit(|cx| {
        if let Some(gtk) = cx.try_global::<GtkMainLoop>() {
            for (_, webview) in gtk.webviews.borrow().iter() {
                if let Some(webview) = webview.upgrade() {
                    detach_from_surface(&webview);
                }
            }
        }
        async {}
    })
    .detach();
    // Closing one window destroys its X11 tree the same way, while its webviews' entities are
    // released only later. GPUI's request to destroy that tree is sent only when the window is
    // dropped, after its window-closed observers run, so moving Wry's windows out here keeps
    // them, as at quit; GDK then never sees them destroyed.
    cx.on_window_closed(|cx, closed| {
        if let Some(gtk) = cx.try_global::<GtkMainLoop>() {
            for (window, webview) in gtk.webviews.borrow().iter() {
                if *window == closed && let Some(webview) = webview.upgrade() {
                    detach_from_surface(&webview);
                }
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
            cx.background_executor().timer(GTK_POLL_INTERVAL).await;
        }
    })
    .detach();

    Ok(())
}

/// Remember `webview`, built in `window`, so it is taken out of GPUI's windows before the
/// application quits or `window` closes.
pub(crate) fn track(webview: &Rc<wry::WebView>, window: WindowId, cx: &App) {
    if let Some(gtk) = cx.try_global::<GtkMainLoop>() {
        let mut webviews = gtk.webviews.borrow_mut();
        webviews.retain(|(_, webview)| webview.strong_count() > 0);
        webviews.push((window, Rc::downgrade(webview)));
    }
}

/// WebKitGTK answers `prefers-color-scheme` from GTK's preference, which GTK 3 does not
/// read from the desktop, so without this every page renders light.
pub(crate) fn set_theme(theme: wry::Theme) {
    use gtk::prelude::GtkSettingsExt as _;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(matches!(theme, wry::Theme::Dark));
    }
}

/// The GPUI window as the Xlib parent Wry requires; GPUI reports its X11 window through XCB.
pub(crate) struct X11Parent(XlibWindowHandle);

impl X11Parent {
    pub(crate) fn new(window: &Window) -> wry::Result<Self> {
        Self::from_raw(HasWindowHandle::window_handle(window)?.as_raw())
    }

    fn from_raw(handle: RawWindowHandle) -> wry::Result<Self> {
        match handle {
            RawWindowHandle::Xcb(handle) => {
                let mut xlib = XlibWindowHandle::new(handle.window.get().into());
                xlib.visual_id = handle.visual_id.map_or(0, |id| id.get().into());
                Ok(Self(xlib))
            }
            RawWindowHandle::Xlib(handle) => Ok(Self(handle)),
            _ => Err(wry::Error::Io(std::io::Error::other(
                "WebView on Linux requires an X11 window; start the application with \
                 `gpui_kit::platform::linux(WindowingModes::X11)`",
            ))),
        }
    }
}

impl HasWindowHandle for X11Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: The X11 window outlives the webview, which is destroyed with the GPUI window.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xlib(self.0)) })
    }
}

/// Wry scales bounds by GDK's factor, which ignores GPUI's, so pass device pixels.
pub(crate) fn device_bounds(bounds: Bounds<Pixels>, scale_factor: f32) -> wry::Rect {
    let device = |value: Pixels| f32::from(value) * scale_factor;
    wry::Rect {
        position: PhysicalPosition::new(device(bounds.origin.x), device(bounds.origin.y)).into(),
        size: PhysicalSize::new(device(bounds.size.width), device(bounds.size.height)).into(),
    }
}

/// The X window `window` draws into; 0, which is no window, off X11.
pub(crate) fn window_id(window: &Window) -> xlib::Window {
    X11Parent::new(window).map_or(0, |parent| parent.0.window)
}

/// Let the page take keys exactly while `focus`, its handle, holds GPUI's focus, wherever the
/// pointer is. `parent` is the GPUI window.
///
/// X11 hands a key to the innermost window under the pointer that selected keys, whenever that
/// window is inside the one with the keyboard, and otherwise to the one with the keyboard. So
/// the page's window holds the keyboard while its handle is focused, and selects keys only
/// then: with the keyboard on GPUI's window a selecting page would still take the keys typed
/// while the pointer rested on it.
///
/// GPUI reports focus out as its window is deactivated and focus in as it is activated again,
/// so the page takes the keyboard back when the application does.
pub(crate) fn keys_follow_focus(
    webview: &Rc<wry::WebView>,
    parent: xlib::Window,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> [Subscription; 2] {
    set_takes_keys(webview, false);
    let (focused, blurred) = (Rc::downgrade(webview), Rc::downgrade(webview));
    [
        window.on_focus_in(focus, cx, move |_, _| {
            if let Some(webview) = focused.upgrade() {
                take_keyboard(&webview, parent);
            }
        }),
        window.on_focus_out(focus, cx, move |_, _, _| {
            if let Some(webview) = blurred.upgrade() {
                set_takes_keys(&webview, false);
                give_back_keyboard(&webview, parent);
            }
        }),
    ]
}

fn set_takes_keys(webview: &wry::WebView, takes: bool) {
    use gtk::{gdk::EventMask, prelude::WidgetExt as _};
    use wry::WebViewExtUnix as _;

    let Some(page) = webview.webview().window() else {
        return;
    };
    let keys = EventMask::KEY_PRESS_MASK | EventMask::KEY_RELEASE_MASK;
    let mut events = page.events();
    events.set(keys, takes);
    page.set_events(events);
    // The next key may come before the GTK loop sends this.
    page.display().flush();
}

/// Give the page the keyboard, unless it is another application's: only a keyboard that is
/// already in `parent`, the GPUI window, or inside it moves.
pub(crate) fn take_keyboard(webview: &wry::WebView, parent: xlib::Window) {
    set_takes_keys(webview, true);
    with_page_window(webview, |display, page| {
        if keyboard_is_within(display, parent) {
            // GTK hands a key only to its focus widget; X only to the window with the keyboard.
            let _ = webview.focus();
            // SAFETY: A valid Xlib connection; errors, such as for a window not yet
            // viewable, are caught by the caller's trap.
            unsafe { xlib::XSetInputFocus(display, page, xlib::RevertToParent, xlib::CurrentTime) };
        }
    });
}

/// Return the keyboard to `parent`, the GPUI window, if this page holds it.
pub(crate) fn give_back_keyboard(webview: &wry::WebView, parent: xlib::Window) {
    with_page_window(webview, |display, page| {
        if keyboard_is_within(display, page) {
            // SAFETY: As in `take_keyboard`.
            unsafe {
                xlib::XSetInputFocus(display, parent, xlib::RevertToParent, xlib::CurrentTime)
            };
        }
    });
}

/// Whether the page's window, or one inside it, has the keyboard.
pub(crate) fn holds_keyboard(webview: &wry::WebView) -> bool {
    let mut holds = false;
    with_page_window(webview, |display, page| {
        holds = keyboard_is_within(display, page);
    });
    holds
}

/// Run `f` with GDK's Xlib connection and the page's X window, trapping X errors, and have the
/// server apply its requests before returning.
fn with_page_window(webview: &wry::WebView, f: impl FnOnce(*mut xlib::Display, xlib::Window)) {
    use gdkx11::{X11Display, X11Window};
    use gtk::{glib::translate::ToGlibPtr as _, prelude::*};
    use wry::WebViewExtUnix as _;

    let Some(page) = webview
        .webview()
        .window()
        .and_then(|window| window.downcast::<X11Window>().ok())
        .map(|window| window.xid())
    else {
        return;
    };
    let Some(display) =
        gtk::gdk::Display::default().and_then(|display| display.downcast::<X11Display>().ok())
    else {
        return;
    };
    // SAFETY: `display` is a live GdkX11Display; its Xlib connection lives as long as it.
    let xdisplay = unsafe { gdkx11::ffi::gdk_x11_display_get_xdisplay(display.to_glib_none().0) };
    display.error_trap_push();
    f(xdisplay, page);
    // The next key may come before the GTK loop sends these requests.
    display.upcast_ref::<gtk::gdk::Display>().sync();
    display.error_trap_pop_ignored();
}

/// Whether the window with the keyboard is `ancestor` or inside it.
fn keyboard_is_within(display: *mut xlib::Display, ancestor: xlib::Window) -> bool {
    let (mut window, mut revert) = (0, 0);
    // SAFETY: A valid Xlib connection and out pointers.
    unsafe { xlib::XGetInputFocus(display, &mut window, &mut revert) };
    // 0 is no window, 1 the root under the pointer.
    while window > 1 {
        if window == ancestor {
            return true;
        }
        let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
        // SAFETY: A valid Xlib connection and out pointers; a window destroyed meanwhile
        // fails the call, under the caller's error trap.
        let found = unsafe {
            xlib::XQueryTree(
                display,
                window,
                &mut root,
                &mut parent,
                &mut children,
                &mut count,
            )
        };
        if !children.is_null() {
            // SAFETY: Xlib allocated the list, which is freed once, here.
            unsafe { xlib::XFree(children.cast()) };
        }
        if found == 0 || parent == root {
            return false;
        }
        window = parent;
    }
    false
}

/// Forward presses on the page to GPUI, which does not otherwise see them, so overlays that
/// close on an outside click (popovers, menus) close when the page is clicked, and give the
/// page GPUI's focus, and with it the keyboard ([`keys_follow_focus`]).
pub(crate) fn forward_mouse_down(
    webview: &Rc<wry::WebView>,
    parent: xlib::Window,
    focus: FocusHandle,
    origin: Rc<Cell<Point<Pixels>>>,
    window: &Window,
    cx: &App,
) {
    use gtk::{gdk::EventType, glib::Propagation, prelude::WidgetExt as _};
    use wry::WebViewExtUnix as _;

    let handle = window.window_handle();
    let cx = cx.to_async();
    let pressed = Rc::downgrade(webview);
    webview
        .webview()
        .connect_button_press_event(move |widget, event| {
            let button = match event.button() {
                1 => MouseButton::Left,
                2 => MouseButton::Middle,
                3 => MouseButton::Right,
                _ => return Propagation::Proceed,
            };
            if event.event_type() != EventType::ButtonPress {
                return Propagation::Proceed;
            }
            let (x, y) = event.position();
            let gdk_scale = widget.scale_factor() as f32;
            let origin = origin.get();
            let focus = focus.clone();
            let pressed = pressed.clone();
            // GTK dispatches this from the GTK main loop; update GPUI once it is done.
            cx.spawn(async move |cx| {
                handle.update(cx, |_, window, cx| {
                    let scale = gdk_scale / window.scale_factor();
                    let position = origin + point(px(x as f32 * scale), px(y as f32 * scale));
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button,
                            position,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    window.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button,
                            position,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                    // A page already focused hears of no focus change.
                    if focus.is_focused(window)
                        && let Some(webview) = pressed.upgrade()
                    {
                        take_keyboard(&webview, parent);
                    }
                    window.focus(&focus, cx);
                })
            })
            .detach();
            Propagation::Proceed
        });
}

/// Zoom the page so its CSS pixels match GPUI's scale (GDK only supports integer scales),
/// times the page zoom the application asked for.
pub(crate) fn match_scale_factor(webview: &wry::WebView, scale_factor: f32, zoom: f64) {
    use gtk::prelude::WidgetExt as _;
    use wry::WebViewExtUnix as _;

    let gdk_scale = webview.webview().scale_factor().max(1);
    let _ = webview.zoom(f64::from(scale_factor) / f64::from(gdk_scale) * zoom);
}

/// A GPUI Fast composition surface hosting the webview: an X11 child window that GPUI cuts
/// its overlays out of, so they render above the page.
#[cfg(feature = "gpui-fast")]
pub(crate) struct NativeWebViewSurface {
    surface: gpui::WindowCompositionSurface,
    scale_factor: std::cell::Cell<f32>,
    window: gpui::AnyWindowHandle,
    cx: gpui::AsyncApp,
}

#[cfg(feature = "gpui-fast")]
impl NativeWebViewSurface {
    pub(crate) fn new(window: &Window, cx: &App) -> anyhow::Result<Self> {
        let surface = window
            .enable_window_composition()?
            .create_native_surface()?;
        Ok(Self {
            surface,
            scale_factor: std::cell::Cell::new(window.scale_factor()),
            window: window.window_handle(),
            cx: cx.to_async(),
        })
    }

    /// The surface's X11 window, as the parent Wry builds the webview in.
    pub(crate) fn parent(&self) -> wry::Result<X11Parent> {
        let handle = self
            .surface
            .platform_surface()
            .and_then(|surface| surface.platform_handle())
            .map_err(|error| wry::Error::Io(std::io::Error::other(error)))?;
        match handle.downcast::<RawWindowHandle>() {
            Ok(handle) => X11Parent::from_raw(*handle),
            Err(_) => Err(wry::Error::UnsupportedWindowHandle),
        }
    }

    pub(crate) fn set_scale_factor(&self, scale_factor: f32) {
        self.scale_factor.set(scale_factor);
    }

    /// Position the surface in the window and fill it with the webview.
    pub(crate) fn set_bounds(&self, webview: &wry::WebView, rect: wry::Rect) -> anyhow::Result<()> {
        use gpui::{DevicePixels, point, size};

        let scale_factor = f64::from(self.scale_factor.get());
        let position = rect.position.to_physical::<i32>(scale_factor);
        let extent = rect.size.to_physical::<i32>(scale_factor);
        self.surface.platform_surface()?.set_bounds(Bounds::new(
            point(DevicePixels(position.x), DevicePixels(position.y)),
            size(DevicePixels(extent.width), DevicePixels(extent.height)),
        ))?;
        webview.set_bounds(wry::Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(extent.width, extent.height).into(),
        })?;
        Ok(())
    }

    pub(crate) fn set_geometry(
        &self,
        webview: &wry::WebView,
        document: Bounds<Pixels>,
        visible: Bounds<Pixels>,
    ) -> anyhow::Result<()> {
        self.surface
            .platform_surface()?
            .set_bounds(visible.to_device_pixels(self.scale_factor.get()))?;
        let child = Bounds::new(document.origin - visible.origin, document.size);
        webview.set_bounds(device_bounds(child, self.scale_factor.get()))?;
        Ok(())
    }

    pub(crate) fn set_visible(&self, visible: bool) -> anyhow::Result<()> {
        self.surface.platform_surface()?.set_visible(visible)
    }

    pub(crate) fn release(self, webview: std::rc::Rc<wry::WebView>) {
        detach_from_surface(&webview);
        // Entity destruction can occur while App is borrowed. Drop this reference to Wry's view
        // (other handles may keep it alive), then remove the surface window.
        self.cx
            .clone()
            .spawn(async move |cx| {
                drop(webview);
                let result = self.window.update(cx, |_, window, _| {
                    window
                        .enable_window_composition()?
                        .remove_surface(self.surface.id())
                });
                if let Ok(Err(error)) = result {
                    log::warn!("cannot release WebView composition surface: {error:#}");
                }
            })
            .detach();
    }
}

/// Move Wry's X11 window out of the composition surface window, unmapped, before the surface
/// is removed, or out of the GPUI window it was built in before the application quits.
///
/// GPUI removes the surface window through its own X11 connection, which also destroys every
/// window inside it. GTK sends its requests for Wry's windows through another connection, so
/// requests it makes after that (destroying them when the webview is dropped, possibly later
/// through a `WebViewHandle`) name windows that no longer exist, and GDK aborts the process on
/// that X11 error. Outside the surface, Wry's windows stay valid until Wry destroys them.
fn detach_from_surface(webview: &wry::WebView) {
    use gdkx11::{X11Display, X11Window};
    use gtk::{glib::translate::ToGlibPtr as _, prelude::*};
    use wry::WebViewExtUnix as _;

    // Wry builds its GTK window on its own X11 window (foreign to GDK), a child of the surface.
    let Some(container) = webview
        .webview()
        .toplevel()
        .and_then(|toplevel| toplevel.window())
        .and_then(|window| window.downcast::<X11Window>().ok())
        .map(|window| window.xid())
    else {
        return;
    };
    let Some(display) =
        gtk::gdk::Display::default().and_then(|display| display.downcast::<X11Display>().ok())
    else {
        return;
    };
    // SAFETY: `display` is a live GdkX11Display; its Xlib connection lives as long as it.
    let xdisplay = unsafe { gdkx11::ffi::gdk_x11_display_get_xdisplay(display.to_glib_none().0) };
    display.error_trap_push();
    // SAFETY: A valid Xlib connection and window; errors are caught by the trap.
    unsafe {
        let root = xlib::XDefaultRootWindow(xdisplay);
        xlib::XUnmapWindow(xdisplay, container);
        xlib::XReparentWindow(xdisplay, container, root, 0, 0);
    }
    // Wait until the server has moved it, so GPUI's removal of the surface comes after.
    display.upcast_ref::<gtk::gdk::Display>().sync();
    display.error_trap_pop_ignored();
}
