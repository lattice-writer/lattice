// The page a webview enters through: the bootstrap document that hands the
// session token and the writer's locale and theme to Open Slide before the
// editor loads, and the script that routes later windows (the presenter view)
// through the same bootstrap. Split out of server.mjs, which stages the
// runtime.

function scriptJson(value) {
  return JSON.stringify(value).replaceAll("<", "\\u003c").replaceAll("\u2028", "\\u2028").replaceAll("\u2029", "\\u2029");
}

function normalizeOpenSlidePreferences(preferences = {}) {
  return {
    locale: preferences.locale === "en" || preferences.locale === "zh-CN"
      ? preferences.locale
      : null,
    theme: preferences.theme === "light" || preferences.theme === "dark"
      ? preferences.theme
      : null,
  };
}

export function createBootstrapDocument(next, preferences = {}) {
  const normalizedPreferences = normalizeOpenSlidePreferences(preferences);
  return `<!doctype html>
<html><head><meta charset="utf-8"><title>Starting Open Slide</title></head>
<body><script>
const next = ${scriptJson(next)};
const preferences = ${scriptJson(normalizedPreferences)};
try {
  if (preferences.locale) localStorage.setItem("open-slide:locale", preferences.locale);
  if (preferences.theme) localStorage.setItem("theme", preferences.theme);
} catch {}
const navigate = () => location.replace(next);
if (!("serviceWorker" in navigator)) navigate();
else navigator.serviceWorker.getRegistrations()
  .then((registrations) => Promise.all(registrations.map((registration) => registration.unregister())))
  .then(navigate, navigate);
</script></body></html>`;
}

// The script that hands a window opened later (the presenter view) the same
// session: it rewrites same-origin window.open targets through the bootstrap,
// which is the only page that sets the locale and theme before Open Slide loads.
export function createOpenSlideSessionScript(sessionToken, preferences = {}) {
  return `(() => {
  const sessionToken = ${scriptJson(sessionToken)};
  const preferences = ${scriptJson(normalizeOpenSlidePreferences(preferences))};
  try {
    if (preferences.locale) localStorage.setItem("open-slide:locale", preferences.locale);
    if (preferences.theme) localStorage.setItem("theme", preferences.theme);
  } catch {}
  // The workspace's tint, as the ground of the toolbar, canvas surround and
  // thumbnail rail. Inline, so it wins over both of the editor's themes; null
  // hands them back.
  window.addEventListener("message", (event) => {
    if (event.source !== window.parent || event.data?.type !== "lattice:surface") return;
    for (const name of ["--background", "--canvas", "--sidebar"]) {
      if (event.data.color) document.documentElement.style.setProperty(name, event.data.color);
      else document.documentElement.style.removeProperty(name);
    }
  });
  const nativeOpen = window.open.bind(window);
  window.open = (value, target, features) => {
    if (typeof value === "string") {
      try {
        const requested = new URL(value, location.href);
        if (requested.origin === location.origin && requested.pathname !== "/__lattice/bootstrap") {
          const next = requested.pathname + requested.search + requested.hash;
          const bootstrap = new URL("/__lattice/bootstrap", location.origin);
          bootstrap.searchParams.set("token", sessionToken);
          bootstrap.searchParams.set("next", next);
          value = bootstrap.href;
        }
      } catch {}
    }
    return nativeOpen(value, target, features);
  };
})();`;
}
