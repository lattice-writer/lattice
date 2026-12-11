/// <reference types="vite/client" />

/** The embedded fonts' LICENSE.pdf, as an app asset URL (scripts/private-fonts.ts); null without them. */
declare module "virtual:lattice-private-fonts-license" {
  export const fontLicenseUrl: string | null;
}

/** public/polyfills.js, imported for its side effects (vite.config.ts). */
declare module "virtual:webkit-polyfills" {}

declare module "*.po" {
  import type { Messages } from "@lingui/core";
  export const messages: Messages;
}

interface ImportMetaEnv {
  readonly VITE_SYNARA_EMBED_URL?: string;
  /** True only in the website's demo build (vite.config.ts, src/web-demo/). */
  readonly LATTICE_WEB_DEMO: boolean;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

interface Window {
  __LATTICE_BROWSER_HOST_CONFIG__?: {
    token: string;
    port: number;
    /** `--browser-host --headless`: see browser-host-bridge.ts. */
    headless?: boolean;
  };
}
