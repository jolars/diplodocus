import { expect, test as base, type Page, type TestInfo } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const homeHeading = "Small metrics. Clearer predictions.";

const test = base.extend<{ browserErrors: string[] }>({
  baseURL: async ({}, use) => {
    const port = process.env.DIPLODOCUS_PREVIEW_PORT;
    if (!port) throw new Error("The preview server did not report its port.");
    await use(`http://127.0.0.1:${port}`);
  },
  browserErrors: [async ({ page }, use, info) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    page.on("console", message => {
      // Chromium requests this optional icon even when the page declares none.
      if (message.location().url.endsWith("/favicon.ico") && message.text().includes("404")) return;
      if (message.type() === "error") errors.push(`${message.location().url}: ${message.text()}`);
    });
    await use(errors);
    if (errors.length) {
      await info.attach("browser-errors", { body: errors.join("\n"), contentType: "text/plain" });
    }
    expect(errors, "Browser console and JavaScript errors").toEqual([]);
  }, { auto: true }],
});

async function capture(page: Page, info: TestInfo, name: string, waitForFrame = true, fullPage = true) {
  if (!process.env.DIPLODOCUS_BROWSER_CAPTURE) return;
  const directory = join(process.env.DIPLODOCUS_BROWSER_ARTIFACTS!, "screenshots", info.project.name);
  await mkdir(directory, { recursive: true });
  const path = join(directory, `${name}.png`);
  // Chromium can finish navigation before its first composited frame is ready.
  if (waitForFrame) {
    await page.evaluate(() => new Promise<void>(resolve => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
    }));
  }
  await page.screenshot({ path, fullPage, animations: "disabled" });
  await info.attach(name, { path, contentType: "image/png" });
}

async function fitsViewport(page: Page) {
  await expect.poll(() => page.evaluate(() =>
    document.documentElement.scrollWidth <= document.documentElement.clientWidth,
  )).toBe(true);
}

function navbarControls(page: Page) {
  return page.locator("header > .brand, header .desktop-sections:visible > ul > li > a, header .api-menu > summary:visible, .site-search, .header-actions > .repository-link:visible");
}

async function chooseTheme(page: Page, info: TestInfo, value: string) {
  if (info.project.name === "mobile") await page.locator(".mobile-menu > summary").click();
  const toggle = page.getByRole("switch", { name: "Dark mode" });
  if (await toggle.isChecked() !== (value === "dark")) await toggle.click();
  if (info.project.name === "mobile") await page.keyboard.press("Escape");
}

async function searchFor(page: Page, query: string) {
  const input = page.getByRole("searchbox");
  if (!(await input.isVisible())) {
    await page.getByRole("button", { name: "Search documentation" }).click();
  }
  await input.fill(query);
}

test("the nested 404 page has navigation without JavaScript", async ({ browser, baseURL }, info) => {
  const context = await browser.newContext({
    baseURL,
    javaScriptEnabled: false,
    viewport: info.project.use.viewport,
  });
  try {
    const page = await context.newPage();
    const response = await page.goto("/missing/deep/page/");
    expect(response?.status()).toBe(404);
    await expect(page.getByRole("heading", { name: "Page not found" })).toBeVisible();
    await expect(page.getByText("404", { exact: true })).toBeVisible();
    const header = page.getByRole("banner");
    await expect(header.getByRole("link").first()).toBeVisible();
    if (info.project.name === "mobile") {
      await header.locator("summary[aria-label='Navigation menu']").click();
    }
    const guide = header.getByRole("link", { name: "Guide", exact: true });
    await expect(guide).toBeVisible();
    const guideUrl = await guide.evaluate(link => (link as HTMLAnchorElement).href);
    expect(new URL(guideUrl).pathname).not.toContain("/missing/");
    expect((await page.request.get(guideUrl)).ok()).toBe(true);
    if (info.project.name === "mobile") {
      await header.locator("summary[aria-label='Navigation menu']").click();
    }
    await fitsViewport(page);
    await capture(page, info, "not-found-light", false);
    await page.emulateMedia({ colorScheme: "dark" });
    await capture(page, info, "not-found-dark", false);
    await page.getByRole("link", { name: "Back to home" }).click();
    await expect(page).toHaveURL(`${baseURL}/`);
    await expect(page.getByRole("heading", { name: homeHeading })).toBeVisible();
  } finally {
    await context.close();
  }
});

test("search works on the nested 404 page", async ({ browser, baseURL }, info) => {
  const context = await browser.newContext({ baseURL, viewport: info.project.use.viewport });
  try {
    const page = await context.newPage();
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto("/missing/deep/page/");
    const index = page.waitForResponse(response => new URL(response.url()).pathname === "/assets/search.json");
    await page.getByRole("button", { name: "Search documentation" }).click();
    await expect(page.getByRole("dialog", { name: "Search documentation" })).toBeVisible();
    expect((await index).ok()).toBe(true);
    expect(errors).toEqual([]);
  } finally {
    await context.close();
  }
});

test("wrapped Markdown preserves continuation spacing and nested structure", async ({ page }, info) => {
  await page.goto("/continuations.html");
  const main = page.getByRole("main");
  await expect(main.locator(".unsupported")).toHaveCount(0);
  await expect(main).toContainText("experimental continuous refinement");
  await expect(main).toContainText("electronic address, without explicit permission");
  await expect(main.locator("em")).toHaveText("emphasized continuation");
  await expect(main.getByRole("link", { name: "linked continuation", exact: true })).toBeVisible();
  await expect(main.locator("ul ul > li > p")).toContainText("Inner text continues with literal  spaces.");
  await expect(main.locator("blockquote blockquote")).toHaveText("Deeper quote continues.");
  await expect(main.locator("ul ol > li")).toHaveText("Ordered text continues.");
  await expect(main.locator("code").filter({ hasText: /^\s+$/ })).toHaveCount(0);
  await fitsViewport(page);
  await capture(page, info, "markdown-continuations");
});

test("Documenter disclosures toggle with and without JavaScript", async ({ page, browser, baseURL }, info) => {
  await page.goto("/disclosures/index.html");
  const disclosure = page.locator("main details.disclosure").first();
  const code = disclosure.locator("pre");
  await expect(code).toBeHidden();
  await expect(page.getByText("This content starts expanded.")).toBeVisible();
  await disclosure.locator("summary").click();
  await expect(code).toBeVisible();
  await expect(code).toContainText("@online{example");
  await fitsViewport(page);
  await capture(page, info, "documenter-disclosure-light");
  await page.emulateMedia({ colorScheme: "dark" });
  await capture(page, info, "documenter-disclosure-dark");
  await disclosure.locator("summary").click();
  await expect(code).toBeHidden();

  const context = await browser.newContext({
    javaScriptEnabled: false,
    viewport: info.project.use.viewport,
  });
  try {
    const native = await context.newPage();
    await native.goto(`${baseURL}/disclosures/index.html`);
    const disclosure = native.locator("main details.disclosure").first();
    await expect(disclosure.locator("pre")).toBeHidden();
    await disclosure.locator("summary").focus();
    await native.keyboard.press("Enter");
    await expect(disclosure.locator("pre")).toBeVisible();
  } finally {
    await context.close();
  }
});

test("color theme follows the system and explicit choices override it", async ({ page }, info) => {
  await page.goto("/guides/comparing-predictions.html");
  const root = page.locator("html");
  const keyword = page.locator("main .syntax-keyword").first();
  await expect(root).toHaveAttribute("data-theme", "system");
  for (const toggle of await page.locator("[data-theme-toggle]").all()) {
    await expect(toggle).not.toBeChecked();
  }
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await expect(keyword).toHaveCSS("color", "rgb(207, 34, 46)");
  await page.emulateMedia({ colorScheme: "dark" });
  for (const toggle of await page.locator("[data-theme-toggle]").all()) {
    await expect(toggle).toBeChecked();
  }
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(17, 25, 31)");
  await expect(keyword).toHaveCSS("color", "rgb(255, 123, 114)");
  await chooseTheme(page, info, "light");
  await expect(root).toHaveCSS("color-scheme", "light");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await expect(keyword).toHaveCSS("color", "rgb(207, 34, 46)");
  await page.emulateMedia({ colorScheme: "light" });
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(root).toHaveAttribute("data-theme", "light");
  for (const toggle of await page.locator("[data-theme-toggle]").all()) {
    await expect(toggle).not.toBeChecked();
  }
  await chooseTheme(page, info, "dark");
  await expect(root).toHaveAttribute("data-theme", "system");
  expect(await page.evaluate(() => localStorage.getItem("diplodocus-theme"))).toBeNull();
  await expect(keyword).toHaveCSS("color", "rgb(255, 123, 114)");
  await page.reload();
  await expect(root).toHaveAttribute("data-theme", "system");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(keyword).toHaveCSS("color", "rgb(207, 34, 46)");
  for (const toggle of await page.locator("[data-theme-toggle]").all()) {
    await expect(toggle).not.toBeChecked();
  }
  await chooseTheme(page, info, "dark");
  await expect(root).toHaveAttribute("data-theme", "dark");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.emulateMedia({ colorScheme: "light" });
  await expect(keyword).toHaveCSS("color", "rgb(255, 123, 114)");
  await chooseTheme(page, info, "light");
  expect(await page.evaluate(() => localStorage.getItem("diplodocus-theme"))).toBeNull();
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(keyword).toHaveCSS("color", "rgb(255, 123, 114)");
});

test("color theme toggle works from the keyboard", async ({ page }, info) => {
  await page.goto("/");
  if (info.project.name === "mobile") {
    await page.locator(".mobile-menu > summary").focus();
    await page.keyboard.press("Enter");
  }
  const toggle = page.getByRole("switch", { name: "Dark mode" });
  await toggle.focus();
  await toggle.press("Space");
  await expect(toggle).toBeChecked();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await toggle.press("Enter");
  await expect(toggle).not.toBeChecked();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "system");
});

test("color theme persists through client navigation and applies before styles load", async ({ page }, info) => {
  await page.goto("/");
  await chooseTheme(page, info, "dark");
  const documentIdentity = await page.evaluateHandle(() => document);
  await page.getByRole("link", { name: "Explore the guide", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
  expect(await documentIdentity.evaluate(original => original === document)).toBe(true);
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  let release!: () => void;
  let requested!: () => void;
  const ready = new Promise<void>(resolve => { release = resolve; });
  const pending = new Promise<void>(resolve => { requested = resolve; });
  await page.route("**/assets/site.css", async route => {
    requested();
    await ready;
    await route.continue();
  });
  const navigation = page.reload();
  try {
    await pending;
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  } finally {
    release();
    await navigation;
  }
  for (const toggle of await page.locator("[data-theme-toggle]").all()) {
    await expect(toggle).toBeChecked();
  }
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(17, 25, 31)");
});

test("color theme synchronizes between tabs and rejects invalid saved values", async ({ page, context }, info) => {
  await page.goto("/");
  const other = await context.newPage();
  try {
    await other.goto(page.url());
    await chooseTheme(page, info, "dark");
    await expect(other.locator("html")).toHaveAttribute("data-theme", "dark");
    for (const toggle of await other.locator("[data-theme-toggle]").all()) {
      await expect(toggle).toBeChecked();
    }
    await other.evaluate(() => localStorage.setItem("diplodocus-theme", "invalid"));
    await expect(page.locator("html")).toHaveAttribute("data-theme", "system");
    for (const toggle of await page.locator("[data-theme-toggle]").all()) {
      await expect(toggle).not.toBeChecked();
    }
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "system");
    await chooseTheme(page, info, "dark");
    await other.evaluate(() => localStorage.clear());
    await expect(page.locator("html")).toHaveAttribute("data-theme", "system");
  } finally {
    await other.close();
  }
});

test("color theme remains usable when browser storage is unavailable", async ({ page }, info) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() { throw new DOMException("Storage blocked", "SecurityError"); },
    });
  });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "system");
  await chooseTheme(page, info, "light");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await chooseTheme(page, info, "dark");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(17, 25, 31)");
});

test("color theme follows the system without JavaScript", async ({ browser, baseURL }, info) => {
  const context = await browser.newContext({
    javaScriptEnabled: false, colorScheme: "dark", baseURL, viewport: info.project.use.viewport,
  });
  const page = await context.newPage();
  try {
    await page.goto("/guides/comparing-predictions.html");
    await expect(page.locator("body")).toHaveCSS("background-color", "rgb(17, 25, 31)");
    await expect(page.locator("main .syntax-keyword").first()).toHaveCSS("color", "rgb(255, 123, 114)");
    for (const toggle of await page.locator("[data-theme-toggle]").all()) await expect(toggle).toBeHidden();
    await capture(page, info, "dark-no-js", false);
    await page.emulateMedia({ colorScheme: "light" });
    await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
    await expect(page.locator("main .syntax-keyword").first()).toHaveCSS("color", "rgb(207, 34, 46)");
  } finally {
    await context.close();
  }
});

test("color theme covers landing pages, search, code controls, and mobile menus", async ({ page }, info) => {
  await page.goto("/");
  await chooseTheme(page, info, "dark");
  await fitsViewport(page);
  await expect(page.locator(".home-action").first()).toHaveCSS("color", "rgb(16, 37, 30)");
  // Measure contrast after the action's existing background transition finishes.
  await expect(page.locator(".home-action").first()).toHaveCSS("background-color", "rgb(144, 207, 190)");
  const contrast = await page.evaluate(() => {
    const luminance = (color: string) => {
      const [r, g, b] = color.match(/[\d.]+/g)!.slice(0, 3).map(value => {
        const channel = Number(value) / 255;
        return channel <= .04045 ? channel / 12.92 : ((channel + .055) / 1.055) ** 2.4;
      });
      return .2126 * r + .7152 * g + .0722 * b;
    };
    return [
      [".home-name", "body"],
      [".home-description", "body"],
      [".home-content a", "body"],
      [".home-action", ".home-action"],
      [".home-feature p", ".home-feature"],
    ].map(([text, surface]) => {
      const foreground = luminance(getComputedStyle(document.querySelector(text)!).color);
      const background = luminance(getComputedStyle(document.querySelector(surface)!).backgroundColor);
      return { text, ratio: (Math.max(foreground, background) + .05) / (Math.min(foreground, background) + .05) };
    });
  });
  for (const { text, ratio } of contrast) expect(ratio, `${text} contrast`).toBeGreaterThanOrEqual(4.5);
  await capture(page, info, "dark-home");
  await page.goto("/guides/comparing-predictions.html");
  await expect(page.locator(".code-block").first()).toHaveCSS("background-color", "rgb(13, 17, 23)");
  await expect(page.locator(".code-toolbar button").first()).toHaveCSS("background-color", "rgb(17, 25, 31)");
  await capture(page, info, "dark-guide");
  await searchFor(page, "mean_squared_error");
  await expect(page.locator("#search-results a").first()).toBeVisible();
  await expect(page.locator(".search-dialog")).toHaveCSS("background-color", "rgb(17, 25, 31)");
  await capture(page, info, "dark-search", true, false);
  await searchFor(page, "");
  await page.keyboard.press("Escape");
  if (info.project.name === "mobile") {
    await page.locator(".mobile-menu > summary").click();
    await expect(page.getByRole("switch", { name: "Dark mode" })).toBeChecked();
    await capture(page, info, "dark-mobile-menu", true, false);
    await page.keyboard.press("Escape");
    await page.locator(".nav-disclosure > summary").click();
    await expect(page.getByRole("dialog")).toHaveCSS("background-color", "rgb(17, 25, 31)");
    await capture(page, info, "dark-drawer", true, false);
    await page.keyboard.press("Escape");
  }
  await fitsViewport(page);
});

