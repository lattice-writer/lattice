/**
 * For a field that holds code or source. macOS "Add period with double-space"
 * turns `run()  # y` into `run(). # y` in WebKit, and `autocorrect` and
 * `autocapitalize` do not stop it, nor can the app's registered defaults
 * (the system's stored value beats them). These two attributes together do:
 * without `spellcheck="false"` some double spaces are still replaced.
 * WebKit knows `writingsuggestions` from Safari 18.
 */
export const TYPED_AS_IS = { spellcheck: "false", writingsuggestions: "false" } as const;

/** The same for a React element, which names one of them in camel case. */
export const TYPED_AS_IS_PROPS = { spellCheck: false, writingsuggestions: "false" } as const;
