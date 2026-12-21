import { expect, test } from "@playwright/test";

import { ENDONYMS, LIBRARY_TITLES, LOCALES } from "./routes";

test.describe("i18n", () => {
  for (const code of LOCALES) {
    test(`renders ${code} with its endonym marked current`, async ({
      page,
    }) => {
      await page.goto(`/?lang=${code}`);
      await expect(page.locator("html")).toHaveAttribute("lang", code);
      await expect(page.locator("h1")).toHaveText(LIBRARY_TITLES[code]);

      // The switcher shows every endonym and links keep the ?lang= shape.
      for (const other of LOCALES) {
        const link = page.locator(`a[hreflang="${other}"]`);
        await expect(link).toHaveText(ENDONYMS[other]);
        await expect(link).toHaveAttribute("href", `?lang=${other}`);
        await expect(link).toHaveAttribute("lang", other);
      }

      // Exactly the active locale is current.
      await expect(page.locator(`a[hreflang="${code}"]`)).toHaveAttribute(
        "aria-current",
        "true",
      );
      await expect(
        page.locator("a[hreflang]:not([aria-current])"),
      ).toHaveCount(2);
    });
  }
});
