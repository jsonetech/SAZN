/**
 * Shared constants for the SAZN browser end-to-end suite.
 *
 * The Rust harness behind these routes is
 * `crates/sazn-web/examples/ssr_preview/main.rs`.
 */

export const ROUTES = {
  library: "/",
  detail: "/recipe/1",
  review: "/recipe/1/review",
  cook: "/recipe/1/cook",
  plans: "/plans",
} as const;

export type RouteName = keyof typeof ROUTES;

export const LOCALES = ["es", "ca", "en"] as const;

export type LocaleCode = (typeof LOCALES)[number];

export const THEMES = ["light", "dark", "hc"] as const;

/** Endonym each locale link shows, whatever the active locale is. */
export const ENDONYMS: Record<LocaleCode, string> = {
  es: "Español",
  ca: "Català",
  en: "English",
};

/** Level-one heading of the library page in each locale. */
export const LIBRARY_TITLES: Record<LocaleCode, string> = {
  es: "Biblioteca",
  ca: "Biblioteca",
  en: "Library",
};

/** Appends a query string to a path. */
export function withQuery(
  path: string,
  params: Record<string, string>,
): string {
  const search = new URLSearchParams(params).toString();
  return search ? `${path}?${search}` : path;
}
