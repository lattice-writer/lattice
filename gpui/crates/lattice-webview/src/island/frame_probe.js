// The e2e scenario's probe in an island page's subframes (LATTICE_E2E_FRAME_PROBE,
// `native::lab_frame_probe`). A cross-origin frame's document is out of the
// island's own `evaluate`, so the scenario asks through the frame's parent:
// `{ type: "lattice-e2e:frame-probe", id }` is answered with what the frame
// draws (its selects, the open select's popup) and the last
// `lattice:settings-viewport` message the host sent it, changing nothing.
// `{ type: "lattice-e2e:export", format }` presses a deck's "Export as
// <format>" menu item, which only a press inside the frame reaches.
(() => {
  if (window.top === window) return;
  let viewport = null;
  let viewportMessages = 0;
  const press = (element) => {
    for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) {
      const Event = type.startsWith("pointer") ? PointerEvent : MouseEvent;
      element.dispatchEvent(new Event(type, { bubbles: true, cancelable: true, button: 0, pointerType: "mouse" }));
    }
  };
  // Which menu holds the item depends on the frame's width: each is opened in turn.
  const pressExport = (format, attempt = 0) => {
    const item = [...document.querySelectorAll('[role="menuitem"]')]
      .find((element) => element.textContent.trim() === `Export as ${format}`);
    if (item) {
      press(item);
      return;
    }
    const menus = [...document.querySelectorAll('[aria-haspopup="menu"]')];
    if (menus.length) press(menus[attempt % menus.length]);
    if (attempt < 40) setTimeout(() => pressExport(format, attempt + 1), 500);
  };
  const rect = (element) => {
    const box = element.getBoundingClientRect();
    return { x: box.x, y: box.y, width: box.width, height: box.height };
  };
  window.addEventListener("message", (event) => {
    const data = event.data;
    if (event.source !== window.parent || !data || typeof data.type !== "string") return;
    if (data.type === "lattice:settings-viewport") {
      viewport = { top: data.top, height: data.height };
      viewportMessages += 1;
      return;
    }
    if (data.type === "lattice-e2e:export") {
      pressExport(data.format);
      return;
    }
    if (data.type !== "lattice-e2e:frame-probe") return;
    // A closed list can stay mounted while it animates out; only an open one counts.
    const popup = document.querySelector('[data-slot="select-popup"][data-open]');
    const positioner = popup ? popup.closest('[data-slot="select-positioner"]') : null;
    const result = {
      viewport,
      viewportMessages,
      innerHeight: window.innerHeight,
      scrollHeight: document.documentElement.scrollHeight,
      triggers: [...document.querySelectorAll('[data-slot="select-trigger"]')].map((trigger) => ({
        text: trigger.textContent.trim().slice(0, 80),
        ...rect(trigger),
      })),
      popup: popup
        ? {
            ...rect(popup),
            opacity: positioner ? getComputedStyle(positioner).opacity : null,
            options: popup.querySelectorAll('[data-slot="select-item"]').length,
          }
        : null,
    };
    event.source.postMessage({ type: "lattice-e2e:frame-probe-result", id: data.id, result }, "*");
  });
})();
