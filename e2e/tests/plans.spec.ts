import { expect, test } from "@playwright/test";

test.describe("plans", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/plans");
  });

  test("shows what each plan adds without prices or limits", async ({
    page,
  }) => {
    const screen = page.getByTestId("plans-screen");
    for (const name of ["Gratis", "Plus", "Familia"]) {
      await expect(screen.getByRole("heading", { name })).toBeVisible();
    }
    // Prices and numeric limits are server configuration: the screen states
    // neither, in any locale.
    const text = (await screen.innerText()).replace(/\s+/g, " ");
    expect(text).not.toMatch(/[€$£]/);
    expect(text).not.toMatch(/\d/);
  });

  test("gates billing actions behind the signed-out state", async ({
    page,
  }) => {
    const gate = page.getByTestId("auth-gate");
    await expect(gate).toHaveAttribute("data-auth", "signed-out");
    await expect(gate.getByRole("link", { name: "Iniciar sesión" })).toHaveAttribute(
      "href",
      "/login",
    );
    // Signed out there is no checkout button to press.
    await expect(
      page.getByRole("button", { name: /Suscribirme/ }),
    ).toHaveCount(0);
  });
});
