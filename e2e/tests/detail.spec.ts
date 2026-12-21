import { expect, test } from "@playwright/test";

test.describe("recipe detail", () => {
  test("shows the recipe metadata and both safety numbers", async ({
    page,
  }) => {
    await page.goto("/recipe/1");
    await expect(
      page.getByRole("heading", { level: 1, name: "Crema catalana" }),
    ).toBeVisible();
    await expect(
      page.getByText("45 min · Media · catalana · 4 raciones"),
    ).toBeVisible();
    // How many times it was really cooked and how it evaluates for this
    // household stay two separate numbers.
    await expect(page.getByTestId("vcr")).toContainText("20");
    await expect(page.getByTestId("household-safety")).toContainText(
      "No segura para tu hogar",
    );
  });

  test("safety badge carries text and an icon, never color alone", async ({
    page,
  }) => {
    await page.goto("/recipe/1");
    const badge = page.locator(".safety-badge").first();
    await expect(badge).toHaveAttribute("role", "img");
    await expect(badge).toHaveAttribute("aria-label", /Ana/);
    await expect(badge).toContainText("No apta para Ana");
    await expect(badge.locator("svg")).toHaveCount(1);
  });

  test("servings links carry the new value and rescale", async ({ page }) => {
    await page.goto("/recipe/1?servings=4");
    await expect(page.locator('a[href="/recipe/1?servings=3"]')).toHaveCount(1);
    await expect(page.locator('a[href="/recipe/1?servings=5"]')).toHaveCount(1);

    await page.goto("/recipe/1?servings=8");
    await expect(page.getByText("8 raciones")).toBeVisible();
    await expect(page.getByText("1000 ml")).toBeVisible();
    await expect(page.locator('a[href="/recipe/1?servings=7"]')).toHaveCount(1);
    await expect(page.locator('a[href="/recipe/1?servings=9"]')).toHaveCount(1);
  });

  test("review link is only offered when the server says eligible", async ({
    page,
  }) => {
    const reviews = 'section[aria-labelledby="reviews-title"]';
    await page.goto("/recipe/1");
    await expect(
      page
        .locator(reviews)
        .getByRole("link", { name: "Escribir una reseña" }),
    ).toHaveAttribute("href", "/recipe/1/review");

    await page.goto("/recipe/1?eligible=0");
    await expect(
      page
        .locator(reviews)
        .getByRole("link", { name: "Escribir una reseña" }),
    ).toHaveCount(0);
  });

  test("offers the cook route", async ({ page }) => {
    await page.goto("/recipe/1");
    await expect(
      page.getByRole("link", { name: /Empezar Cook Mode/ }),
    ).toHaveAttribute("href", "/recipe/1/cook");
  });
});