test("code chunks and API signatures stay highlighted without JavaScript", async ({ browser, baseURL }, info) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL, viewport: info.project.use.viewport });
  const page = await context.newPage();
  try {
    await page.goto("/guides/comparing-predictions.html");
    const blocks = page.locator("main pre.syntax-code");
    await expect(blocks).toHaveCount(4);
    for (const block of await blocks.all()) {
      const colors = await block.locator("span").evaluateAll(elements =>
        [...new Set(elements.map(element => getComputedStyle(element).color))],
      );
      expect(colors.length).toBeGreaterThan(1);
    }
    await expect(blocks.nth(0).locator("code")).toHaveText("from tinystats import mean_squared_error\n\nmean_squared_error([1.0, 2.0], [1.0, 3.0])\n# 0.5\n", { useInnerText: false });
    await fitsViewport(page);
    // Disabled JavaScript prevents animation-frame callbacks from running.
    await capture(page, info, "syntax-highlighting", false);

    for (const language of ["Python", "R", "Julia", "Rust"]) {
      await page.goto("/guides/comparing-predictions.html");
      const heading = page.getByRole("heading", { name: language, exact: true });
      const href = await heading.locator("xpath=following-sibling::p[1]").getByRole("link").getAttribute("href");
      await page.goto(new URL(href!, page.url()).href);
      const signature = page.locator("main pre.syntax-code").first();
      await expect(signature).toBeVisible();
      expect(await signature.locator("span").count()).toBeGreaterThan(0);
      await fitsViewport(page);
    }
  } finally {
    await context.close();
  }
});

test("QMD guide front matter renders the title block and controls section navigation", async ({ page }, info) => {
  await page.goto("/console-output/guide-front-matter.html");
  await expect(page.locator("main kbd")).toHaveText("Ctrl-F");
  await expect(page.getByText("Search this file for a metric.")).toHaveCount(0);
  await expect(page.getByText("Compare the metrics on this page.")).toBeVisible();
  await expect(page.getByRole("main")).not.toContainText("in this file");
  await expect(page.locator("main pre")).toHaveCount(1);
  const markdown = await page.request.get("/console-output/guide-front-matter.md");
  const text = await markdown.text();
  expect(text).toContain("Compare the metrics in this file.");
  expect(text).toContain("Plain file example");
  expect(text).not.toContain("Compare the metrics on this page.");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Comparing prediction metrics");
  await expect(page.getByText("A worked example using the same inputs")).toBeVisible();
  await expect(page.getByText("Maya Chen, Rafael Ortiz · 2026-03-05")).toBeVisible();
  await expect(page.locator("meta[name=description]")).toHaveAttribute(
    "content", "A guide to comparing prediction metrics on a shared dataset.",
  );
  await expect(page.getByRole("heading", { name: "1.1 Inputs" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Input checks", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Section 1.1" })).toHaveJSProperty(
    "href", new URL("#sec-inputs", page.url()).href,
  );
  await fitsViewport(page);
  const title = page.locator("summary.callout-title");
  await expect(title).toHaveText(/Compare like with like/);
  const advice = page.getByText("Use the same units for all predictions.");
  await expect(advice).toBeHidden();
  await title.click();
  await expect(advice).toBeVisible();
  await capture(page, info, "qmd-guide-front-matter");
  const toc = page.getByRole("navigation", { name: "On this page" });
  if (info.project.name === "mobile") await toc.getByText("On this page", { exact: true }).click();
  await expect(toc.getByRole("link", { name: "1 Setup" })).toBeVisible();
  await expect(toc.getByRole("link", { name: "Further reading" })).toBeVisible();
  await expect(toc.getByRole("link", { name: /Inputs|Background/ })).toHaveCount(0);
  await toc.getByRole("link", { name: "3 Results" }).press("Enter");
  await expect(page).toHaveURL(/#sec-results$/);
});

test("API signatures have stable line breaks and no copy buttons", async ({ page }, info) => {
  for (const language of ["Python", "R", "Julia", "Rust"]) {
    await page.goto("/guides/comparing-predictions.html");
    const heading = page.getByRole("heading", { name: language, exact: true });
    const href = await heading.locator("xpath=following-sibling::p[1]").getByRole("link").getAttribute("href");
    await page.goto(new URL(href!, page.url()).href);
    const signatures = page.locator("main pre[data-signature]");
    await expect(signatures.first()).toBeVisible();
    await expect(page.locator(".code-block pre[data-signature]")).toHaveCount(0);
    const text = await signatures.allTextContents();
    const viewport = page.viewportSize()!;
    await page.setViewportSize({ ...viewport, width: viewport.width > 600 ? 600 : 320 });
    expect(await signatures.allTextContents()).toEqual(text);
    await expect(signatures.first()).toHaveCSS("white-space", "pre");
    await fitsViewport(page);
    await page.setViewportSize(viewport);
    await capture(page, info, `signature-${language.toLowerCase()}`);
  }
});

for (const [path, title, name] of [
  ["/", homeHeading, "home"],
  ["/overview.html", "Tiny Stats", "overview"],
  ["/guides/comparing-predictions.html", "Comparing predictions", "guide"],
  ["/packages/python/", "Tiny Stats for Python", "python-package"],
  ["/packages/r/", "Tiny Stats for R", "r-package"],
  ["/packages/julia/", "Tiny Stats for Julia", "julia-package"],
  ["/packages/rust/", "Tiny Stats for Rust", "rust-package"],
  ["/getting-started/quick-start.html", "Quick start", "quick-start"],
  ["/guides/choosing-a-metric.html", "Choosing a metric", "choosing-a-metric"],
  ["/packages/python/guides/evaluating-models.html", "Evaluating models in Python", "python-guide"],
]) {
  test(`${name} has one title and fits the viewport`, async ({ page }, info) => {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
    const navigation = page.getByRole("navigation", { name: "Documentation" });
    if (name === "home") {
      await expect(navigation.locator(".nav-disclosure")).not.toBeVisible();
      const features = (await page.locator(".home-features").boundingBox())!;
      const content = (await page.locator(".home-content").boundingBox())!;
      expect(content.x).toBeCloseTo(features.x, 1);
      expect(content.width).toBeCloseTo(features.width, 1);
    } else await expect(navigation).toBeVisible();
    await fitsViewport(page);
    if (name === "python-guide") {
      await openNavigation(page, info);
      await expect(sections(page, info).locator('[aria-current="true"]')).toHaveText("Python");
      await expect(page.getByRole("navigation", { name: "Documentation" }).locator('[aria-current="page"]')).toHaveText(title);
      await expect(page.getByRole("navigation", { name: "Documentation" }).getByRole("link", { name: "Choosing a metric" })).toHaveCount(0);
    }
    if (name === "guide") {
      const image = page.getByRole("img");
      await expect(image).toBeVisible();
      await expect.poll(() => image.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
    }
    await capture(page, info, name);
  });
}

for (const [layout, title] of [["wide", "Project overview"], ["full", "Workspace overview"]]) {
  test(`${layout} layout restores documentation navigation`, async ({ page }, info) => {
    if (info.project.name === "desktop") await page.setViewportSize({ width: 1920, height: 900 });
    await page.goto("/");
    const mobile = info.project.name === "mobile";
    await expect(page.locator("main")).toHaveCSS("padding-top", mobile ? "40px" : "72px");
    const homeBounds = (await page.locator("main").boundingBox())!;
    const brandBounds = await page.locator(".brand").boundingBox();
    await page.goto(`/${layout}-layout.html`);
    await expect(page.locator("body")).toHaveAttribute("data-layout", layout);
    await expect(page.locator("main")).toHaveCSS("padding-top", mobile ? "24px" : "32px");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
    await expect(page.locator(".layout > nav")).toBeHidden();
    await expect(page.locator(".nav-disclosure")).toBeHidden();
    await expect(page.locator(".page-toc")).toHaveCount(0);
    await expect(page.locator(".home-hero")).toHaveCount(0);
    const bounds = (await page.locator("main").boundingBox())!;
    if (layout === "wide") {
      expect(bounds.x).toBeCloseTo(homeBounds.x, 1);
      expect(bounds.width).toBeCloseTo(homeBounds.width, 1);
    } else if (info.project.name === "desktop") {
      expect(bounds.width).toBeGreaterThan(homeBounds.width);
    }
    expect(await page.locator(".brand").boundingBox()).toEqual(brandBounds);
    await fitsViewport(page);
    await capture(page, info, `${layout}-layout`);
    const shell = await page.evaluateHandle(() => ({ document, header: document.querySelector("header") }));
    const otherLayout = layout === "wide" ? "full" : "wide";
    await page.getByRole("main").getByRole("link", { name: `Use the ${otherLayout} layout` }).click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", otherLayout);
    await page.getByRole("main").getByRole("link", { name: `Use the ${layout} layout` }).click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", layout);
    await page.getByRole("main").getByRole("link", { name: "Read the guide" }).click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", "docs");
    await expect(page.locator(".page-toc")).toBeVisible();
    await openNavigation(page, info);
    await page.getByRole("navigation", { name: "Documentation" }).getByRole("link", { name: title, exact: true }).click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", layout);
    await expect(page.locator(".layout > nav")).toBeHidden();
    await expect(page.locator(".page-toc")).toHaveCount(0);
    await page.goBack();
    await expect(page.locator("body")).toHaveAttribute("data-layout", "docs");
    await page.goForward();
    await expect(page.locator("body")).toHaveAttribute("data-layout", layout);
    expect(await shell.evaluate(value => value.document === document && value.header === document.querySelector("header"))).toBe(true);
    await shell.dispose();
    await page.getByRole("main").getByRole("link", { name: "landing page" }).click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", "home");
    await expect(page.locator(".layout > nav")).toBeHidden();
  });

  test(`${layout} layout works without JavaScript`, async ({ browser, baseURL }, info) => {
    const context = await browser.newContext({ javaScriptEnabled: false, baseURL, viewport: info.project.use.viewport });
    try {
      const page = await context.newPage();
      await page.goto(`/${layout}-layout.html`);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
      await expect(page.locator(".layout > nav")).toBeHidden();
      await expect(page.locator(".page-toc")).toHaveCount(0);
      await fitsViewport(page);
      await page.getByRole("main").getByRole("link", { name: "Read the guide" }).click();
      await expect(page.locator("body")).toHaveAttribute("data-layout", "docs");
      await expect(page.locator(".nav-disclosure")).toBeVisible();
    } finally {
      await context.close();
    }
  });
}

test("full layout content aligns with both ends of the navbar", async ({ page }, info) => {
  await page.goto("/full-layout.html");
  const widths = info.project.name === "desktop" ? [760, 761, 1024, 1280, 1920] : [390];
  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    const brand = (await page.locator("header > .brand").boundingBox())!;
    const actions = (await page.locator(".header-actions").boundingBox())!;
    const content = await page.getByRole("main").evaluate(element => {
      const bounds = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      return {
        left: bounds.left + parseFloat(style.paddingLeft),
        right: bounds.right - parseFloat(style.paddingRight),
      };
    });
    expect(content.left).toBeCloseTo(brand.x, 0);
    expect(content.right).toBeCloseTo(actions.x + actions.width, 0);
    await fitsViewport(page);
    await capture(page, info, `full-layout-alignment-${width}`);
  }
});

test("homepage action icons preserve accessible labels and navigation", async ({ page }) => {
  await page.goto("/");
  for (const [label, heading] of [["Get started", "Quick start"], ["Explore the guide", "Tiny Stats"]]) {
    const action = page.locator(".home-action").filter({ hasText: label });
    await expect(action).toHaveAccessibleName(label);
    const icon = action.locator("svg");
    await expect(icon).toBeVisible();
    await expect(icon).toHaveAttribute("aria-hidden", "true");
    await expect(icon).toHaveAttribute("focusable", "false");
    await expect(icon).toHaveCSS("width", "18px");
    await expect(icon).toHaveCSS("height", "18px");
    await expect(icon).toHaveCSS("stroke", await action.evaluate(element => getComputedStyle(element).color));
    await fitsViewport(page);
    await action.click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(heading);
    await page.goBack();
    await expect(action.locator("svg")).toBeVisible();
  }
});

test("external homepage actions support keyboard navigation", async ({ page }, info) => {
  await page.goto("/");
  const url = "https://github.com/jolars/diplodocus";
  const action = page.locator(".home-actions").getByRole("link", { name: "Source code", exact: true });
  await expect(action).toHaveAttribute("href", url);
  await expect(action).toHaveAccessibleName("Source code");
  await fitsViewport(page);
  await capture(page, info, "external-homepage-action");
  await page.route(url, route => route.fulfill({ contentType: "text/html", body: "<h1>Source repository</h1>" }));
  await action.focus();
  await expect(action).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(url);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Source repository");
});

test("navbar links stay in place when switching sections", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "The top navbar is shown on desktop.");
  await page.goto("/overview.html");
  const links = page.locator("header .desktop-sections a");
  const controls = navbarControls(page);
  const positions = await controls.evaluateAll(elements => elements.map(element => {
    const { x, width } = element.getBoundingClientRect();
    return { x, width };
  }));
  const count = await links.count();
  for (let selected = 1; selected <= count; selected++) {
    const index = selected % count;
    await openSections(page, info);
    await links.nth(index).click();
    await expect(links.nth(index)).toHaveAttribute("aria-current", "true");
    for (let link = 0; link < positions.length; link++) {
      const bounds = (await controls.nth(link).boundingBox())!;
      expect(bounds.x).toBeCloseTo(positions[link].x, 1);
      expect(bounds.width).toBeCloseTo(positions[link].width, 1);
    }
  }
  await capture(page, info, "navbar-stable-sections");
});

test("landing navbar stays opaque and its border spans the viewport after scrolling", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "The upper navbar scrolls away on phones.");
  await page.setViewportSize({ width: 1280, height: 600 });
  await page.goto("/");
  const border = () => page.locator("header").evaluate(element => {
    const style = getComputedStyle(element, "::after");
    return { opacity: style.opacity, left: style.left, right: style.right, width: parseFloat(style.width) };
  });
  await expect.poll(async () => (await border()).opacity).toBe("0");
  const brand = page.locator("header > .brand");
  const before = await brand.boundingBox();
  const branding = await brand.screenshot({ animations: "disabled" });
  await page.evaluate(() => scrollTo(0, 200));
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(200);
  await expect.poll(async () => (await border()).opacity).toBe("1");
  const visible = await border();
  expect(visible.left).toBe("0px");
  expect(visible.right).toBe("0px");
  expect(visible.width).toBe(await page.evaluate(() => document.body.clientWidth));
  expect(await brand.boundingBox()).toEqual(before);
  expect((await brand.screenshot({ animations: "disabled" })).equals(branding),
    "Page content stays hidden behind the navbar branding").toBe(true);
  await capture(page, info, "landing-navbar-scrolled", true, false);
  await page.evaluate(() => scrollTo(0, 0));
  await expect.poll(async () => (await border()).opacity).toBe("0");
});

test("landing page shares the navbar with guides and all language sections", async ({ page }, info) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(homeHeading);
  await expect(page.locator(".home-feature")).toHaveCount(4);
  await expect(page.locator(".home-artwork img")).toBeVisible();
  await openSections(page, info);
  await expect(sections(page, info).getByRole("link")).toHaveText(["Guide", "Python", "R", "Julia", "Rust", "C++"]);
  await expect(sections(page, info).locator("[aria-current]")).toHaveCount(0);
  const shell = await page.evaluateHandle(() => ({
    document,
    elements: [...document.querySelectorAll("header, header a, .brand-logo, .site-search, .search-dialog")],
  }));
  const geometry = () => navbarControls(page)
    .evaluateAll(elements => elements.map(element => element.getBoundingClientRect().toJSON()));
  const positions = await geometry();
  const stableNavbar = async () => {
    expect(await shell.evaluate(value => value.document === document && value.elements.every(element => element.isConnected))).toBe(true);
    expect(await geometry()).toEqual(positions);
    await fitsViewport(page);
  };
  await expect(page.locator(".brand")).toBeVisible();
  await stableNavbar();
  await page.getByRole("link", { name: "Get started", exact: true }).click();
  await expect(page.locator(".brand")).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Quick start");
  await stableNavbar();
  await openSections(page, info);
  await sections(page, info).getByRole("link", { name: "Guide", exact: true }).click();
  await expect(page).toHaveURL(/\/overview\.html$/);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
  await stableNavbar();
  await capture(page, info, "landing-guide");
  for (const language of ["Python", "R", "Julia", "Rust"]) {
    await openSections(page, info);
    await sections(page, info).getByRole("link", { name: language, exact: true }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(`Tiny Stats for ${language}`);
    await expect(sections(page, info).locator('[aria-current="true"]')).toHaveText(language);
    await stableNavbar();
    await page.locator(".brand").click();
    await expect(page.locator("body")).toHaveAttribute("data-layout", "home");
    await expect(page.locator(".nav-disclosure")).not.toBeVisible();
    await expect(sections(page, info).locator("[aria-current]")).toHaveCount(0);
    await stableNavbar();
  }
  await page.getByRole("link", { name: "Explore the guide", exact: true }).click();
  await expect(page).toHaveURL(/\/overview\.html$/);
  await stableNavbar();
  await shell.dispose();
});

