import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  appearanceModeAfterKey,
  AppearanceMenu,
  AppearancePanel,
} from "../src/components/overlays/AppearanceMenu";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import { stylesheet as styles } from "./stylesheet";

Object.defineProperty(globalThis, "window", {
  configurable: true,
  value: {
    matchMedia: () => ({
      matches: true,
      addEventListener() {},
      removeEventListener() {},
    }),
  },
});

describe("Appearance menu", () => {
  test("exposes one labelled dialog trigger", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <ThemeProvider>
          <AppearanceMenu />
        </ThemeProvider>
      </I18nProvider>,
    );

    expect(markup).toContain('aria-label="Appearance settings"');
    expect(markup).toContain('title="Appearance · System"');
    expect(markup).toContain('aria-haspopup="dialog"');
    expect(markup).toContain('aria-expanded="false"');
  });

  test("presents mode preference as one native radio group", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <AppearancePanel
          mode="system"
          resolvedMode="dark"
          titleId="appearance-title"
          descriptionId="appearance-description"
          onModeChange={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain('<h2 id="appearance-title">Appearance</h2>');
    expect(markup).toContain(
      '<p id="appearance-description">Choose how the workbench is rendered.</p>',
    );
    expect(markup.match(/type="radio"/g) ?? []).toHaveLength(3);
    expect(markup.match(/name="appearance-color-mode"/g) ?? []).toHaveLength(3);
    expect(markup.match(/ checked=""/g) ?? []).toHaveLength(1);
    expect(markup).toMatch(
      /<input type="radio" name="appearance-color-mode" checked="" value="system"\/?>/,
    );
    expect(markup).not.toMatch(
      /<input type="radio" name="appearance-color-mode" checked="" value="dark"\/?>/,
    );
    expect(markup).toContain("Follow macOS");
    expect(markup).toContain("Light surfaces");
    expect(markup).toContain("Dark surfaces");
    expect(markup).not.toContain("Changes apply to this session only.");
  });

  test("offers the full settings surface only when the shell can open it", () => {
    const withEntry = renderToStaticMarkup(
      <I18nProvider>
        <AppearancePanel
          mode="system"
          resolvedMode="dark"
          titleId="appearance-title"
          descriptionId="appearance-description"
          onModeChange={() => {}}
          onOpenSettings={() => {}}
        />
      </I18nProvider>,
    );
    expect(withEntry).toContain("All Settings…");

    const withoutEntry = renderToStaticMarkup(
      <I18nProvider>
        <AppearancePanel
          mode="system"
          resolvedMode="dark"
          titleId="appearance-title"
          descriptionId="appearance-description"
          onModeChange={() => {}}
        />
      </I18nProvider>,
    );
    expect(withoutEntry).not.toContain("All Settings…");
  });

  test("keeps radio keyboard movement consistent across WebViews", () => {
    expect(appearanceModeAfterKey("system", "ArrowRight")).toBe("light");
    expect(appearanceModeAfterKey("light", "ArrowDown")).toBe("dark");
    expect(appearanceModeAfterKey("system", "ArrowLeft")).toBe("dark");
    expect(appearanceModeAfterKey("dark", "ArrowRight")).toBe("system");
    expect(appearanceModeAfterKey("dark", "Home")).toBe("system");
    expect(appearanceModeAfterKey("system", "End")).toBe("dark");
    expect(appearanceModeAfterKey("system", "Tab")).toBeNull();
  });

  test("removes the parked palette and language settings", async () => {
    const theme = await Bun.file(
      new URL("../src/theme/index.tsx", import.meta.url),
    ).text();
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <AppearancePanel
          mode="light"
          resolvedMode="light"
          titleId="appearance-title"
          descriptionId="appearance-description"
          onModeChange={() => {}}
        />
      </I18nProvider>,
    );

    for (const removedCopy of [
      "Accent color",
      "Blue",
      "Cyan",
      "Violet",
      "Amber",
      "Language",
      "English",
    ]) {
      expect(markup).not.toContain(removedCopy);
    }
    expect(theme).not.toMatch(/accentOptions|ThemeAccent|setAccent|dataset\.accent/);
    expect(styles).not.toContain("[data-accent=");
    expect(styles).not.toContain(".appearance-accents");
    expect(styles).not.toContain(".appearance-language");
    expect(styles).toContain("--accent: #62a7f6;");
    expect(styles).toContain("--focus-ring: var(--accent);");
  });
});
