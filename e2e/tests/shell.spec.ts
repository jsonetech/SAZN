import { expect, test } from "@playwright/test";

test.describe("document shell", () => {
  test("is a complete document with landmarks and no runtime errors", async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];
    const failedRequests: string[] = [];
    page.on("console", (message) => {
      if (message.type() === "error") {
        consoleErrors.push(message.text());
      }
    });
    page.on("pageerror", (error) => pageErrors.push(error.message));
    page.on("requestfailed", (request) =>
      failedRequests.push(`${request.method()} ${request.url()}`),
    );
    page.on("response", (response) => {
      if (response.status() >= 400) {
        failedRequests.push(`${response.status()} ${response.url()}`);
      }
    });

    await page.goto("/");

    // Doctype, language and theme come from the server, not from JS.
    const content = await page.content();
    expect(content.trimStart().toLowerCase().startsWith("<!doctype html>")).toBe(
      true,
    );
    await expect(page.locator("html")).toHaveAttribute("lang", "es");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(page).toHaveTitle(/SAZN/);

    // Skip link first, then exactly one main landmark.
    await expect(
      page.getByRole("link", { name: "Saltar al contenido" }),
    ).toHaveAttribute("href", "#main");
    await expect(page.locator("main#main")).toHaveCount(1);

    // Every page has exactly one level-one heading.
    await expect(page.locator("h1")).toHaveCount(1);

    // The current section is announced, not just styled.
    const nav = page.getByRole("navigation", { name: "Navegación principal" });
    await expect(
      nav.getByRole("link", { name: "Biblioteca" }),
    ).toHaveAttribute("aria-current", "page");

    expect(pageErrors).toEqual([]);
    expect(consoleErrors).toEqual([]);
    expect(failedRequests).toEqual([]);
  });
});