test("client navigation keeps the shell and logo mounted while updating the page", async ({ page }, info) => {
  await page.goto("/overview.html");
  const brand = page.locator("header > .brand");
  const logo = brand.locator(".brand-logo");
  await expect.poll(() => logo.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
  const shell = await page.evaluateHandle(() => ({
    document,
    elements: ["header", ".desktop-sections", ".mobile-sections", ".layout > nav", ".brand", ".brand-logo", ".site-search", ".search-dialog"]
      .map(selector => document.querySelector(selector)!),
  }));
  const before = await brand.boundingBox();
  let loads = 0;
  page.on("load", () => loads++);
  let release!: () => void;
  let requested!: () => void;
  const ready = new Promise<void>(resolve => { release = resolve; });
  const started = new Promise<void>(resolve => { requested = resolve; });
  await page.route("**/guides/comparing-predictions.html", async route => {
    const response = await route.fetch();
    requested();
    await ready;
    await route.fulfill({ response });
  });
  try {
    const link = page.getByRole("main").getByRole("link", { name: "Comparing predictions", exact: true });
    await link.focus();
    await page.keyboard.press("Enter");
    await started;
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
    expect(await shell.evaluate(value => value.document === document && value.elements.every(element => element.isConnected))).toBe(true);
    const waiting = await brand.boundingBox();
    expect(waiting!.x).toBeCloseTo(before!.x, 1);
    expect(waiting!.width).toBeCloseTo(before!.width, 1);
    expect(await logo.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
    release();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Comparing predictions");
    await expect(page).toHaveTitle("Comparing predictions · Tiny Stats");
    const heading = page.getByRole("main").getByRole("heading", { level: 1 });
    await expect(heading).toBeFocused();
    await expect(heading).toHaveAttribute("tabindex", "-1");
    await openNavigation(page, info);
    await expect(page.locator('.contextual-nav [aria-current="page"]')).toHaveText("Comparing predictions");
    await openSections(page, info);
    await sections(page, info).getByRole("link", { name: "Python", exact: true }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for Python");
    await expect(sections(page, info).locator('[aria-current="true"]')).toHaveText("Python");
    if (info.project.name === "mobile") {
      await expect(page.locator(".nav-disclosure")).not.toHaveAttribute("open");
    }
    await searchFor(page, "mean_squared_error");
    await page.locator("#search-results").getByRole("link", {
      name: "mean_squared_error", exact: true,
    }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Mean squared error");
    await expect(page).toHaveTitle("Mean squared error · Tiny Stats");
    expect(await shell.evaluate(value => value.document === document && value.elements.every(element => element.isConnected))).toBe(true);
    expect(loads).toBe(0);
    await searchFor(page, "Choosing a metric");
    await expect(page.locator("#search-results").getByRole("link", { name: "Choosing a metric", exact: true })).toBeVisible();
    await searchFor(page, "");
    await expect(page.locator("#search-results > li")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await capture(page, info, "client-navigation-shell");
  } finally {
    release();
    await page.unrouteAll({ behavior: "ignoreErrors" });
    await shell.dispose();
  }
});

async function followFixtureLink(page: Page, href: string) {
  await page.evaluate(destination => {
    document.getElementById("navigation-fixture")?.remove();
    const link = document.createElement("a");
    link.id = "navigation-fixture";
    link.href = destination;
    link.textContent = "Navigation fixture";
    document.querySelector("main")!.prepend(link);
  }, href);
  // The fixture link must not change the scroll position being tested.
  await page.getByRole("main").getByRole("link", { name: "Navigation fixture", exact: true }).dispatchEvent("click", { button: 0 });
}

test("client navigation restores history, scroll, and same-page and cross-page fragments", async ({ page }) => {
  await page.goto("/guides/comparing-predictions.html");
  await page.evaluate(() => window.scrollTo(0, 500));
  const savedScroll = await page.evaluate(() => window.scrollY);
  expect(savedScroll).toBeGreaterThan(0);
  // Dispatching the link avoids Playwright scrolling it into view before the click.
  await page.getByRole("main").getByRole("link", { name: "Choosing a metric", exact: true }).dispatchEvent("click", { button: 0 });
  await expect(page).toHaveTitle("Choosing a metric · Tiny Stats");
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
  await page.goBack();
  await expect(page).toHaveURL(/\/guides\/comparing-predictions\.html$/);
  await expect(page).toHaveTitle("Comparing predictions · Tiny Stats");
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeCloseTo(savedScroll, 0);
  await page.goForward();
  await expect(page).toHaveURL(/\/guides\/choosing-a-metric\.html$/);
  await expect(page).toHaveTitle("Choosing a metric · Tiny Stats");

  await followFixtureLink(page, "/guides/comparing-predictions.html#rust");
  await expect(page).toHaveURL(/comparing-predictions\.html#rust$/);
  await expect(page.locator("#rust")).toBeInViewport();
  await expect(page.locator("#rust")).toBeFocused();
  await followFixtureLink(page, "#python");
  await expect(page.locator("#python")).toBeInViewport();
  await expect(page.locator("#python")).toBeFocused();
  await page.goBack();
  await expect(page).toHaveURL(/#rust$/);
  await expect(page.locator("#rust")).toBeInViewport();
  await page.goForward();
  await expect(page).toHaveURL(/#python$/);
  await expect(page.locator("#python")).toBeInViewport();
  await page.keyboard.press("Control+Home");
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
  await followFixtureLink(page, "/tabsets.html#nested-output");
  await expect(page.getByText("Nested output.", { exact: true })).toBeVisible();
  await expect(page.getByText("Nested output.", { exact: true })).toBeInViewport();
  await page.goBack();
  await expect(page).toHaveURL(/comparing-predictions\.html#python$/);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
});

test("client navigation initializes code and tabsets on every visit without duplicate controls", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/");
  for (let visit = 0; visit < 2; visit++) {
    await followFixtureLink(page, "/tabsets.html");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tabsets");
    await expect(page.locator(".tabset-controls")).toHaveCount(4);
    const first = page.locator(".panel-tabset").first();
    const python = first.getByRole("tab", { name: "Python", exact: true });
    await expect(python).toHaveAttribute("data-tab-icon", "python");
    await python.click();
    await expect(first.getByText("Python content.", { exact: true })).toBeVisible();
    await first.getByRole("tab", { name: "Python", exact: true }).press("ArrowRight");
    await expect(first.getByRole("tab", { name: "R", exact: true })).toBeFocused();
    await followFixtureLink(page, "/guides/comparing-predictions.html");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Comparing predictions");
    await expect(page.locator("main .code-block")).toHaveCount(4);
    await expect(page.locator(".code-block .code-block")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Copy code", exact: true })).toHaveCount(4);
    const block = page.locator("main .code-block").first();
    await block.getByRole("button", { name: "Copy code", exact: true }).click();
    await expect(block.getByRole("status")).toHaveText("Copied!");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(await block.locator("pre code").textContent());
  }
});

test("code tools survive client navigation and wrapping preserves clipboard text", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/");
  for (let visit = 0; visit < 2; visit++) {
    await followFixtureLink(page, "/console-output/index.html");
    const tools = page.getByRole("group", { name: "Code visibility" });
    await expect(tools).toBeVisible();
    const example = page.locator("main .code-source").filter({ hasText: "long.txt" });
    await expect(example).toBeVisible();
    await example.getByRole("button", { name: "Copy code" }).click();
    await expect(example.getByRole("status")).toHaveText("Copied!");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("abcdefghij".repeat(15) + "\n");
    await tools.getByRole("button", { name: "Hide all code" }).press("Enter");
    await expect(example).toBeHidden();
    await followFixtureLink(page, "/overview.html");
    await expect(tools).toHaveCount(0);
  }
});

test("client navigation cancels stale responses when another link or Back wins", async ({ page }) => {
  await page.goto("/overview.html");
  const pending: { release: () => void; finished: Promise<void> }[] = [];
  await page.route("**/guides/comparing-predictions.html", async route => {
    const response = await route.fetch();
    let release!: () => void;
    let finish!: () => void;
    const ready = new Promise<void>(resolve => { release = resolve; });
    const finished = new Promise<void>(resolve => { finish = resolve; });
    pending.push({ release, finished });
    await ready;
    try { await route.fulfill({ response }); } catch {}
    finish();
  });
  try {
    await page.getByRole("main").getByRole("link", { name: "Comparing predictions", exact: true }).click();
    await expect.poll(() => pending.length).toBe(1);
    await page.getByRole("main").getByRole("link", { name: "Choosing a metric", exact: true }).click();
    await expect(page).toHaveTitle("Choosing a metric · Tiny Stats");
    pending[0].release();
    await pending[0].finished;
    await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    await expect(page).toHaveTitle("Choosing a metric · Tiny Stats");

    await followFixtureLink(page, "/guides/comparing-predictions.html");
    await expect.poll(() => pending.length).toBe(2);
    await page.goBack();
    await expect(page).toHaveURL(/\/overview\.html$/);
    await expect(page).toHaveTitle("Tiny Stats");
    pending[1].release();
    await pending[1].finished;
    await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
    await expect(page).toHaveURL(/\/overview\.html$/);
  } finally {
    for (const request of pending) request.release();
    await page.unrouteAll({ behavior: "ignoreErrors" });
  }
});

test("client navigation leaves modified, external, download, and new-window links native", async ({ page }) => {
  await page.goto("/");
  const prevented = await page.evaluate(() => {
    const cases = [
      { href: "/packages/python/", control: { ctrlKey: true } },
      { href: "/packages/python/", control: { metaKey: true } },
      { href: "/packages/python/", control: { shiftKey: true } },
      { href: "/packages/python/", control: { altKey: true } },
      { href: "/packages/python/", control: { button: 1 } },
      { href: "/packages/python/", target: "_blank" },
      { href: "/packages/python/", download: "package.html" },
      { href: "https://example.com/" },
      { href: "mailto:docs@example.com" },
      { href: "/assets/site.css" },
    ];
    return cases.map(({ href, target, download, control }) => {
      const link = document.createElement("a");
      link.href = href;
      if (target) link.target = target;
      if (download) link.download = download;
      document.querySelector("main")!.append(link);
      let canceled = false;
      const stopNativeAction = (event: MouseEvent) => {
        canceled = event.defaultPrevented;
        event.preventDefault();
      };
      window.addEventListener("click", stopNativeAction, { once: true });
      link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...control }));
      link.remove();
      return canceled;
    });
  });
  expect(prevented).toEqual(Array(10).fill(false));
  await expect(page).toHaveTitle("Tiny Stats");
});

test("client navigation falls back to document navigation for incompatible and non-HTML responses", async ({ page }) => {
  for (const [path, contentType, body] of [
    ["/other.html", "text/html", "<!doctype html><html><head><title>Other application</title></head><body>Other application</body></html>"],
    ["/plain.html", "text/plain", "Plain response"],
  ]) {
    await page.goto("/");
    let documentRequests = 0;
    await page.route(`**${path}`, async route => {
      if (route.request().isNavigationRequest()) documentRequests++;
      await route.fulfill({ status: 200, contentType, body });
    });
    await followFixtureLink(page, path);
    await expect(page).toHaveURL(new RegExp(`${path}$`));
    await expect(page.locator("body")).toContainText(path === "/other.html" ? "Other application" : "Plain response");
    expect(documentRequests).toBe(1);
    await page.unroute(`**${path}`);
  }
});

test("navbar and sidebars share outer margins", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "The sidebars stack on mobile.");
  await page.goto("/guides/comparing-predictions.html");
  for (const width of [1024, 1280, 1920]) {
    await page.setViewportSize({ width, height: 900 });
    const brand = (await page.locator("header > .brand").boundingBox())!;
    const search = (await page.locator(".header-actions").boundingBox())!;
    const searchIcon = (await page.locator(".site-search svg").boundingBox())!;
    const themeTrack = (await page.locator(".header-actions > .theme-control .theme-toggle-track").boundingBox())!;
    const repositoryIcon = (await page.locator(".header-actions > .repository-link svg").boundingBox())!;
    const gapBeforeToggle = themeTrack.x - searchIcon.x - searchIcon.width;
    const gapAfterToggle = repositoryIcon.x - themeTrack.x - themeTrack.width;
    expect(gapBeforeToggle).toBeCloseTo(gapAfterToggle);
    const sidebar = (await page.locator(".layout > nav .nav-group h2").first().boundingBox())!;
    const contentWidth = await page.evaluate(() => document.body.clientWidth);
    expect(brand.x).toBeCloseTo(contentWidth - search.x - search.width, 0);
    expect(sidebar.x).toBeCloseTo(brand.x, 0);
    if (width >= 1100) {
      const toc = (await page.locator(".page-toc").boundingBox())!;
      expect(toc.x + toc.width).toBeCloseTo(search.x + search.width, 0);
      const article = (await page.getByRole("main").boundingBox())!;
      expect(article.x + article.width / 2).toBeCloseTo(contentWidth / 2, 0);
      expect(toc.x).toBeGreaterThanOrEqual(article.x + article.width - 1);
    }
    await fitsViewport(page);
    await capture(page, info, `navbar-alignment-${width}`);
  }
});

test("desktop sidebar stays pinned at the page bottom and scrolls independently", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "Mobile navigation stays in the page flow.");
  await page.setViewportSize({ width: 1280, height: 400 });
  await page.goto("/guides/comparing-predictions.html");
  const sidebar = page.getByRole("navigation", { name: "Documentation", exact: true });
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  await expect(page.locator(".site-footer")).toBeInViewport();
  const box = (await sidebar.boundingBox())!;
  expect(box.y).toBeCloseTo(0, 0);
  expect(box.height).toBeCloseTo(400, 0);
  const pageScroll = await page.evaluate(() => window.scrollY);
  await sidebar.hover();
  await page.mouse.wheel(0, 300);
  await expect.poll(() => sidebar.locator(".nav-disclosure").evaluate(element => element.scrollTop)).toBeGreaterThan(0);
  expect(await page.evaluate(() => window.scrollY)).toBe(pageScroll);
  await capture(page, info, "sidebar-at-page-bottom", true, false);
});

test("navbar branding stays visible while reaching lower navigation links", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "Mobile navigation stays in the page flow.");
  await page.setViewportSize({ width: 1280, height: 400 });
  await page.goto("/overview.html");
  const sidebar = page.getByRole("navigation", { name: "Documentation", exact: true });
  const brand = page.locator("header > .brand");
  const before = (await brand.boundingBox())!;
  const link = sidebar.getByRole("link", { name: "Inspecting residuals", exact: true });
  await link.scrollIntoViewIfNeeded();
  expect(await sidebar.locator(".nav-disclosure").evaluate(element => element.scrollTop)).toBeGreaterThan(0);
  const after = (await brand.boundingBox())!;
  expect(after.y).toBeCloseTo(before.y, 0);
  await expect(brand).toBeInViewport({ ratio: 1 });
  await link.click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Inspecting residuals");
  await expect(brand).toBeInViewport({ ratio: 1 });
  await capture(page, info, "sidebar-branding", true, false);
});

