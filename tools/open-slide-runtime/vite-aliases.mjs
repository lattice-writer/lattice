// Open Slide 2.6.0 returns its aliases (`@`, `@assets`, ...) as a list of
// { find, replacement }; earlier versions returned a { find: replacement } map.
// Reading a list as a map turns every `@/` import into an unresolved module.
export function openSlideAliases(alias) {
  if (Array.isArray(alias)) return alias;
  return Object.entries(alias ?? {}).map(([find, replacement]) => ({ find, replacement }));
}
