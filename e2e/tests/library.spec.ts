import { expect, test } from "@playwright/test";

test.describe("library", () => {
  test("search is a plain GET form that carries the query", async ({
    page,
  }) => {
    await page.goto("/");
    const form = page.getByRole("search");
    await expect(form).toHaveAttribute("method", "get");
    const input = form.locator('input[name="q"]');
    await expect(input).toHaveAttribute("type", "search");

    await input.fill("castanas");
    await form.getByRole("button").click();

    await expect(page).toHaveURL(/\/\?q=castanas$/);
    // Accent-insensitive: the accented title still matches.
    await expect(
      page.getByRole("link", { name: "Sopa de castañas" }),
    ).toBeVisible();
    await expect(page.getByRole("link", { name: "Pa amb tomàquet" })).toHaveCount(
      0,
    );
  });

  test("cards link to their detail route", async ({ page }) => {
    await page.goto("/");
    const cards = page.getByTestId("recipe-card");
    await expect(cards).toHaveCount(2);
    await expect(cards.nth(0).getByRole("link")).toHaveAttribute(
      "href",
      "/recipe/1",
    );
    await expect(cards.nth(1).getByRole("link")).toHaveAttribute(
      "href",
      "/recipe/2",
    );
  });

  test("empty library offers the import action", async ({ page }) => {
    await page.goto("/?state=empty");
    await expect(page.getByText("Todavía no hay recetas")).toBeVisible();
    await expect(
      page.getByRole("link", { name: "Importar un enlace" }),
    ).toHaveAttribute("href", "/import");
  });
});