test("brand title stays in place while the logo loads", async ({ page }, info) => {
  let releaseImages!: () => void;
  const imagesReady = new Promise<void>(resolve => { releaseImages = resolve; });
  await page.route("**/assets/*", async route => {
    if (route.request().resourceType() === "image") await imagesReady;
    await route.continue();
  });
  await page.goto("/packages/python/", { waitUntil: "domcontentloaded" });
  const brand = page.locator("header > .brand");
  const logo = brand.locator(".brand-logo");
  const title = brand.locator("span");
  await expect(logo).toBeAttached();
  expect(await logo.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBe(0);
  const before = (await title.boundingBox())!;
  releaseImages();
  await expect.poll(() => logo.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
  const after = (await title.boundingBox())!;
  expect(after.x).toBeCloseTo(before.x, 1);
  expect(after.y).toBeCloseTo(before.y, 1);
  await capture(page, info, "brand-logo-loaded");
});

test("navbar logo loads on nested pages and links home", async ({ page }, info) => {
  for (const path of ["/overview.html", "/guides/comparing-predictions.html", "/packages/python/"]) {
    await page.goto(path);
    const brand = page.locator("header > .brand");
    const logo = brand.locator(".brand-logo");
    await expect(brand).toHaveAccessibleName("Tiny Stats");
    await expect(logo).toBeVisible();
    await expect(logo).toHaveAttribute("alt", "");
    await expect.poll(() => logo.evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
    const image = await logo.boundingBox();
    const title = await brand.locator("span").boundingBox();
    expect(image!.x + image!.width).toBeLessThanOrEqual(title!.x);
    expect(image!.height).toBeLessThanOrEqual(28);
    await fitsViewport(page);
    await brand.click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(homeHeading);
  }
  await capture(page, info, "navbar-logo");
});

test("discovered community links preserve repository and site destinations", async ({ page }, info) => {
  await page.goto("/packages/r/community.html");
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("Community");
  for (const [label, path] of [
    ["specification", "spec/README.md#contract"],
    ["trust policy", "TRUST.md"],
    ["operations guide", "OPERATIONS.md"],
  ]) {
    await expect(main.getByRole("link", { name: label, exact: true }))
      .toHaveAttribute("href", `https://github.com/jolars/diplodocus/blob/main/${path}`);
  }
  expect(await main.getByRole("link", { name: "documentation", exact: true }).evaluate((link: HTMLAnchorElement) => link.pathname))
    .toBe("/overview.html");
  await fitsViewport(page);
  await capture(page, info, "r-community");
  await main.getByRole("link", { name: "documentation", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
});

test("footer identifies the docs and exposes project, license, and generator links", async ({ page }, info) => {
  for (const path of ["/", "/guides/comparing-predictions.html", "/packages/r/"]) {
    await page.goto(path);
    const footer = page.getByRole("contentinfo");
    await expect(footer).toHaveCount(1);
    await expect(footer).toBeVisible();
    if (path === "/guides/comparing-predictions.html") {
      await expect(footer).not.toBeInViewport();
    }
    await expect(footer.getByRole("link", { name: "GitHub", exact: true })).toHaveCount(0);
    await openSections(page, info);
    const repository = page.locator("header").getByRole("link", { name: "GitHub", exact: true });
    await expect(repository).toHaveAttribute("href", "https://github.com/jolars/diplodocus");
    await expect(repository).toHaveText("");
    await expect(repository.locator("svg")).toBeVisible();
    if (info.project.name === "mobile") await page.locator(".mobile-menu > summary").click();
    await expect(footer).toContainText("Docs: dev");
    await expect(footer).toContainText("© 2026 Diplodocus contributors");
    await expect(footer).toContainText("MIT or Apache-2.0");
    for (const [label, url] of [
      ["Report an issue", "https://github.com/jolars/diplodocus/issues"],
      ["MIT", "https://github.com/jolars/diplodocus/blob/main/LICENSE-MIT"],
      ["Apache-2.0", "https://github.com/jolars/diplodocus/blob/main/LICENSE-APACHE"],
      ["Diplodocus", "https://diplodocus.cc/"],
    ]) {
      await expect(footer.getByRole("link", { name: label, exact: true })).toHaveAttribute("href", url);
    }
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    // Integer scroll positions can leave a fraction of a pixel below the viewport.
    await expect(footer).toBeInViewport({ ratio: 0.99 });
    const layout = await page.locator(".layout").boundingBox();
    const box = await footer.boundingBox();
    expect(box!.y).toBeGreaterThanOrEqual(layout!.y + layout!.height - 1);
    if (info.project.name === "desktop" && path !== "/") {
      const sidebar = (await page.locator(".layout > nav").boundingBox())!;
      expect(box!.x).toBeCloseTo(sidebar.x + sidebar.width, 0);
    } else {
      expect(box!.x).toBe(0);
    }
    expect(box!.x + box!.width).toBe(await page.evaluate(() => document.body.clientWidth));
    expect(Math.abs(box!.y + box!.height - page.viewportSize()!.height)).toBeLessThan(1);
    await fitsViewport(page);
  }
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture(page, info, "footer");
});

test("phone documentation controls stay pinned as the upper navbar scrolls away", async ({ page }, info) => {
  test.skip(info.project.name !== "mobile", "The documentation controls are pinned on phones.");
  await page.goto("/guides/comparing-predictions.html");
  const sidebar = page.locator(".layout > nav");
  const toc = page.locator(".page-toc");
  await expect(page.locator("body")).not.toHaveAttribute("data-controls-stuck");
  await page.evaluate(() => scrollTo(0, 250));
  await expect(page.locator("header > .brand")).not.toBeInViewport();
  await expect.poll(async () => (await sidebar.boundingBox())!.y).toBe(0);
  expect((await toc.boundingBox())!.y).toBe(0);
  await expect(page.locator("body")).toHaveAttribute("data-controls-stuck");
  await expect(sidebar).not.toHaveCSS("box-shadow", "none");
  await expect(toc).not.toHaveCSS("box-shadow", "none");
  await capture(page, info, "phone-documentation-controls-scrolled", true, false);
  await toc.locator("summary").tap();
  await toc.getByRole("link", { name: "Python", exact: true }).tap();
  await expect(page.getByRole("heading", { name: "Python", exact: true })).toBeInViewport();
  await sidebar.locator(".nav-disclosure > summary").tap();
  await expect(page.getByRole("dialog", { name: "Documentation menu" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.evaluate(() => scrollTo(0, 0));
  await expect(page.locator("body")).not.toHaveAttribute("data-controls-stuck");
  await expect(page.locator("header > .brand")).toBeInViewport();
});

test("phone documentation menu overlays the page beside the page TOC", async ({ page }, info) => {
  test.skip(info.project.name !== "mobile", "The documentation drawer is shown on phones.");
  await page.goto("/guides/comparing-predictions.html");
  const toggle = page.locator(".nav-disclosure > summary");
  const toc = page.locator(".toc-disclosure > summary");
  await expect(toggle).toHaveText("Menu");
  const menuBox = (await toggle.boundingBox())!;
  const tocBox = (await toc.boundingBox())!;
  expect(menuBox.y + menuBox.height / 2).toBeCloseTo(tocBox.y + tocBox.height / 2, 0);
  expect(tocBox.x).toBeGreaterThan(menuBox.x + menuBox.width);
  expect(tocBox.x + tocBox.width).toBeCloseTo(page.viewportSize()!.width - 16, 0);
  const main = page.getByRole("main");
  const before = await main.boundingBox();
  await capture(page, info, "phone-documentation-controls");
  await toggle.tap();
  const drawer = page.getByRole("dialog", { name: "Documentation menu" });
  await expect(drawer).toBeVisible();
  await expect(drawer).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await expect.poll(async () => (await drawer.boundingBox())!.x).toBe(0);
  expect(await main.boundingBox()).toEqual(before);
  await expect(page.locator("body")).toHaveCSS("overflow", "hidden");
  await capture(page, info, "phone-documentation-drawer", true, false);
  await page.keyboard.press("Escape");
  await expect(drawer).toBeHidden();
  await expect(toggle).toBeFocused();
  await toggle.tap();
  await page.mouse.click(page.viewportSize()!.width - 8, 200);
  await expect(drawer).toBeHidden();
  await toggle.tap();
  await drawer.getByRole("group", { name: "Guide", exact: true }).getByRole("link", { name: "Overview", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
  await expect(drawer).toBeHidden();
});

test("phone menu contains sections and repository links and dismisses", async ({ page }, info) => {
  test.skip(info.project.name !== "mobile", "The hamburger menu is shown on phones.");
  await page.goto("/");
  const menu = page.locator(".mobile-menu");
  const summary = menu.locator("summary");
  await expect(summary).toHaveAccessibleName("Navigation menu");
  await expect(page.locator(".mobile-sections")).toBeHidden();
  await expect(page.locator(".header-actions > .repository-link")).toBeHidden();
  await summary.tap();
  await expect(menu.getByRole("link")).toHaveCount(7);
  await expect(menu.locator(".repository-link")).toBeVisible();
  await capture(page, info, "phone-menu-open");
  await page.keyboard.press("Escape");
  await expect(page.locator(".mobile-sections")).toBeHidden();
  await expect(summary).toBeFocused();
  await summary.tap();
  await page.getByRole("button", { name: "Search documentation" }).tap();
  await expect(page.locator(".mobile-sections")).toBeHidden();
  await page.keyboard.press("Escape");
  await summary.tap();
  await menu.getByRole("link", { name: "Python", exact: true }).tap();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for Python");
  await expect(page.locator(".mobile-sections")).toBeHidden();
});

test("phone search opens a horizontally centered dialog", async ({ page }, info) => {
  test.skip(info.project.name !== "mobile", "This test exercises touch interactions.");
  await page.goto("/");
  const search = page.getByRole("searchbox");
  const trigger = page.getByRole("button", { name: "Search documentation" });
  const dialog = page.getByRole("dialog", { name: "Search documentation" });
  await expect(trigger).toHaveCSS("width", "44px");
  await trigger.tap();
  await expect(search).toBeFocused();
  await search.fill("mean_squared_error");
  await expect(dialog.getByRole("link").first()).toBeVisible();
  const bounds = (await dialog.boundingBox())!;
  const viewport = page.viewportSize()!;
  expect(bounds.x + bounds.width / 2).toBeCloseTo(viewport.width / 2, 0);
  await capture(page, info, "phone-search-expanded", true, false);
  await page.touchscreen.tap(2, 2);
  await expect(dialog).toBeHidden();
  await expect(trigger).toBeFocused();
});

test("search input stays in place as results change", async ({ page }) => {
  await page.goto("/");
  const dialog = page.getByRole("dialog", { name: "Search documentation" });
  const search = dialog.getByRole("searchbox");
  const status = dialog.getByRole("status");
  await searchFor(page, "");
  const initialTop = (await search.boundingBox())!.y;

  await search.fill("mean_squared_error");
  await expect(dialog.getByRole("link", { name: "tinystats.mean_squared_error", exact: true })).toBeVisible();
  expect((await search.boundingBox())!.y).toBe(initialTop);

  await search.fill("no-search-matches-expected");
  await expect(status).toHaveText("No results found.");
  expect((await search.boundingBox())!.y).toBe(initialTop);

  await search.clear();
  await expect(status).toBeEmpty();
  expect((await search.boundingBox())!.y).toBe(initialTop);
});

test("search groups matching sections and links to their anchors", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "errors");
  const group = page.locator("#search-results > li").filter({ hasText: "Choosing a metric" })
    .filter({ has: page.getByRole("link", { name: "Check systematic bias", exact: true }) });
  await expect(group).toHaveCount(1);
  await expect(group.locator("mark").first()).toContainText(/errors/i);
  await expect(group.getByRole("link", { name: "Measure typical error" })).toBeVisible();
  await capture(page, info, "search-section-results", true, false);
  await group.getByRole("link", { name: "Check systematic bias", exact: true }).click();
  await expect(page).toHaveURL(/#check-systematic-bias$/);
  await expect(page.getByRole("dialog", { name: "Search documentation" })).toBeHidden();
});

test("search shares equally ranked results across guides and exposes page context", async ({ page }) => {
  const guide = (path: string, title: string, count: number) => ({
    path,
    title,
    text: "Recovery steps",
    sections: Array.from({ length: count }, (_, index) => ({
      path: `${path}#recovery-${index}`,
      headings: ["Recovery"],
      text: "Recovery steps",
    })),
  });
  await page.route("**/assets/search.json", route => route.fulfill({
    json: [guide("linux.html", "Linux guide", 12), guide("macos.html", "macOS guide", 1)],
  }));
  await page.goto("/");
  await searchFor(page, "recovery");
  const groups = page.locator("#search-results > li");
  await expect(groups).toHaveCount(2);
  const links = groups.getByRole("link", { name: "Recovery", exact: true });
  await expect(links).toHaveCount(7);

  await page.keyboard.press("ArrowDown");
  await expect(links.first()).toBeFocused();
  await expect(links.first()).toHaveAccessibleDescription("Linux guide");
  await links.nth(5).focus();
  await page.keyboard.press("ArrowDown");
  const macos = links.last();
  await expect(macos).toBeFocused();
  await expect(macos).toHaveAccessibleDescription("macOS guide");
});

test("search retries a failed index request and caches the successful response", async ({ page, browserErrors }) => {
  let requests = 0;
  await page.route("**/assets/search.json", async route => {
    requests++;
    if (requests === 1) await route.fulfill({ status: 503 });
    else await route.continue();
  });
  await page.goto("/");
  const trigger = page.getByRole("button", { name: "Search documentation" });
  expect(requests).toBe(0);
  await searchFor(page, "choosing a metric");
  const dialog = page.getByRole("dialog", { name: "Search documentation" });
  await expect(dialog.getByRole("status")).toHaveText("Search could not load.");
  const expectedError = browserErrors.findIndex(error => error.includes("/assets/search.json") && error.includes("503"));
  if (expectedError !== -1) browserErrors.splice(expectedError, 1);
  await dialog.getByRole("button", { name: "Retry" }).click();
  await expect(dialog.getByRole("link", { name: "Choosing a metric", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await trigger.click();
  await expect(dialog.getByRole("searchbox")).toHaveValue("");
  await expect(dialog.getByRole("link")).toHaveCount(0);
  expect(requests).toBe(2);
});

test("search finds all four APIs and follows a result", async ({ page }) => {
  await page.goto("/");
  const trigger = page.getByRole("button", { name: "Search documentation" });
  await expect(trigger).toHaveCSS("width", "44px");
  await expect(trigger).toHaveCSS("height", "44px");
  await expect(trigger).toHaveText("");
  await searchFor(page, "mean_squared_error");
  const results = page.locator("#search-results");
  const python = results.getByRole("link", { name: "tinystats.mean_squared_error", exact: true });
  await expect(python).toBeVisible();
  await expect(python.locator("code")).toHaveText("tinystats.mean_squared_error");
  await expect(results.getByRole("link", { name: "mean_squared_error", exact: true })).toBeVisible();
  await expect(results.getByRole("link", { name: "TinyStats.mean_squared_error", exact: true })).toBeVisible();
  await expect(results.getByRole("link", { name: "tinystats::mean_squared_error", exact: true })).toBeVisible();
  await python.click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
});

test("Python overloads have one searchable page with every signature", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "fetch_data");
  const result = page.locator("#search-results").getByRole("link", {
    name: "tinystats.fetch_data", exact: true,
  });
  await expect(result).toHaveCount(1);
  await result.click();
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("tinystats.fetch_data");
  await expect(main).toContainText("Retrieve one dataset, optionally returning its metadata.");
  const signatures = main.locator('[id^="overload-"]');
  await expect(signatures).toHaveCount(3);
  await expect(signatures.nth(0)).toContainText("Literal[False]");
  await expect(signatures.nth(1)).toContainText("Literal[True]");
  await expect(signatures.nth(2)).toContainText("return_info: bool");
  await openNavigation(page, info);
  const reference = page.getByRole("group", { name: "API reference", exact: true });
  await expect(reference.getByRole("link", { name: "fetch_data", exact: true })).toHaveCount(1);
  await fitsViewport(page);
  await capture(page, info, "python-overloads");
  const destination = page.url();
  await closeNavigation(page, info);
  await searchFor(page, "tinystats._api.fetch_data");
  const canonicalResult = page.locator("#search-results").getByRole("link", {
    name: "tinystats.fetch_data", exact: true,
  });
  await expect(canonicalResult).toHaveCount(1);
  await canonicalResult.click();
  await expect(page).toHaveURL(destination);
  await capture(page, info, "python-public-reexport-search");
});

test("Python classes retain overloaded methods on their class page", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "Reader.read");
  const result = page.locator("#search-results").getByRole("link", {
    name: "tinystats.Reader", exact: true,
  });
  await expect(result).toHaveCount(1);
  await expect(page.locator("#search-results").getByRole("link", {
    name: "tinystats.Reader.read", exact: true,
  })).toHaveCount(0);
  await result.click();
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("tinystats.Reader");
  await expect(main.getByRole("heading", { level: 2, name: "read", exact: true })).toHaveAttribute("id", "read");
  await expect(main.locator('[id^="overload-"]')).toHaveCount(2);
  await expect(main).toContainText("read(value: str) -> str");
  await expect(main).toContainText("read(value: bytes) -> bytes");
  await expect(main).toContainText("Return the artifact in its original representation.");
  await openNavigation(page, info);
  const reference = page.getByRole("group", { name: "API reference", exact: true });
  await expect(reference.getByRole("link", { name: "Reader", exact: true })).toHaveCount(1);
  await expect(reference.getByRole("link", { name: "read", exact: true })).toHaveCount(0);
  await fitsViewport(page);
  await capture(page, info, "python-class");
});

test("Rust type pages group fields and methods with searchable anchors", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "tinystats::Score");
  await page.locator("#search-results").getByRole("link", {
    name: "tinystats::Score", exact: true,
  }).click();
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("tinystats::Score");
  await expect(main.locator("#field-value")).toContainText("Computed metric value.");
  await expect(main.locator("#field-observations")).toContainText("Number of observations.");
  await expect(main.getByRole("heading", { name: "mse", exact: true })).toHaveCount(1);
  await expect(main).toContainText("pub fn mse(observed: &[f64], predicted: &[f64]) -> Self");
  await expect(main).toContainText("impl<T> Any for T");
  await expect(main).not.toContainText("$crate::");
  const pageUrl = new URL(page.url());
  await fitsViewport(page);
  await capture(page, info, "rust-type");
  await searchFor(page, "tinystats::Score::mse");
  await page.locator("#search-results").getByRole("link", {
    name: "tinystats::Score::mse", exact: true,
  }).click();
  const methodUrl = new URL(page.url());
  expect(methodUrl.pathname).toBe(pageUrl.pathname);
  expect(methodUrl.hash).toMatch(/^#method-mse-/);
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("tinystats::Score");
});

test("R package overview exposes metadata and supporting documentation", async ({ page }, info) => {
  await page.goto("/packages/r/");
  const main = page.getByRole("main");
  const metadata = page.getByRole("complementary", { name: "Package information", exact: true });
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for R");
  await expect(main.getByRole("heading", { name: "Compare predictions", exact: true })).toBeVisible();
  await expect(metadata).toContainText("tinystats");
  await expect(metadata).toContainText("0.1.0");
  await expect(metadata).toContainText("MIT + file LICENSE");
  await expect(metadata.getByRole("link", { name: "Report an issue" })).toHaveAttribute("href", "https://github.com/jolars/diplodocus/issues");
  const license = metadata.getByRole("link", { name: "MIT + file LICENSE", exact: true });
  expect(await license.evaluate((link: HTMLAnchorElement) => link.pathname)).toBe("/packages/r/license.html");
  await expect(main.getByRole("img")).toBeVisible();
  await expect.poll(() => main.getByRole("img").evaluate((element: HTMLImageElement) => element.naturalWidth)).toBeGreaterThan(0);
  const body = await page.locator(".package-overview-body").boundingBox();
  const panel = await metadata.boundingBox();
  expect(panel!.y + panel!.height).toBeLessThanOrEqual(body!.y);
  expect(panel!.x).toBeCloseTo(body!.x, 1);
  expect(panel!.width).toBeCloseTo(body!.width, 1);
  await fitsViewport(page);
  await capture(page, info, "r-package-overview");
  await license.click();
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("License");
  await expect(main).toContainText("Permission is hereby granted");
  await page.goto("/packages/r/");

  for (const [title, expected, filename] of [
    ["News", "tinystats 0.1.0", "news"],
    ["Authors and citation", "Tiny Stats: Prediction Metrics for R", "authors"],
    ["License", "Permission is hereby granted", "license"],
    ["Community", "Contributing to Tiny Stats", "community"],
  ]) {
    await metadata.getByRole("link", { name: title, exact: true }).click();
    await expect(main.getByRole("heading", { level: 1 })).toHaveText(title);
    await expect(main).toContainText(expected);
    await fitsViewport(page);
    await capture(page, info, `r-package-${filename}`);
    await page.goto("/packages/r/");
  }
  await metadata.getByRole("link", { name: "Authors and citation" }).click();
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("Authors and citation");
  await expect(main.locator("pre code")).toContainText("@Manual");
  const toc = page.getByRole("navigation", { name: "On this page" });
  if (info.project.name === "mobile") await toc.getByText("On this page", { exact: true }).click();
  await toc.getByRole("link", { name: "Citation", exact: true }).click();
  await expect(page).toHaveURL(/#citation$/);
});

for (const [language, published, content] of [
  ["python", "tinystats", "from tinystats import mean_squared_error"],
  ["r", "tinystats", "library(tinystats)"],
  ["julia", "TinyStats", "using TinyStats"],
  ["rust", "tinystats", "tinystats::mean_squared_error"],
]) {
  test(`${language} package landing page has a compact centered summary`, async ({ page }, info) => {
    const widths = info.project.name === "desktop" ? [1000, 1280, 1920] : [320, 390, 760];
    for (const width of widths) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto(`/packages/${language}/`);
      const main = page.getByRole("main");
      const metadata = main.getByRole("complementary", { name: "Package information", exact: true });
      await expect(main.getByRole("heading", { level: 1 })).toHaveCount(1);
      await expect(metadata).toContainText(published);
      await expect(metadata).toContainText("0.1.0");
      await expect(metadata.getByRole("link", { name: "Source repository", exact: true })).toBeVisible();
      for (const link of await metadata.locator("li a").all()) {
        await expect(link.locator("svg[aria-hidden=true][focusable=false]")).toHaveCount(1);
      }
      await expect(main.locator(".package-overview-body")).toContainText(content);
      const body = (await main.locator(".package-overview-body").boundingBox())!;
      const panel = (await metadata.boundingBox())!;
      const article = (await main.boundingBox())!;
      expect(panel.y + panel.height).toBeLessThanOrEqual(body.y);
      expect(panel.x).toBeCloseTo(body.x, 1);
      expect(panel.width).toBeCloseTo(body.width, 1);
      expect(panel.x + panel.width / 2).toBeCloseTo(article.x + article.width / 2, 1);
      expect(article.width).toBeLessThanOrEqual(832);
      if (width >= 1100) {
        const columnCenter = await main.evaluate(element => {
          const parent = element.parentElement!;
          const width = Number.parseFloat(getComputedStyle(parent).gridTemplateColumns);
          return parent.getBoundingClientRect().x + width / 2;
        });
        expect(article.x + article.width / 2).toBeCloseTo(columnCenter, 1);
        expect(panel.height).toBeLessThan(300);
      }
      await fitsViewport(page);
      if (width === 1280 || width === 390) await capture(page, info, `${language}-package-overview`);
      if (width === 1920) await capture(page, info, `${language}-package-overview-wide`);
    }
  });
}

test("R package overview is searchable by DESCRIPTION content", async ({ page }) => {
  await page.goto("/");
  await searchFor(page, "Small Statistics Example");
  await page.locator("#search-results").getByRole("link", { name: "Tiny Stats for R", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for R");
});

test("internal R helpers and grid hooks remain addressable but undiscoverable", async ({ page }, info) => {
  await page.goto("/packages/r/");
  await openNavigation(page, info);
  const navigation = page.getByRole("navigation", { name: "Documentation" });
  const search = await (await page.request.get("/assets/search.json")).json();
  await closeNavigation(page, info);
  for (const name of ["setup_gpar", "makeContent.EulerGlyphs"]) {
    await expect(navigation.getByRole("link", { name, exact: true })).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("link", { name, exact: true })).toHaveCount(0);
    expect(search.some((entry: { title: string }) => entry.title === name)).toBe(false);
    await searchFor(page, name);
    await expect(page.locator("#search-results").getByRole("link")).toHaveCount(0);
  }
  await page.goto("/packages/r/reference/setup_gpar.html");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Internal helper");
  await expect(page.getByRole("main")).toContainText("Prepare parameters.");
  await fitsViewport(page);
  await capture(page, info, "r-internal-helper");
});

for (const [name, format, source] of [
  ["fruits", "100 observations of 5 variables", undefined],
  ["organisms", "7 observations", "VennMaster/blob/master/data_examples/deploy/example1.list"],
  ["pain", "pain distribution in rows", "Westergren H, Larsson J, Freeman M"],
  ["plants", "33,721 plants", "National Plant Data Center"],
]) {
  test(`R dataset ${name} appears in search and retains its documentation`, async ({ page }, info) => {
    await page.goto("/packages/r/");
    await searchFor(page, name!);
    await page.locator("#search-results").getByRole("link", { name: `${name}`, exact: true }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText({ fruits: "Fruits", organisms: "Organisms", pain: "Pain distribution data", plants: "Plants" }[name!]);
    const main = page.getByRole("main");
    await expect(main.getByRole("heading", { name: "Usage", exact: true })).toBeVisible();
    await expect(main.getByRole("heading", { name: "Format", exact: true })).toBeVisible();
    await expect(main).toContainText(format!);
    await expect(main).not.toContainText(`${name}()`);
    await expect(main.locator("pre code")).toHaveText([name!]);
    if (source) {
      await expect(main.getByRole("heading", { name: "Source", exact: true })).toBeVisible();
      await expect(main).toContainText(source);
    }
    if (name === "fruits") {
      for (const field of ["banana", "apple", "orange", "sex", "age"]) {
        await expect(main).toContainText(field);
      }
    }
    await fitsViewport(page);
    await capture(page, info, `r-dataset-${name}`);
  });
}

async function openNavigation(page: Page, info: TestInfo) {
  if (info.project.name === "mobile") {
    const menu = page.locator(".mobile-menu");
    if (await menu.evaluate((element: HTMLDetailsElement) => element.open)) {
      await menu.locator("summary").click();
    }
    const disclosure = page.locator(".nav-disclosure");
    if (!await disclosure.evaluate((element: HTMLDetailsElement) => element.open)) {
      await disclosure.locator(":scope > summary").click();
    }
  }
}

async function closeNavigation(page: Page, info: TestInfo) {
  if (info.project.name !== "mobile") return;
  const drawer = page.getByRole("dialog", { name: "Documentation menu" });
  if (await drawer.isVisible()) await drawer.getByRole("button", { name: "Close menu" }).click();
}

async function openSections(page: Page, info: TestInfo) {
  const mobile = info.project.name === "mobile";
  if (mobile) await closeNavigation(page, info);
  const menu = page.locator(mobile ? ".mobile-menu" : ".api-menu");
  if (await menu.count() && !await menu.evaluate((element: HTMLDetailsElement) => element.open)) {
    await menu.locator(":scope > summary").click();
  }
}

function sections(page: Page, info: TestInfo) {
  return page.locator(info.project.name === "mobile" ? ".mobile-sections" : ".desktop-sections");
}

test("global sections select a contextual sidebar", async ({ page }, info) => {
  await page.goto("/overview.html");
  const navigation = page.getByRole("navigation", { name: "Documentation" });
  const global = sections(page, info);
  await openSections(page, info);
  if (info.project.name === "mobile") {
    await expect(navigation.locator(".nav-disclosure > summary")).toBeVisible();
    await expect(global).toBeVisible();
  }
  await openNavigation(page, info);
  await expect(global.locator("a")).toHaveText(["Guide", "Python", "R", "Julia", "Rust", "C++"]);
  await expect(global.locator('[aria-current="true"]')).toHaveText("Guide");
  await expect(navigation.getByRole("group", { name: "Guide", exact: true }).getByRole("link", { name: "Overview", exact: true })).toBeVisible();
  await expect(navigation.getByRole("group", { name: "Guides", exact: true }).getByRole("link", { name: "Comparing predictions" })).toBeVisible();
  await expect(navigation.getByRole("group", { name: "API reference" })).toHaveCount(0);

  await openSections(page, info);
  await global.getByRole("link", { name: "Python", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for Python");
  await openNavigation(page, info);
  await expect(global.locator('[aria-current="true"]')).toHaveText("Python");
  await expect(navigation.getByRole("group", { name: "Getting started" })).toHaveCount(0);
  await expect(navigation.getByRole("link", { name: "Comparing predictions" })).toHaveCount(0);
  await expect(navigation.getByRole("link", { name: "Evaluating models in Python" })).toBeVisible();
  const api = navigation.getByRole("group", { name: "API reference" });
  await expect(api.getByRole("link", { name: "mean_squared_error", exact: true })).not.toBeVisible();
  await api.getByText("tinystats", { exact: true }).click();
  await api.getByRole("link", { name: "mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
  await openNavigation(page, info);
  await expect(global.locator('[aria-current="true"]')).toHaveText("Python");
  await expect(navigation.locator('[aria-current="page"]')).toHaveText("mean_squared_error");
  await expect(navigation.locator('[aria-current="page"]')).toBeVisible();
  const functionCode = navigation.locator('[aria-current="page"] code');
  const proseFont = await navigation.getByRole("link", { name: "Evaluating models in Python" }).evaluate(element => getComputedStyle(element).fontFamily);
  expect(await functionCode.evaluate(element => getComputedStyle(element).fontFamily)).not.toBe(proseFont);
  await capture(page, info, "navigation");

  await openSections(page, info);
  await global.getByRole("link", { name: "R", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats for R");
  await openNavigation(page, info);
  await expect(global.locator('[aria-current="true"]')).toHaveText("R");
  await expect(api.getByRole("link", { name: "mean_squared_error", exact: true })).toBeVisible();
  await expect(navigation.getByRole("link", { name: "Evaluating models in Python" })).toHaveCount(0);
  await expect(navigation.getByRole("group", { name: "Guides", exact: true })).toHaveCount(0);
  await openSections(page, info);
  await global.getByRole("link", { name: "Guide", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
  await openNavigation(page, info);
  await expect(global.locator('[aria-current="true"]')).toHaveText("Guide");
  await expect(navigation.getByRole("link", { name: "Comparing predictions" })).toBeVisible();
});

test("equivalent APIs link in both directions", async ({ page }, info) => {
  await page.goto("/guides/comparing-predictions.html");
  await page.getByRole("main").getByRole("link", { name: "pystats::tinystats.mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
  await expect(page.getByRole("heading", { level: 1 }).locator("code")).toHaveText("tinystats.mean_squared_error");
  await fitsViewport(page);
  const parameters = page.locator("#parameters + dl");
  await expect(parameters.locator(":scope > dt")).toHaveText(["actual : list of float", "predicted : list of float"]);
  await expect(parameters.locator(":scope > dd")).toHaveCount(2);
  await expect(page.locator("#returns + dl > dt")).toHaveText("float");
  await expect(page.locator("#raises + dl > dt")).toHaveText("ValueError");
  await capture(page, info, "python-api");
  const sameApi = page.locator("section").filter({ has: page.getByRole("heading", { name: "Same API in", exact: true }) });
  await expect(sameApi.getByRole("link")).toHaveCount(3);
  await expect(sameApi.locator("code")).toHaveText(["TinyStats.mean_squared_error", "mean_squared_error", "tinystats::mean_squared_error"]);
  await sameApi.getByRole("link", { name: "Tiny Stats for Rust: tinystats::mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats::mean_squared_error");
  await expect(page.locator("main pre.syntax-code").first()).toContainText("pub fn mean_squared_error");
  await fitsViewport(page);
  await capture(page, info, "rust-api");
  await sameApi.getByRole("link", { name: "Tiny Stats for Python: tinystats.mean_squared_error", exact: true }).click();
  await sameApi.getByRole("link", { name: "Tiny Stats for R: mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Mean squared error", exact: true })).toBeVisible();
  await fitsViewport(page);
  await expect(page.getByRole("main")).toContainText("[1] 0.5");
  const figure = page.getByRole("main").getByRole("img", { name: "Example figure", exact: true });
  await expect(figure).toBeVisible();
  await expect(figure).toHaveJSProperty("complete", true);
  expect(await figure.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
  await expect(figure).toHaveAttribute("src", /assets\/[a-f0-9]{64}\.png$/);
  await expect(page.locator("#arguments + dl > dt")).toHaveText(["actual", "predicted"]);
  await expect(page.locator("#arguments + dl > dd")).toHaveCount(2);
  await capture(page, info, "r-api");
  await page.getByRole("link", { name: "Tiny Stats for Python: tinystats.mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
});

test("search and result navigation work with the keyboard", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Skip to content" })).toBeFocused();
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("searchbox")).toBeFocused();
  await page.keyboard.type("mean_squared_error");
  const result = page.locator("#search-results").getByRole("link").first();
  await expect(result).toBeVisible();
  const destination = await result.getAttribute("href");
  await page.keyboard.press("ArrowDown");
  await expect(result).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(destination!);
});

test("shared guides, API trees, and page headings support a round trip", async ({ page }, info) => {
  await page.goto("/guides/choosing-a-metric.html");
  const navigation = page.getByRole("navigation", { name: "Documentation" });
  await openNavigation(page, info);
  await expect(navigation.getByRole("group", { name: "Getting started" })).toBeVisible();
  const guideLinks = await navigation.getByRole("group", { name: "Guides", exact: true }).getByRole("link").allTextContents();
  await closeNavigation(page, info);
  await page.getByRole("main").getByRole("link", { name: "pystats::tinystats.mean_absolute_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_absolute_error");
  await openNavigation(page, info);
  await expect(sections(page, info).locator('[aria-current="true"]')).toHaveText("Python");
  await expect(navigation.getByRole("link", { name: "Choosing a metric" })).toHaveCount(0);
  const active = navigation.locator('[aria-current="page"]');
  await expect(active).toHaveText("mean_absolute_error");
  await expect(active).toBeVisible();
  await closeNavigation(page, info);
  const toc = page.getByRole("navigation", { name: "On this page" });
  if (info.project.name === "mobile") await toc.getByText("On this page", { exact: true }).click();
  await toc.getByRole("link", { name: "Parameters", exact: true }).click();
  await expect(page).toHaveURL(/#parameters$/);
  await expect(page.getByRole("main").getByRole("heading", { name: "Parameters", exact: true })).toBeInViewport();
  await openNavigation(page, info);
  await openSections(page, info);
  await sections(page, info).getByRole("link", { name: "Guide", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Tiny Stats");
  await openNavigation(page, info);
  await expect(navigation.getByRole("group", { name: "Guides", exact: true }).getByRole("link")).toHaveText(guideLinks);
  await navigation.getByRole("group", { name: "Guides", exact: true }).getByRole("link", { name: "Choosing a metric" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Choosing a metric");
});

test("page TOC stays close to content when the window narrows", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "This checks resizing through the desktop breakpoints.");
  const textLeft = (selector: string) => page.locator(selector).evaluate(element => {
    const range = document.createRange();
    range.selectNodeContents(element);
    return range.getBoundingClientRect().left;
  });
  await page.setViewportSize({ width: 1280, height: 1400 });
  await page.goto("/getting-started/installation.html");
  for (const width of [1280, 1100]) {
    await page.setViewportSize({ width, height: 1400 });
    await expect(page.locator(".toc-disclosure")).toHaveJSProperty("open", true);
    await expect(page.getByRole("navigation", { name: "On this page" })).toBeVisible();
    await expect(page.locator(".toc-back-to-top")).toBeHidden();
    await capture(page, info, `sidebar-page-toc-${width}`, true, false);
  }
  for (const width of [1099, 1000, 761, 760]) {
    await page.setViewportSize({ width, height: 1400 });
    await expect(page.locator(".toc-disclosure")).toHaveJSProperty("open", false);
    // Measure both positions together while responsive disclosure changes settle.
    await expect.poll(() => page.evaluate(() => {
      const summary = document.querySelector(".page-toc summary")!.getBoundingClientRect();
      const first = document.querySelector("main .breadcrumbs, main h1")!.getBoundingClientRect();
      const gap = first.top - summary.bottom;
      return gap >= 0 && gap <= 40;
    }), { message: `TOC-to-content spacing at ${width}px` }).toBe(true);
    if (width > 760) {
      const title = (await page.getByRole("heading", { level: 1 }).boundingBox())!;
      expect(await textLeft(".page-toc summary"), `TOC-to-title alignment at ${width}px`).toBeCloseTo(title.x, 1);
    }
    await fitsViewport(page);
  }
  await page.setViewportSize({ width: 761, height: 1000 });
  await capture(page, info, "narrow-desktop-navigation");
  await page.setViewportSize({ width: 1000, height: 1000 });
  await capture(page, info, "medium-page-toc");

  const withToc = (await page.getByRole("heading", { level: 1 }).boundingBox())!;
  await page.goto("/getting-started/");
  const title = await page.getByRole("heading", { level: 1 }).boundingBox();
  expect(title!.y).toBeCloseTo(withToc.y, 1);
  await expect(page.getByRole("link", { name: "Back to top", exact: true })).toBeVisible();
  expect(await textLeft(".back-to-top")).toBeCloseTo(title!.x, 1);
  await capture(page, info, "medium-without-toc");
});

test("page titles stay aligned across guides, package overviews, and APIs", async ({ page }, info) => {
  await page.goto("/overview.html");
  const apis = await page.locator("main a").evaluateAll(elements => elements
    .filter(element => /mean_squared_error/.test(element.textContent!))
    .map(element => (element as HTMLAnchorElement).pathname));
  expect(apis).toHaveLength(4);
  const destinations = [
    ["/getting-started/", "short-guide"],
    ["/guides/comparing-predictions.html", "guide"],
    ["/packages/python/", "python-package"],
    ["/packages/r/", "r-package"],
    ["/packages/julia/", "julia-package"],
    ["/packages/rust/", "rust-package"],
    ["/packages/python/guides/evaluating-models.html", "package-guide"],
    ...apis.map((path, index) => [path, `api-${index}`]),
    ["/overview.html", "overview"],
  ];
  const widths = info.project.name === "desktop" ? [1280, 1000, 761] : [760, 390, 320];
  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/overview.html");
    await expect(page.locator(".nav-disclosure")).toHaveAttribute("data-ready");
    const baseline = (await page.getByRole("heading", { level: 1 }).boundingBox())!;
    for (const [path, name] of destinations) {
      const destination = new URL(path, page.url()).href;
      await followFixtureLink(page, destination);
      await expect(page).toHaveURL(destination);
      const heading = page.getByRole("heading", { level: 1 });
      await expect(heading).toHaveCount(1);
      await expect(heading).toBeVisible();
      const title = (await heading.boundingBox())!;
      const trail = await page.evaluate(() => document.querySelector("main .breadcrumbs ol")?.getBoundingClientRect().toJSON());
      if (trail) {
        expect(trail.y, `Breadcrumb position at ${width}px on ${path}`).toBeCloseTo(baseline.y, 1);
      }
      const offset = trail ? trail.height + 12 : 0;
      expect(title.y, `Title position at ${width}px on ${path}`).toBeCloseTo(baseline.y + offset, 1);
      await fitsViewport(page);
      if (width === 1000 || width === 390) {
        await capture(page, info, `title-alignment-${name}`, true, false);
      }
    }
  }
});

test("compact page TOC overlays content and dismisses after use", async ({ page }, info) => {
  const widths = info.project.name === "desktop" ? [1099, 1000, 761] : [760, 390, 320];
  for (const width of widths) {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/guides/comparing-predictions.html");
    const toc = page.locator(".toc-disclosure");
    const summary = toc.locator(":scope > summary");
    const list = toc.locator(":scope > ul");
    const firstLink = list.getByRole("link", { name: "Python", exact: true });
    await expect(toc).toHaveJSProperty("open", false);
    const before = (await page.getByRole("main").boundingBox())!;
    const scroll = await page.evaluate(() => scrollY);
    await summary.click();
    await expect(list).toBeVisible();
    await expect(list.getByRole("link").first()).toHaveText("Back to top");
    await expect(list.getByRole("link", { name: "Back to top", exact: true })).toBeVisible();
    const after = (await page.getByRole("main").boundingBox())!;
    expect(after.y).toBeCloseTo(before.y, 1);
    expect(await page.evaluate(() => scrollY)).toBe(scroll);
    const panel = (await list.boundingBox())!;
    expect(panel.x).toBeGreaterThanOrEqual(0);
    expect(panel.x + panel.width).toBeLessThanOrEqual(width);
    await fitsViewport(page);
    await capture(page, info, `page-toc-popup-${width}`, true, false);

    await firstLink.focus();
    await page.keyboard.press("Escape");
    await expect(toc).toHaveJSProperty("open", false);
    await expect(summary).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(list).toBeVisible();
    await page.getByRole("button", { name: "Search documentation" }).click();
    await expect(toc).toHaveJSProperty("open", false);
    await page.keyboard.press("Escape");

    await summary.click();
    await firstLink.click();
    await expect(page).toHaveURL(/#python$/);
    await expect(toc).toHaveJSProperty("open", false);
    const heading = page.getByRole("heading", { name: "Python", exact: true });
    await expect(heading).toBeInViewport();
    await expect(heading).toBeFocused();
    await summary.click();
    await list.getByRole("link", { name: "Back to top", exact: true }).click();
    await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
    await expect(page).toHaveURL(/comparing-predictions\.html$/);
    await expect(toc).toHaveJSProperty("open", false);
  }
});

test("Julia types group fields and constructors on one page", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "TinyStats.Sample.values");
  const results = page.locator("#search-results");
  await expect(results.getByRole("link", {
    name: "TinyStats.Sample.values", exact: true,
  })).toHaveCount(0);
  await results.getByRole("link", {
    name: "TinyStats.Sample", exact: true,
  }).click();
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("TinyStats.Sample");
  await expect(main.getByRole("heading", { level: 2 })).toHaveText(["Fields", "Methods"]);
  await expect(main.locator('section[id^="field-"] h3')).toHaveText([
    "values::Vector{Float64}", "weight::Float64", "label",
  ]);
  await expect(main.locator("#field-values")).toContainText("The observations in this sample.");
  await expect(main.locator('section[id^="method-"]')).toHaveCount(1);
  await fitsViewport(page);
  await capture(page, info, "julia-type");
  await main.getByRole("link", { name: "stored values", exact: true }).click();
  await expect(page).toHaveURL(/#field-values$/);
  await expect(main.locator("#field-values")).toBeInViewport();
  await openNavigation(page, info);
  const reference = page.getByRole("group", { name: "API reference", exact: true });
  await expect(reference.getByRole("link", { name: "Sample", exact: true })).toHaveCount(1);
  await expect(reference.getByRole("link", { name: "values", exact: true })).toHaveCount(0);
});

test("Julia functions include methods on one page", async ({ page }, info) => {
  await page.goto("/guides/comparing-predictions.html");
  await page.getByRole("main").getByRole("link", { name: "juliastats::TinyStats.mean_squared_error", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("TinyStats.mean_squared_error");
  await expect(page.getByRole("heading", { name: "Methods", exact: true })).toBeVisible();
  await expect(page.getByRole("main").getByText("Calculate the mean squared difference", { exact: false })).toBeVisible();
  await fitsViewport(page);
  await capture(page, info, "julia-family");
  await page.getByRole("main").getByRole("link", { name: "vector method", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("TinyStats.mean_squared_error");
  await expect(page).toHaveURL(/#method-/);
  const method = page.getByRole("main").locator('section[id^="method-"]').first();
  await expect(method).toBeInViewport();
  await expect(method.getByRole("heading", { level: 3 })).toHaveText("mean_squared_error(observed::AbstractVector, predicted::AbstractVector)");
  await expect(method).toContainText("Calculate mean squared error for numeric vectors.");
  await expect(page.getByRole("navigation", { name: "Documentation" }).locator('[aria-current="page"]')).toHaveText("mean_squared_error");
  await fitsViewport(page);
  await capture(page, info, "julia-method");
});


test.describe("navigation without JavaScript", () => {
  test.use({ javaScriptEnabled: false });

  test("section links and API trees remain usable", async ({ page }, info) => {
    await page.goto("/");
    await page.getByRole("link", { name: "Get started", exact: true }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Quick start");
    await page.locator(".brand").click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(homeHeading);
    await openSections(page, info);
    await sections(page, info).getByRole("link", { name: "Python", exact: true }).click();
    const navigation = page.getByRole("navigation", { name: "Documentation" });
    await navigation.getByText("tinystats", { exact: true }).click();
    await navigation.getByRole("link", { name: "mean_squared_error", exact: true }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
    await expect(navigation.locator('[aria-current="page"]')).toBeVisible();
    await expect(sections(page, info).locator('[aria-current="true"]')).toHaveText("Python");
    await fitsViewport(page);

    await page.goto("/guides/comparing-predictions.html#rust");
    await expect(page.locator("#rust")).toBeInViewport();
    await expect(page).toHaveTitle("Comparing predictions · Tiny Stats");
    await page.goBack();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("tinystats.mean_squared_error");
    await page.goForward();
    await expect(page.locator("#rust")).toBeInViewport();
  });
});

test("structured Rd renders math, tables, sections, and help labels", async ({ page }, info) => {
  await page.goto("/packages/r/");
  const link = page.getByRole("navigation", { name: "Documentation" }).getByRole("link", { name: "rd_content", exact: true });
  await openNavigation(page, info);
  await link.click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Structured R documentation");
  await expect(page.locator(".math-display .katex")).toHaveCount(4);
  await expect(page.locator(".math:not(.math-display) .katex")).toHaveCount(2);
  await expect(page.locator(".katex-mathml math")).toHaveCount(6);
  await expect(page.getByRole("table")).toHaveCount(1);
  await expect(page.getByRole("table").locator("tr").first().locator("td")).toHaveCount(9);
  await expect(page.getByRole("heading", { level: 2, name: "Graphical parameters", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { level: 3, name: "Links", exact: true })).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: "graphical parameters", exact: true })).toHaveAttribute("href", "https://rdrr.io/r/grid/gpar.html");
  await expect(page.getByRole("main").getByRole("link", { name: "rd_content()", exact: true }).locator("code")).toHaveText("rd_content()");
  await expect(page.getByRole("main")).toContainText("HTML-only content.");
  await expect(page.getByRole("main")).not.toContainText("Text-only content.");
  await expect(page.locator(".unsupported")).toHaveCount(0);
  await expect(page.locator('script[src*="katex"], script[src*="math.js"]')).toHaveCount(0);
  await fitsViewport(page);
  await capture(page, info, "r-rd-content");
});

test("Rd equations remain typeset with JavaScript disabled", async ({ browser, baseURL }, info) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL, viewport: info.project.use.viewport });
  try {
    const page = await context.newPage();
    await page.goto("/packages/r/");
    const link = page.getByRole("navigation", { name: "Documentation" }).getByRole("link", { name: "rd_content", exact: true });
    await page.goto(new URL((await link.getAttribute("href"))!, page.url()).href);
    await expect(page.locator(".math-display .katex")).toHaveCount(4);
    await expect(page.locator(".katex-mathml math")).toHaveCount(6);
    await fitsViewport(page);
  } finally {
    await context.close();
  }
});

test("shared R topics retain all usages and navigate methods by class", async ({ page }, info) => {
  await page.goto("/packages/r/");
  await openNavigation(page, info);
  await page.getByRole("navigation", { name: "Documentation" }).getByRole("link", { name: "fit", exact: true }).click();
  const main = page.getByRole("main");
  await expect(main.locator("pre code")).toHaveText([
    "fit(x, ...)", "fit.default(x, y, ...)", "fit.model(x, weights = NULL, ...)",
  ]);
  await expect(main).toContainText("Response values for the default method.");
  await expect(main).toContainText("Observation weights for the model method.");
  const methods = main.getByRole("navigation", { name: "S3 methods by class" });
  const toc = page.getByRole("navigation", { name: "On this page" });
  if (info.project.name === "mobile") await toc.getByText("On this page", { exact: true }).click();
  await toc.getByRole("link", { name: "Methods by class", exact: true }).click();
  await expect(page).toHaveURL(/#methods-by-class$/);
  await expect(methods.getByRole("heading", { name: "Methods by class", exact: true })).toBeInViewport();
  await expect(methods.getByRole("heading", { name: "Class default", exact: true })).toBeVisible();
  await expect(methods.getByRole("heading", { name: "Class model", exact: true })).toBeVisible();
  await fitsViewport(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture(page, info, "r-shared-generic");
  await methods.getByRole("link", { name: "fit.model", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Fit a Model");
  await expect(main.locator("pre code")).toHaveCount(3);
  await expect(main).toContainText("Response values for the default method.");
  await fitsViewport(page);
  await capture(page, info, "r-shared-method");
  await main.getByRole("link", { name: "model-fitting", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Fit a Model");
  await main.getByRole("link", { name: "eulergram-compose", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Compose Euler Diagrams");
  await expect(main.locator("pre code").nth(0)).toHaveText("`|.eulergram`(e1, e2)");
  await expect(main.locator("pre code").nth(1)).toHaveText("`/.eulergram`(e1, e2)");
  await expect(methods.getByRole("heading", { name: "Class eulergram", exact: true })).toBeVisible();
  await fitsViewport(page);
  await capture(page, info, "r-shared-operators");
  await methods.getByRole("link", { name: "/.eulergram", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Compose Euler Diagrams");
  await expect(main.locator("pre code").nth(0)).toHaveText("`|.eulergram`(e1, e2)");
});

test("R references show descriptions, summaries, readable URLs, and source links", async ({ page }, info) => {
  await page.goto("/packages/r/reference/index.html");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Reference");
  const topics = page.locator(".reference-topics");
  await expect(topics.getByRole("link", { name: "fit", exact: true })).toHaveCount(1);
  await expect(topics.getByRole("link", { name: "fit.model", exact: true })).toHaveCount(0);
  await expect(topics).toContainText("Fit a model with class-specific arguments.");
  await expect(topics).not.toContainText("setup_gpar");
  await fitsViewport(page);
  await capture(page, info, "r-reference-index");
  await topics.getByRole("link", { name: "mean_squared_error", exact: true }).click();
  await expect(page).toHaveURL(/\/reference\/mean_squared_error\.html$/);
  await expect(page).toHaveTitle("Mean squared error · Tiny Stats");
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText("Mean squared error");
  await expect(main.locator(".api-name code")).toHaveText("mean_squared_error");
  await expect(main.locator("pre code").first()).toHaveText("mean_squared_error(actual, predicted)");
  const description = main.getByText("Compute the mean squared difference between observations and predictions.", { exact: true });
  const usage = main.getByRole("heading", { name: "Usage", exact: true });
  expect((await description.boundingBox())!.y).toBeLessThan((await usage.boundingBox())!.y);
  await expect(main.locator(".source-links a")).toHaveCount(2);
  await expect(main.locator(".source-links").getByRole("link", { name: "r/man/mean_squared_error.Rd", exact: true })).toHaveAttribute("href", "https://github.com/jolars/diplodocus/blob/main/r/man/mean_squared_error.Rd");
  await expect(main.locator("pre.syntax-code").first().locator('span[class^="syntax-"]').first()).toBeVisible();
  const output = main.locator(".code-output pre");
  await expect(output).toHaveCount(1);
  await expect(output).toContainText("[1] 0.5");
  await expect(output).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await expect(output.locator("span")).toHaveCount(0);
  await expect(main.locator(".code-output .code-block, .code-output button")).toHaveCount(0);
  await fitsViewport(page);
  await capture(page, info, "r-example-output");
});

test("console output stays separate and plain with and without JavaScript", async ({ browser, baseURL }, info) => {
  for (const javaScriptEnabled of [true, false]) {
    const context = await browser.newContext({ javaScriptEnabled, baseURL, viewport: info.project.use.viewport });
    const page = await context.newPage();
    try {
      for (const [path, language] of [
        ["/console-output/index.html", "python"],
        ["/packages/r/vignettes/code-output.html", "r"],
      ]) {
        await page.goto(path);
        const output = page.locator("main .code-output");
        expect(await output.count()).toBeGreaterThan(3);
        await expect(output.locator("pre").first()).toHaveText('  <result>& "quoted"\n    second line\n', { useInnerText: false });
        await expect(output.locator("span, .syntax-code, .code-block, button")).toHaveCount(0);
        await expect(page.locator("main")).toContainText("Output from hidden source");
        for (const pre of await output.locator("pre").all()) {
          await expect(pre).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
        }
        const source = page.locator("main pre.syntax-code").first();
        await expect(source).toBeVisible();
        expect(await source.locator("span").count()).toBeGreaterThan(0);
        const wide = output.locator("pre").filter({ hasText: "-".repeat(160) });
        if (language === "python") {
          const tools = page.getByRole("group", { name: "Code visibility" });
          const wrapped = page.locator("main .code-overflow-wrap").filter({ hasText: "long.txt" }).locator("pre");
          const longLine = "abcdefghij".repeat(15);
          expect(await wrapped.textContent()).toBe(longLine + "\n");
          expect(await wrapped.evaluate(pre => pre.scrollWidth <= pre.clientWidth)).toBe(true);
          const firstLineOffset = await wrapped.locator(".code-line").evaluate(line => {
            const range = document.createRange();
            range.selectNodeContents(line);
            return range.getClientRects()[0].top - line.getBoundingClientRect().top;
          });
          expect(firstLineOffset).toBeLessThan(10);
          expect(await source.evaluate(pre => pre.scrollWidth > pre.clientWidth)).toBe(true);
          const listing = page.locator("#lst-separator");
          const reference = page.getByRole("link", { name: "Listing 1", exact: true });
          await expect(reference).toHaveAttribute("href", /#lst-separator$/);
          await expect(listing.locator(".cross-reference-label")).toHaveText("Listing 1: Print a separator");
          await expect(listing.locator(".code-output")).toHaveCount(0);
          const fold = listing.locator("details.code-fold");
          await expect(fold.locator("summary")).toHaveText("Show the separator");
          await expect(fold.locator("pre")).toBeHidden();
          await expect(wide).toBeVisible();
          await fold.locator("summary").click();
          await expect(fold.locator("pre")).toBeVisible();
          const note = page.getByText("Print a wide separator.");
          if (javaScriptEnabled) {
            await expect(note).toBeHidden();
            await fold.getByRole("button", { name: "Annotation 1" }).click();
          }
          await expect(note).toBeVisible();
          if (javaScriptEnabled) {
            await tools.getByRole("button", { name: "Hide all code" }).click();
            await expect(source).toBeHidden();
            await expect(wrapped).toBeHidden();
            await expect(page.getByText("long.txt")).toBeHidden();
            await expect(fold.locator("pre")).toBeHidden();
            await expect(wide).toBeVisible();
            await tools.getByRole("button", { name: "Show all code" }).click();
            await expect(source).toBeVisible();
            await expect(wrapped).toBeVisible();
            await expect(fold.locator("pre")).toBeVisible();
            await expect(page.locator("main pre code").filter({ hasText: "print('Output from hidden source')" })).toHaveCount(0);
          } else {
            await expect(tools).toHaveCount(0);
          }
        }
        expect(await wide.evaluate(element => element.scrollWidth > element.clientWidth)).toBe(true);
        await expect(wide).toHaveAttribute("tabindex", "0");
        if (javaScriptEnabled) {
          await expect(page.locator("main .code-block").first()).toHaveCSS("background-color", "rgb(246, 246, 247)");
          await expect(page.getByRole("button", { name: "Copy code", exact: true }).first()).toBeVisible();
        }
        await fitsViewport(page);
        await capture(page, info, `code-output-${language}${javaScriptEnabled ? "" : "-no-js"}`, javaScriptEnabled);
      }
    } finally {
      await context.close();
    }
  }
});

test("copy buttons preserve highlighted code and support keyboard and fallback copying", async ({ page, context }, info) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/packages/r/reference/mean_squared_error.html");
  const block = page.getByRole("main").locator(".code-block").first();
  const source = await block.locator("pre code").textContent();
  const copy = block.getByRole("button", { name: "Copy code", exact: true });
  const toolbar = block.locator(".code-toolbar");
  await expect(copy.locator("svg")).toHaveCount(1);
  if (await page.evaluate(() => matchMedia("(hover: hover)").matches)) {
    await page.mouse.move(0, 0);
    await expect(toolbar).toHaveCSS("opacity", "0");
    await block.hover();
    await expect(toolbar).toHaveCSS("opacity", "1");
    await page.mouse.move(0, 0);
    await expect(toolbar).toHaveCSS("opacity", "0");
  }
  await copy.focus();
  await expect(toolbar).toHaveCSS("opacity", "1");
  await page.keyboard.press("Enter");
  await expect(block.getByRole("status")).toHaveText("Copied!");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(source);
  const feedbackBounds = await block.getByRole("status").boundingBox();
  const buttonBounds = await copy.boundingBox();
  expect(feedbackBounds!.x + feedbackBounds!.width).toBeLessThan(buttonBounds!.x);
  await capture(page, info, "copy-feedback");
  await expect(block.getByRole("status")).toBeEmpty({ timeout: 5000 });

  await page.evaluate(async () => {
    await navigator.clipboard.writeText("Before fallback copying");
    navigator.clipboard.writeText = async () => { throw new Error("Clipboard permission denied"); };
  });
  await copy.click();
  await expect(block.getByRole("status")).toHaveText("Copied!");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(source);
  await expect(copy).toBeFocused();
  await expect(page.locator(".copy-buffer")).toHaveCount(0);

  await page.evaluate(() => { document.execCommand = () => false; });
  await copy.click();
  await expect(block.getByRole("status")).toHaveText("Unable to copy. Select the code to copy it.");
  await expect(block.locator("pre code")).toHaveText(source!);
});


test("tabsets support keyboard navigation, groups, nesting, and fragment links", async ({ page }, info) => {
  await page.goto("/tabsets.html");
  const sets = page.locator(".panel-tabset");
  const first = sets.nth(0);
  const nested = sets.nth(1);
  const second = sets.nth(2);
  const firstTabs = first.locator(":scope > .tabset-controls");
  const python = firstTabs.getByRole("tab", { name: "Python", exact: true });
  const r = firstTabs.getByRole("tab", { name: "R", exact: true });
  const tabPositions = () => firstTabs.getByRole("tab").evaluateAll(tabs => tabs.map(tab => {
    const { x, width } = tab.getBoundingClientRect();
    return { x, width };
  }));
  await expect(r).toHaveAttribute("aria-selected", "true");
  await expect(first.getByText("Python content.", { exact: true })).toBeHidden();
  const positions = await tabPositions();
  await python.click();
  await expect(python).toHaveAttribute("aria-selected", "true");
  expect(await tabPositions()).toEqual(positions);
  await expect(second.getByRole("tab", { name: "Python", exact: true })).toHaveAttribute("aria-selected", "true");
  await nested.getByRole("tab", { name: "Output", exact: true }).click();
  await expect(nested.getByText("Nested output.", { exact: true })).toBeVisible();
  await expect(python).toHaveAttribute("aria-selected", "true");
  await python.focus();
  await page.keyboard.press("ArrowRight");
  await expect(r).toBeFocused();
  expect(await tabPositions()).toEqual(positions);
  await expect(second.getByRole("tab", { name: "R", exact: true })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Home");
  await expect(python).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(r).toBeFocused();
  await page.keyboard.press("Home");
  await page.keyboard.press("End");
  await expect(r).toBeFocused();
  await python.click();
  await page.evaluate(() => { location.hash = "r-details"; });
  await expect(first.getByRole("heading", { name: "R details", exact: true })).toBeVisible();
  await expect(r).toHaveAttribute("aria-selected", "true");
  await page.goto("/tabsets.html#nested-output");
  await expect(nested.getByText("Nested output.", { exact: true })).toBeVisible();
  await expect(page.getByText("Content without tab headings remains visible.")).toBeVisible();
  const platforms = page.locator("#platforms");
  for (const label of ["Linux", "macOS", "Windows"]) {
    const tab = platforms.getByRole("tab", { name: label, exact: true });
    await expect(tab).toHaveAttribute("data-tab-icon", label.toLowerCase());
    expect(await tab.evaluate(element => {
      const style = getComputedStyle(element, "::before");
      const image = style.maskImage === "none" ? style.backgroundImage : style.maskImage;
      return style.content === '\"\"' && image.startsWith('url(\"data:image/svg+xml;base64,');
    })).toBe(true);
  }
  await platforms.getByRole("tab", { name: "Windows" }).click();
  await expect(platforms.getByRole("tabpanel").getByText("Windows example.")).toBeVisible();
  await fitsViewport(page);
  await capture(page, info, "platform-tabset");
});

test("Tiny Stats residuals guide presents Python and R as tabs", async ({ page }, info) => {
  await page.goto("/guides/inspecting-residuals.html");
  const tabset = page.locator(".panel-tabset");
  await expect(tabset.getByRole("tab", { name: "Python", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(tabset.locator(".tabset-panel").first().locator("code")).toContainText("from tinystats import residuals");
  await tabset.getByRole("tab", { name: "R", exact: true }).click();
  const panel = tabset.getByRole("tabpanel");
  await expect(panel).toContainText("library(tinystats)");
  await expect(panel.getByRole("button", { name: "Copy code" })).toBeVisible();
  await expect(page.locator(".page-toc").getByRole("link", { name: "Python", exact: true })).toHaveCount(0);
  await fitsViewport(page);
  await capture(page, info, "residuals-tabset");
});

test("tabsets retain all panels without JavaScript", async ({ browser, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL });
  try {
    const page = await context.newPage();
    await page.goto("/tabsets.html");
    for (const text of ["Python content.", "R content.", "Nested details.", "Nested output.", "Second Python content.", "Second R content."]) {
      await expect(page.getByText(text, { exact: true })).toBeVisible();
    }
    await expect(page.getByRole("tab")).toHaveCount(0);
  } finally {
    await context.close();
  }
});

test("Tiny Stats vignette evaluates predictions", async ({ page }, info) => {
  await page.goto("/packages/r/");
  await page.getByRole("main").getByRole("link", { name: "R vignette", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Evaluating predictions in R");
  const main = page.getByRole("main");
  await expect(main).toContainText("The mean squared error is 1, and the mean absolute error is 0.5");
  await expect(main.locator("table tr")).toHaveCount(6);
  await expect(main.locator(".katex")).toHaveCount(1);
  await expect(main.locator("figure figcaption")).toHaveText("The last prediction accounts for all of the error.");
  const image = main.getByRole("img", { name: "Three residuals are zero; the residual for observed value four is minus two." });
  await expect(image).toBeVisible();
  expect(await image.evaluate((el: HTMLImageElement) => el.naturalWidth)).toBeGreaterThan(0);
  await fitsViewport(page);
  await capture(page, info, "r-tinystats-vignette");
  await main.getByRole("link", { name: "Choosing a metric", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Choosing a metric");
});

test("R Markdown articles render collected results", async ({ page }, info) => {
  await page.goto("/packages/r/vignettes/article.html");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("R Markdown workflow");
  await expect(page.locator(".article-metadata")).toContainText("Example Author");
  await expect(page.locator("main")).toContainText("The mean is 2.5");
  await expect(page.locator("main table tr")).toHaveCount(5);
  await expect(page.locator("main .katex")).toHaveCount(1);
  await expect(page.locator("main figure figcaption")).toContainText("Squares of the input values.");
  const image = page.getByRole("img", { name: "Four points increasing from one to sixteen" });
  await expect(image).toBeVisible();
  expect(await image.evaluate((el: HTMLImageElement) => el.naturalWidth)).toBeGreaterThan(0);
  await expect(page.locator(".bibliography-entry")).toContainText("Smith");
  await expect(page.locator(".footnotes")).toContainText("Chunks share state");
  await expect(page.locator("main")).not.toContainText("knitr::opts_chunk");
  await fitsViewport(page);
  await capture(page, info, "r-vignette");
});

test("delayed navigation initialization preserves the initial layout", async ({ page }) => {
  let release!: () => void;
  const ready = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/assets/nav.js", async route => {
    const response = await route.fetch();
    await ready;
    await route.fulfill({ response });
  });
  try {
    await page.goto("/guides/comparing-predictions.html", { waitUntil: "commit" });
    await page.getByRole("main").waitFor();
    await page.waitForFunction(() => getComputedStyle(document.querySelector("main")!).paddingTop === "32px" || getComputedStyle(document.querySelector("main")!).paddingTop === "24px");
    const before = await page.getByRole("main").boundingBox();
    release();
    await page.waitForLoadState("networkidle");
    const after = await page.getByRole("main").boundingBox();
    expect(after!.y).toBeCloseTo(before!.y, 0);
  } finally {
    release();
    await page.unrouteAll({ behavior: "ignoreErrors" });
  }
});

test("overflowing code can be scrolled with the keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 480, height: 800 });
  await page.goto("/guides/comparing-predictions.html");
  const blocks = page.locator("main pre");
  const index = await blocks.evaluateAll(elements => elements.findIndex(el => el.scrollWidth > el.clientWidth));
  expect(index).toBeGreaterThanOrEqual(0);
  const block = blocks.nth(index);
  await expect(block).toHaveAttribute("tabindex", "0");
  await block.locator("..").getByRole("button", { name: "Copy code", exact: true }).focus();
  await page.keyboard.press("Tab");
  await expect(block).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect.poll(() => block.evaluate(el => el.scrollLeft)).toBeGreaterThan(0);
});

test("responsive images download smaller candidates at standard and high pixel density", async ({ browser, baseURL }, info) => {
  for (const deviceScaleFactor of [1, 2]) {
    const context = await browser.newContext({
      baseURL,
      viewport: info.project.use.viewport,
      deviceScaleFactor,
      javaScriptEnabled: false,
    });
    try {
      const page = await context.newPage();
      await page.goto("/console-output/index.html");
      const image = page.getByRole("img", { name: "Responsive raster test image", exact: true });
      await expect(image).toBeVisible();
      await expect(image).toHaveJSProperty("complete", true);
      await expect(image).toHaveAttribute("width", "1600");
      await expect(image).toHaveAttribute("height", "800");
      await expect(image).toHaveAttribute("srcset", /480w.*960w.*1440w.*1600w/);
      const source = await image.evaluate((element: HTMLImageElement) => ({
        current: element.currentSrc,
        original: element.src,
        renderedWidth: element.getBoundingClientRect().width,
      }));
      expect(source.current).not.toBe(source.original);
      const selected = await context.request.get(source.current);
      const original = await context.request.get(source.original);
      expect(selected.ok()).toBe(true);
      expect((await selected.body()).length).toBeLessThan((await original.body()).length);
      expect(source.renderedWidth).toBeGreaterThan(300);
      await fitsViewport(page);
      await capture(page, info, `responsive-image-${deviceScaleFactor}x`, false);
    } finally {
      await context.close();
    }
  }
});


test("C++ overload families retain documentation and member anchors", async ({ page }, info) => {
  await page.goto("/");
  await searchFor(page, "demo::Builder::setWhitePoint");
  const result = page.locator("#search-results").getByRole("link", {
    name: "demo::Builder::setWhitePoint", exact: true,
  });
  await expect(result).toHaveCount(1);
  await result.click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("demo::Builder");
  expect(new URL(page.url()).hash).toMatch(/^#cpp-/);
  const main = page.getByRole("main");
  await expect(main).toContainText("Standard white point index");
  await expect(main).toContainText("Three XYZ values");
  await expect(main).not.toContainText("private_value");
  await expect(main.locator("pre").filter({ hasText: "setWhitePoint(int point)" })).toHaveCount(1);
  await fitsViewport(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture(page, info, "cpp-builder");
  const markdownUrl = await page.locator('link[rel="alternate"][type="text/markdown"]').getAttribute("href");
  const response = await page.request.get(markdownUrl!);
  expect(await response.text()).toContain("Builder & setWhitePoint(int point)");
});

test("QMD code lines preserve copyable source", async ({ page }, info) => {
  await page.goto("/console-output/guide-front-matter.html");
  await expect(page.locator(".code-filename")).toHaveText("metrics.py");
  const code = page.locator("pre.code-lines > code");
  await expect(code.locator(".highlighted")).toHaveAttribute("data-line", "2");
  expect(await code.textContent()).toBe("difference = actual - predicted\nerror = abs(difference)\n");
  await fitsViewport(page);
  const second = page.getByRole("button", { name: "Annotation 2" });
  if (info.project.name === "mobile") {
    const copy = await page.locator(".annotated-code .code-toolbar button").boundingBox();
    const first = await code.locator(".code-line").first().boundingBox();
    expect(copy!.y + copy!.height).toBeLessThanOrEqual(first!.y);
  }
  await expect(second).toHaveAccessibleDescription("Take the absolute value.");
  await second.focus();
  await page.keyboard.press("Enter");
  await expect(second).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("li.annotation-active")).toHaveText("Take the absolute value.");
  await page.keyboard.press("Escape");
  await expect(second).toHaveAttribute("aria-pressed", "false");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture(page, info, "qmd-code");
});

test("QMD diagrams render without JavaScript or remote requests", async ({ browser, baseURL }, info) => {
  const page = await browser.newPage({ baseURL, javaScriptEnabled: false, viewport: info.project.use.viewport });
  try {
    await page.goto("/console-output/diagrams.html");
    const diagrams = page.locator("figure img.diagram");
    await expect(diagrams).toHaveCount(2);
    for (const diagram of await diagrams.all()) {
      await expect(diagram).toHaveAttribute("src", /^data:image\/svg\+xml;base64,/);
      const size = await diagram.evaluate((image: HTMLImageElement) => ({
        width: image.naturalWidth, height: image.naturalHeight,
      }));
      expect(size.width).toBeGreaterThan(0);
      expect(size.height).toBeGreaterThan(0);
    }
    await expect(page.getByRole("img", { name: "Extract, validate, then publish" })).toBeVisible();
    await expect(page.locator("#fig-inputs figcaption")).toHaveText("Figure 2: Snapshot inputs");
    await fitsViewport(page);
    await capture(page, info, "diagrams", false);
  } finally {
    await page.close();
  }
});

test("QMD embeds reuse selected outputs and fit the viewport", async ({ page }, info) => {
  await page.route("https://www.youtube-nocookie.com/**", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="display:grid;place-items:center;background:#152233;color:white;font:18px system-ui">Project walkthrough</body>',
  }));
  await page.goto("/console-output/embeds.html");
  await expect(page.getByText("The sample contains 42 observations in 6 groups.")).toBeVisible();
  const player = page.locator("iframe.embedded-video");
  await expect(player).toHaveAttribute("title", "Project walkthrough");
  await expect(player).toHaveAttribute("src", "https://www.youtube-nocookie.com/embed/abc-123");
  const cells = page.locator(".code-cell");
  await expect(cells).toHaveCount(2);
  await expect(cells.first()).toContainText("print(19 + 23)");
  await expect(cells.first()).toContainText("42");
  await expect(cells.last()).toContainText("second line");
  await expect(cells.last()).not.toContainText("print(");
  await fitsViewport(page);
  await capture(page, info, "embeds", false);
});

test("QMD plots share a row on desktop and stack on mobile", async ({ page }, info) => {
  await page.goto("/console-output/output-layout.html");
  const plots = page.locator("#fig-trends .output-grid img");
  await expect(plots).toHaveCount(2);
  await expect(page.locator("#fig-trends figcaption")).toHaveText(["(a) Linear fit", "(b) Curved fit"]);
  await expect(plots.first()).toHaveAttribute("alt", "Observed values and fitted trend");
  const boxes = await plots.evaluateAll(images => images.map(image => image.getBoundingClientRect()));
  expect(boxes[0].width).toBeGreaterThan(100);
  if (info.project.name === "mobile") {
    expect(boxes[1].top).toBeGreaterThan(boxes[0].bottom);
  } else {
    expect(boxes[1].top).toBeCloseTo(boxes[0].top);
    expect(boxes[1].left).toBeGreaterThan(boxes[0].right);
  }
  await expect(page.getByRole("table", { name: "Mean absolute error by model" })).toBeVisible();
  await expect(page.locator("main a[href$='#tbl-errors']").first()).toHaveText("Table 1");
  await fitsViewport(page);
  await capture(page, info, "output-layout", false);
  for (const [index, letter] of ["a", "b"].entries()) {
    const id = "fig-trends-" + (index + 1);
    const link = page.getByRole("link", { name: "Figure 1 (" + letter + ")", exact: true });
    await expect(link).toHaveAttribute("href", new RegExp("#" + id + "$"));
    await expect(plots.nth(index).locator("..")).toHaveAttribute("id", id);
    await link.click();
    await expect(page).toHaveURL(new RegExp("#" + id + "$"));
    await expect(page.locator("#" + id)).toBeInViewport();
  }
});

test("QMD article layouts stay inside the navigation", async ({ page }, info) => {
  await page.goto("/console-output/article-layout.html");
  const main = (await page.locator("main").boundingBox())!;
  const text = (await page.locator("main > p").first().boundingBox())!;
  const wide = (await page.locator(".column-page").boundingBox())!;
  const screen = (await page.locator(".column-screen").boundingBox())!;
  expect(wide.width).toBeGreaterThan(text.width);
  expect(screen.width).toBeGreaterThan(wide.width);
  expect(screen.x).toBeGreaterThanOrEqual(main.x);
  expect(screen.x + screen.width).toBeLessThanOrEqual(main.x + main.width + 1);
  await fitsViewport(page);
  const cells = page.locator(".layout-grid > .layout-cell");
  const left = (await cells.nth(0).boundingBox())!;
  const right = (await cells.nth(1).boundingBox())!;
  if (info.project.name === "mobile") {
    expect(right.y).toBeGreaterThan(left.y + left.height);
  } else {
    expect(right.x).toBeGreaterThan(left.x + left.width);
    expect(right.y).toBeCloseTo(left.y, 1);
  }
  for (const selector of ["main .aside", "main .column-margin"]) {
    const note = (await page.locator(selector).boundingBox())!;
    if (info.project.name === "mobile") {
      expect(note.x).toBeCloseTo(text.x, 1);
      expect(note.width).toBeCloseTo(text.width, 1);
    } else {
      expect(note.x).toBeGreaterThan(text.x + text.width);
      expect(note.x + note.width).toBeLessThan(main.x + main.width);
    }
  }
  await capture(page, info, "article-layout");
});

test("Quarto subtables share a caption and link to individual tables", async ({ page }, info) => {
  await page.goto("/console-output/output-layout.html");
  const group = page.locator("#tbl-predictions");
  await expect(group.locator("figcaption")).toHaveText("Table 2: Predictions for the first two observations.");
  const tables = group.getByRole("table");
  await expect(tables.locator("caption")).toHaveText(["(a) Linear fit", "(b) Curved fit"]);
  const [first, second] = await tables.evaluateAll(elements => elements.map(el => el.getBoundingClientRect()));
  if (info.project.name === "mobile") {
    expect(second.top).toBeGreaterThan(first.bottom);
  } else {
    expect(second.left).toBeGreaterThan(first.right);
    expect(second.top).toBeCloseTo(first.top, 0);
  }
  await fitsViewport(page);
  await capture(page, info, "subtables", false);
  for (const [id, label] of [["tbl-linear", "Table 2 (a)"], ["tbl-curved", "Table 2 (b)"]]) {
    await page.getByRole("link", { name: label, exact: true }).click();
    await expect(page).toHaveURL(new RegExp("#" + id + "$"));
    await expect(page.locator("#" + id).getByRole("table")).toBeInViewport();
  }
});

test("Generated subtables link to Markdown and HTML results", async ({ page }, info) => {
  await page.goto("/console-output/output-layout.html");
  const group = page.locator("#tbl-samples");
  await expect(group.locator("caption")).toHaveText(["(a) Training", "(b) Validation"]);
  await expect(group.locator("figcaption")).toHaveText("Table 3: Errors on the two samples.");
  const [first, second] = await group.getByRole("table").evaluateAll(
    tables => tables.map(table => table.getBoundingClientRect()),
  );
  if (info.project.name === "mobile") {
    expect(second.top).toBeGreaterThan(first.bottom);
  } else {
    expect(second.left).toBeGreaterThan(first.right);
  }
  await fitsViewport(page);
  await capture(page, info, "generated-subtables", false);
  for (const [index, letter] of ["a", "b"].entries()) {
    const id = "tbl-samples-" + (index + 1);
    await page.getByRole("link", { name: "Table 3 (" + letter + ")", exact: true }).click();
    await expect(page).toHaveURL(new RegExp("#" + id + "$"));
    await expect(page.locator("#" + id)).toBeInViewport();
  }
});

test("Quarto theorem names stay out of section navigation", async ({ page }, info) => {
  await page.goto("/console-output/article-layout.html");
  const theorem = page.locator("#thm-error-bound");
  await expect(theorem.locator(".theorem-title")).toHaveText("Theorem 1 (A bound on mean absolute error)");
  await expect(theorem.locator("em")).toHaveText("mean absolute error");
  await expect(page.getByRole("heading", { name: /A bound on/ })).toHaveCount(0);
  await expect(page.locator(".proof .theorem-title")).toHaveText("Proof (By Cauchy–Schwarz)");
  await page.getByRole("link", { name: "Theorem 1", exact: true }).click();
  await expect(page).toHaveURL(/#thm-error-bound$/);
  await expect(theorem).toBeInViewport();
  await fitsViewport(page);
  await capture(page, info, "theorems", false);
});

test("Quarto caption locations preserve computed values and reading order", async ({ page }, info) => {
  await page.goto("/console-output/captions.html");
  await expect(page.getByRole("link", { name: "Fig. I", exact: true })).toHaveAttribute("href", /#fig-sizes$/);
  const plot = page.locator("#fig-sizes");
  await expect(plot.locator(":scope > figcaption:first-child")).toHaveText("Plot I: Sizes of the 2 samples.");
  await expect(page.locator("#tbl-total > figcaption:last-child")).toHaveText("Table 1: The samples contain 30 observations.");
  const share = page.locator("#tbl-share");
  const note = share.locator(".caption-margin");
  await expect(note).toHaveText("Table 2: Each count divided by the total of 30.");
  const caption = (await note.boundingBox())!;
  const table = (await share.getByRole("table").boundingBox())!;
  if (info.project.name === "mobile") {
    expect(caption.y).toBeGreaterThanOrEqual(table.y + table.height - 1);
  } else {
    expect(caption.x).toBeGreaterThan(table.x + table.width);
  }
  await expect(page.locator("caption", { hasText: "Overall sample size" })).toHaveCSS("caption-side", "bottom");
  await fitsViewport(page);
  await capture(page, info, "captions", false);
});
