/*
 * The script an embedded page runs so the app can fit a frame to it: it says
 * what ground the page is painted on, how wide its content is and how tall,
 * and makes a page too wide for its frame smaller. Injected as text
 * (html-sandbox-document.ts), so it can use nothing from the app.
 *
 * Timers, never animation frames: WebKit gives a frame out of view none, and a
 * print never scrolls to it.
 */
/* eslint-disable */
((TYPE, PADDING) => {
  const root = document.documentElement;
  const body = document.body;
  const paint = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const sheet = document.createElement("style");
  sheet.dataset.latticePreview = "ground";
  let ground = "none";
  // The content's own width, and the frame width it was measured at: a frame narrower than the line may have wrapped it.
  let natural = null;
  let measureAt = 0;
  let wanted = null;
  let fills = false;
  let dark = false;
  let sent = 0;
  let sentAt = 0;
  let coupled = 0;
  let hostResized = false;
  let scrolled = false;
  let timer = 0;
  let settle = 0;
  let width = innerWidth;

  const rgba = (color) => {
    paint.clearRect(0, 0, 1, 1);
    paint.fillStyle = color;
    paint.fillRect(0, 0, 1, 1);
    return paint.getImageData(0, 0, 1, 1).data;
  };
  /* "light" and "dark" are plain paper the note's own ground can stand in for; "own" is a design left alone. */
  const tone = (element) => {
    const style = getComputedStyle(element);
    if (style.backgroundImage !== "none") return "own";
    const [r, g, b, a] = rgba(style.backgroundColor);
    if (!a) return "none";
    const low = Math.min(r, g, b);
    const high = Math.max(r, g, b);
    return low >= 244 ? "light" : high <= 48 && high - low < 12 ? "dark" : "own";
  };
  const readGround = () => {
    const page = tone(root);
    const inner = tone(body);
    ground = page === "own" || inner === "own" ? "own" : inner !== "none" ? inner : page;
    if (ground === "none") {
      const [r, g, b] = rgba(getComputedStyle(body).color);
      // Light words on no ground at all are a page drawn for a dark one.
      ground = r + g + b > 500 ? "dark" : "none";
    }
  };
  const restyle = () => {
    // WebKit leaves a frame blank, until something scrolls it, when it grows again while the page is scrolled far down
    // (a height drag undone, then a note switch). A layer hint on the root prevents it, and unlike a transform one
    // it does not move the page's fixed elements. Only once the page has scrolled: a layer is drawn at the page's own
    // size and then stretched, so the hint would blur the words of a page the note draws larger.
    let css = scrolled ? "html{will-change:opacity}" : "";
    if (ground !== "own") {
      // A dark page stays on its own ground in a light note.
      if (ground !== "dark" || dark) css += "html,body{background:transparent!important}";
      // Padding added to a page as tall as its window would push it past the window.
      if (!fills) css += `body{margin:0!important;padding:${PADDING}px!important}`;
      // The app turns the whole frame over in a dark note; photographs are turned back.
      if (dark && ground !== "dark") css += "img,video,svg image{filter:invert(1) hue-rotate(180deg)}";
    }
    sheet.textContent = css;
    if (!sheet.isConnected) document.head.append(sheet);
  };

  const SOLID = /^(img|svg|canvas|video|iframe|input|button|select|textarea|table|hr|object|embed|math)$/i;
  const CLEAR = /^rgba\(\d+, \d+, \d+, 0\)$|^transparent$/;
  /* How wide the content is: what is drawn, not the blocks that merely stretch across the line around it. */
  const extent = () => {
    const style = getComputedStyle(body);
    const box = body.getBoundingClientRect();
    const left = box.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth);
    const right = box.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
    let low = Infinity;
    let high = -Infinity;
    const take = (rect) => {
      if (!rect.width || !rect.height) return;
      low = Math.min(low, rect.left);
      high = Math.max(high, rect.right);
    };
    const visit = (element) => {
      const own = getComputedStyle(element);
      if (own.display === "none" || own.visibility === "hidden" || own.position === "fixed") return;
      if (/^(script|style|template|link)$/i.test(element.localName)) return;
      const rect = element.getBoundingClientRect();
      const stretched = rect.left <= left + 1 && rect.right >= right - 1;
      const drawn = SOLID.test(element.localName) || own.backgroundImage !== "none" || !CLEAR.test(own.backgroundColor) || parseFloat(own.borderLeftWidth) > 0;
      if (own.display !== "contents" && rect.width && rect.height && (!stretched || drawn)) {
        take(rect);
        return;
      }
      for (const node of element.childNodes) {
        if (node.nodeType === 1) visit(node);
        else if (node.nodeType === 3 && node.data.trim()) {
          const range = document.createRange();
          range.selectNodeContents(node);
          for (const line of range.getClientRects()) take(line);
        }
      }
    };
    for (const node of body.childNodes) {
      if (node.nodeType === 1) visit(node);
      // Words straight in the body wrap at whatever width they are given, so they take the line.
      else if (node.nodeType === 3 && node.data.trim()) return innerWidth;
    }
    if (root.scrollWidth - root.clientWidth > 1 || !(high > low)) return innerWidth;
    const sides = ["paddingLeft", "paddingRight", "marginLeft", "marginRight"].reduce((sum, side) => sum + parseFloat(style[side]), 0);
    return Math.ceil(high - low + sides);
  };
  /* The root by its own box: scrollHeight never drops below the frame, so a shrinking page would leave the frame tall. */
  const height = () => {
    const below = body.getBoundingClientRect().bottom + (parseFloat(getComputedStyle(body).marginBottom) || 0);
    const own = Math.ceil(Math.max(below, root.getBoundingClientRect().height) - 0.02);
    return root.scrollHeight > innerHeight + 1 ? Math.max(own, root.scrollHeight) : own;
  };
  /* A page that will not wrap into its frame is drawn smaller, down to 40%, rather than scrolled sideways. */
  const shrink = () => {
    root.style.zoom = "";
    if (fills || !innerWidth) return;
    const over = root.scrollWidth / innerWidth;
    if (over > 1.002) root.style.zoom = String(Math.max(0.4, 1 / over));
  };

  const send = () => {
    timer = 0;
    let next = height();
    if (innerHeight !== sentAt && Math.abs(innerHeight - sent) <= 1) {
      // The frame took the height it was told and the page asked for more again: its height follows the window's.
      coupled = next > sent + 1 ? coupled + 1 : 0;
      if (coupled >= 2) fills = true;
    }
    // Content placed outside the flow counts only while the frame is shorter than it; giving it the room must not take it back.
    if (hostResized && next < sent) next = sent;
    hostResized = false;
    sent = next;
    sentAt = innerHeight;
    const more = (document.scrollingElement || root).scrollTop + innerHeight < root.scrollHeight - 1;
    parent.postMessage({ type: TYPE, ground, natural, measureAt, height: next, fills, more, dark }, "*");
  };
  const schedule = () => {
    if (!timer) timer = setTimeout(send, 16);
  };
  const measure = () => {
    if (!innerWidth) return;
    shrink();
    natural = fills ? innerWidth : extent();
    measureAt = innerWidth;
    // Content that all but fills the line takes it.
    if (natural > measureAt * 0.94) natural = measureAt;
    send();
  };
  const remeasure = () => {
    if (wanted !== null && Math.abs(innerWidth - wanted) <= 1) {
      wanted = null;
      measure();
      return true;
    }
    return false;
  };
  /* Only where the width it was measured at still stands: a narrowed frame would report its own width as the content's. */
  const again = () => {
    if (natural !== null && innerWidth === measureAt) measure();
  };

  const start = () => {
    fills = Math.abs(height() - innerHeight) <= 1;
    readGround();
    restyle();
    measure();
    new ResizeObserver(schedule).observe(root);
    new ResizeObserver(schedule).observe(body);
    new MutationObserver(schedule).observe(body, { attributes: true, childList: true, characterData: true, subtree: true });
    document.fonts?.ready.then(again);
    // A chart library draws after load.
    for (const wait of [150, 600]) setTimeout(again, wait);
  };
  addEventListener("message", (event) => {
    if (event.source !== parent || event.data?.type !== TYPE) return;
    if (typeof event.data.dark === "boolean" && event.data.dark !== dark) {
      dark = event.data.dark;
      if (natural !== null) restyle();
      schedule();
    }
    if (typeof event.data.line === "number") {
      wanted = event.data.line;
      remeasure();
    }
  });
  addEventListener("resize", () => {
    if (innerWidth === width) {
      hostResized = true;
      schedule();
      return;
    }
    width = innerWidth;
    // The page wraps for its new width first; only what still will not fit is made smaller.
    root.style.zoom = "";
    clearTimeout(settle);
    settle = setTimeout(() => {
      if (remeasure()) return;
      shrink();
      send();
    }, 120);
    schedule();
  }, { passive: true });
  addEventListener("scroll", () => {
    if (!scrolled) {
      scrolled = true;
      if (natural !== null) restyle();
    }
    schedule();
  }, { passive: true });
  if (document.readyState === "complete") start();
  else addEventListener("load", start);
})
