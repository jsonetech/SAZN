import { expect, test } from "@playwright/test";

test.describe("cook mode", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/recipe/1/cook");
  });

  test("is an immersive screen with a level-one heading", async ({ page }) => {
    await expect(page.locator("html")).toHaveAttribute("data-cook", "true");
    await expect(page.locator("h1")).toHaveCount(1);
    await expect(page.locator("h1")).toHaveText("Crema catalana");
  });

  test("seeds three concurrent timers in one assertive live region", async ({
    page,
  }) => {
    await expect(page.getByTestId("timer-bar")).toBeVisible();
    await expect(page.locator("[data-timer-id]")).toHaveCount(3);
    // The timer bar is the ONLY assertive region: reading a step or a
    // safety change can never interrupt a timer announcement.
    await expect(page.locator('[aria-live="assertive"]')).toHaveCount(1);
    await expect(page.getByTestId("timer-bar")).toHaveAttribute(
      "aria-live",
      "assertive",
    );
  });

  test("the safety pill is informational and never color-only", async ({
    page,
  }) => {
    const pill = page.getByTestId("cook-safety-pill");
    await expect(pill).toBeVisible();
    await expect(pill).toHaveAttribute("role", "status");
    await expect(pill).toContainText("No segura para tu hogar");
    await expect(pill.locator("svg")).toHaveCount(1);
  });

  test("keeps the wake lock pending on the server render", async ({ page }) => {
    await expect(page.locator("[data-wake-lock]")).toHaveAttribute(
      "data-wake-lock",
      "pending",
    );
  });

  test("has no paywall or blocking dialog", async ({ page }) => {
    await expect(page.getByText("Ver planes")).toHaveCount(0);
    await expect(page.locator('[role="dialog"]')).toHaveCount(0);
    await expect(page.locator("dialog")).toHaveCount(0);
  });

  test.fixme(
    "ticks the timers and announces when one finishes",
    async () => {
      // Needs the hydrated wasm client: the SSR preview serves static HTML
      // with no JavaScript, so the one-second tick never runs here.
    },
  );

  test.fixme("requests and holds the screen wake lock", async () => {
    // navigator.wakeLock only exists in the browser and is requested by the
    // hydrated client, not by the server render.
  });

  test.fixme("resumes an interrupted cook after going offline", async () => {
    // Needs the local session store plus the service worker, neither of
    // which is part of the SSR preview harness.
  });
});
