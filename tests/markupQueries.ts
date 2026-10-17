import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";

/**
 * Role, name and label queries over server-rendered markup.
 *
 * The presentation suites render with `renderToStaticMarkup` and have no DOM,
 * so these find an element by an accessible attribute (`role`, `aria-label`,
 * `id`, a `data-*` hook) and return its whole markup, balanced by tag name,
 * instead of slicing between CSS class names.
 */

/** Server markup of `node` under the English catalog, which is what the presentation suites read. */
export function englishMarkup(node: ReactNode): string {
  return renderToStaticMarkup(createElement(I18nProvider, { locale: "en", children: node }));
}

const VOID_ELEMENTS = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);

/** An attribute value as the server renderer escapes it. */
/** `value` as React writes it into an attribute. */
export function escapeAttribute(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("'", "&#x27;")
    .replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

/** The element whose opening tag starts at `start`, through its matching close tag. */
function balanced(markup: string, start: number): string {
  const opening = markup.slice(start).match(/^<([a-zA-Z][\w-]*)\b[^>]*>/);
  if (!opening) throw new Error(`No element starts at ${start}`);
  const [tag, name] = opening;
  if (VOID_ELEMENTS.has(name.toLowerCase()) || tag.endsWith("/>")) return tag;
  const pattern = new RegExp(`<(/?)${name}\\b[^>]*>`, "g");
  pattern.lastIndex = start + tag.length;
  let depth = 1;
  for (let match = pattern.exec(markup); match; match = pattern.exec(markup)) {
    depth += match[1] === "/" ? -1 : match[0].endsWith("/>") ? 0 : 1;
    if (depth === 0) return markup.slice(start, match.index + match[0].length);
  }
  throw new Error(`The <${name}> at ${start} is never closed`);
}

/** Every element whose opening tag satisfies `accepts`, in document order. */
export function elements(markup: string, accepts: (openingTag: string) => boolean): string[] {
  return [...markup.matchAll(/<[a-zA-Z][\w-]*\b[^>]*>/g)]
    .filter(([tag]) => accepts(tag))
    .map((match) => balanced(markup, match.index));
}

/** Every element carrying `attribute="value"`. */
export function elementsWith(markup: string, attribute: string, value: string): string[] {
  const needle = ` ${attribute}="${escapeAttribute(value)}"`;
  return elements(markup, (tag) => tag.includes(needle));
}

/** The first element carrying `attribute="value"`; fails the test when there is none. */
export function elementWith(markup: string, attribute: string, value: string): string {
  const [found] = elementsWith(markup, attribute, value);
  if (found === undefined) throw new Error(`The markup has no element with ${attribute}="${value}"`);
  return found;
}

/** The opening tag alone of the first element carrying `attribute="value"`. */
export function openingTag(markup: string, attribute: string, value: string): string {
  return elementWith(markup, attribute, value).match(/^<[^>]*>/)![0];
}

/** The value of `attribute` on one opening tag, or "" when the tag lacks it. */
export function attributeOf(tag: string, attribute: string): string {
  return tag.match(new RegExp(`\\s${attribute}="([^"]*)"`))?.[1] ?? "";
}

/** `value` with every regular-expression metacharacter escaped. */
export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** The first element with this accessible label. */
export const labelled = (markup: string, label: string): string => elementWith(markup, "aria-label", label);

/** The element's text as a reader hears it: tags dropped, entities decoded, whitespace collapsed. */
export function textOf(element: string): string {
  return element.replace(/<[^>]*>/g, " ").replaceAll("&amp;", "&").replaceAll("&quot;", '"')
    .replaceAll("&#x27;", "'").replaceAll("&lt;", "<").replaceAll("&gt;", ">").replace(/\s+/g, " ").trim();
}

/** Every button whose accessible name — its label, else its text — is `name`. */
export function buttonsNamed(markup: string, name: string): string[] {
  return elements(markup, (tag) => tag.startsWith("<button")).filter((button) => {
    const label = button.match(/^<[^>]*\saria-label="([^"]*)"/)?.[1];
    return label === undefined ? textOf(button) === name : label === escapeAttribute(name);
  });
}
