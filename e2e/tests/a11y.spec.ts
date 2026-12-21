import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

import { LOCALES, ROUTES, THEMES, withQuery } from "./routes";

test.describe("accessibility", () => {
  for (const [name, path] of Object.entries(ROUTES)) {
    for (const locale of LOCALES) {
      for (const theme of THEMES) {
        test(`${name} (${locale}, ${theme}) has no serious axe violations`, async ({
          page,
        }) => {
          await page.goto(withQuery(path, { lang: locale, theme }));
          const results = await new AxeBuilder({ page }).analyze();
          const blocking = results.violations
            .filter(
              (violation) =>
                violation.impact === "serious" ||
                violation.impact === "critical",
            )
            .map(
              (violation) =>
                `${violation.id} (${violation.impact}): ${violation.nodes
                  .map((node) => node.target.join(" "))
                  .join(", ")}`,
            );
          expect(blocking).toEqual([]);
        });
      }
    }
  }
});
