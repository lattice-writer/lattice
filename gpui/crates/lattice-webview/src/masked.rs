//! The page's element as an island draws it: at its full size, but clipped
//! away until the page may be seen, and cut to its owner's shape.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Window,
};
use gpui_webview::WebView;

/// The rounded rectangle a shown page is seen in, in window coordinates:
/// the dialog card it fills the side of (Settings' sheet, 14px corners).
///
/// gpui-fast places the page's native view in a container that clips it to a
/// rectangle, and stands it above everything else its dialog draws, so where
/// the page reaches the card's corners they came out square. The page's
/// container is masked to this shape instead. macOS only; elsewhere the page
/// keeps its rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandShape {
    pub clip: Bounds<Pixels>,
    pub radius: Pixels,
}

/// The page's element, laid out at its full size but clipped away while
/// `hidden`: gpui-webview keeps a clipped page laid out at its real width and
/// hides its native view, so the page renders unseen.
pub(crate) struct Masked {
    pub(crate) child: AnyElement,
    pub(crate) hidden: bool,
    pub(crate) webview: Entity<WebView>,
    /// The owner's shape, written while the frame prepaints (its elements
    /// may come after the page's), so it is read as the page paints.
    pub(crate) shape: Rc<RefCell<Option<IslandShape>>>,
}

impl IntoElement for Masked {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Masked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.request_layout(window, cx);
        let style = gpui::Style {
            size: gpui::Size::full(),
            position: gpui::Position::Absolute,
            inset: gpui::Edges {
                top: gpui::px(0.).into(),
                right: gpui::px(0.).into(),
                bottom: gpui::px(0.).into(),
                left: gpui::px(0.).into(),
            },
            ..Default::default()
        };
        (window.request_layout(style, [child], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = if self.hidden {
            Bounds::new(bounds.origin, gpui::Size::default())
        } else {
            bounds
        };
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            self.child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = if self.hidden {
            Bounds::new(bounds.origin, gpui::Size::default())
        } else {
            bounds
        };
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            self.child.paint(window, cx)
        });
        if !self.hidden {
            let shape = self.shape.borrow().clone();
            crate::native::shape_page(
                self.webview.read(cx),
                shape.as_ref(),
                window.interface_zoom(),
            );
        }
    }
}
