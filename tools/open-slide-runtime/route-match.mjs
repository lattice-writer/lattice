// Open Slide mounts its routes with server.middlewares.use(prefix, ...), and
// Vite's connect router matches that prefix case-insensitively and accepts
// the end of the path, "/" or "." right after it. A gate that compares exact,
// case-sensitive paths lets "/__Slides/..." or "/__notes." through to the
// upstream handler it was meant to stop.
export function matchesRoutePrefix(pathname, prefix) {
  const lowered = pathname.toLowerCase();
  const wanted = prefix.toLowerCase();
  if (!lowered.startsWith(wanted)) return false;
  const next = lowered[wanted.length];
  return next === undefined || next === "/" || next === ".";
}

const MUTATION_ROUTE_PREFIXES = [
  "/__assets",
  "/__comments",
  "/__design",
  "/__edit",
  "/__folders",
  "/__lattice/rename-asset",
  "/__notes",
  "/__slides",
];

export function isMutationRoute(pathname) {
  return MUTATION_ROUTE_PREFIXES.some((prefix) => matchesRoutePrefix(pathname, prefix));
}

// Open Slide's own routes that Lattice never serves: the update check and
// installer, the release notes they read from the network, and the dev
// server's restart and status controls.
const BLOCKED_ROUTE_PREFIXES = [
  "/__update-check",
  "/__update-package",
  "/__release-notes",
  "/__restart-server",
  "/__server-status",
];

export function isBlockedRoute(pathname) {
  return BLOCKED_ROUTE_PREFIXES.some((prefix) => matchesRoutePrefix(pathname, prefix));
}
