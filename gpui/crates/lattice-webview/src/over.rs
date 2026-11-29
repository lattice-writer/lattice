//! What an owner draws over its island's shown page.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window,
};

use crate::Island;

/// `child` drawn over `island`'s page while the page is shown: on a GPUI
/// surface above the page's own ([`Island::surface_above`]), where it is
/// seen and takes its presses. Settings' close button stands over Synara's
/// pages this way. Otherwise, and on platforms whose pages have no
/// composition surface, `child` is drawn as any element is.
pub struct OverIsland {
    island: Option<Entity<Island>>,
    child: AnyElement,
}

impl OverIsland {
    pub fn new(island: Option<Entity<Island>>, child: impl IntoElement) -> Self {
        Self {
            island,
            child: child.into_any_element(),
        }
    }
}

impl IntoElement for OverIsland {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for OverIsland {
    type RequestLayoutState = ();
    /// The surface `child` was prepainted on, which it paints on too.
    type PrepaintState = Option<gpui::CompositionSurfaceId>;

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
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let surface = self
            .island
            .as_ref()
            .and_then(|island| island.update(cx, |island, cx| island.surface_above(window, cx)));
        let child = &mut self.child;
        match surface {
            Some(surface)
                if window
                    .with_composition_surface(surface, |window| child.prepaint(window, cx))
                    .is_ok() =>
            {
                Some(surface)
            }
            _ => {
                child.prepaint(window, cx);
                None
            }
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        surface: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        if let Some(surface) = *surface
            && window
                .with_composition_surface(surface, |window| child.paint(window, cx))
                .is_ok()
        {
            return;
        }
        child.paint(window, cx);
    }
}
