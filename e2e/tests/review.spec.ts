import { expect, test } from "@playwright/test";

test.describe("review form", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/recipe/1/review");
  });

  test("posts to the server route with the recipe reference", async ({
    page,
  }) => {
    const form = page.getByTestId("review-pane");
    await expect(form).toHaveAttribute("method", "post");
    await expect(form).toHaveAttribute("action", "/api/reviews");
    await expect(
      form.locator('input[type="hidden"][name="recipe_id"]'),
    ).toHaveValue("8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60");
  });

  test("offers five named rating radios, required as one group", async ({
    page,
  }) => {
    const form = page.getByTestId("review-pane");
    const radios = form.getByRole("radio");
    await expect(radios).toHaveCount(5);
    const labels = [
      "1 de 5 estrellas",
      "2 de 5 estrellas",
      "3 de 5 estrellas",
      "4 de 5 estrellas",
      "5 de 5 estrellas",
    ];
    for (const [index, label] of labels.entries()) {
      await expect(radios.nth(index)).toHaveAttribute("aria-label", label);
    }
    // Exactly one radio carries `required` for the whole group.
    await expect(radios.nth(0)).toHaveAttribute("required", "");
    await expect(
      form.locator('input[type="radio"][required]'),
    ).toHaveCount(1);
  });

  test("bounds the free text with the server cap", async ({ page }) => {
    await expect(
      page.getByTestId("review-pane").locator('textarea[name="text"]'),
    ).toHaveAttribute("maxlength", "2000");
  });

  test("native validation blocks a submit without a rating", async ({
    page,
  }) => {
    await page.getByRole("button", { name: "Publicar reseña" }).click();
    // No navigation: the browser stopped the POST.
    await expect(page).toHaveURL(/\/recipe\/1\/review$/);
    const formValid = await page
      .getByTestId("review-pane")
      .evaluate((form) => (form as HTMLFormElement).checkValidity());
    expect(formValid).toBe(false);
    const missingRating = await page
      .getByRole("radio", { name: "1 de 5 estrellas" })
      .evaluate((radio) => (radio as HTMLInputElement).validity.valueMissing);
    expect(missingRating).toBe(true);
  });

  test("never exposes a session token in the DOM", async ({ page }) => {
    const html = await page.content();
    expect(html).not.toMatch(/bearer/i);
    const fields = await page
      .getByTestId("review-pane")
      .locator("input, textarea, select")
      .evaluateAll((elements) =>
        elements.map(
          (element) =>
            `${element.tagName.toLowerCase()}:${element.getAttribute("name") ?? ""}`,
        ),
      );
    expect(fields.sort()).toEqual(
      [
        "input:rating",
        "input:rating",
        "input:rating",
        "input:rating",
        "input:rating",
        "input:recipe_id",
        "textarea:text",
      ].sort(),
    );
  });
});
