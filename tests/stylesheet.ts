/**
 * The whole stylesheet as one string, for tests that assert on CSS rules.
 *
 * `src/styles.css` is an import manifest rather than a rule set, so reading
 * that one file returns eleven `@import` lines and nothing to assert against.
 * Following the imports here means a test states what the CSS must do, not
 * which file happens to hold it — the split below `styles.css` can be redrawn
 * without touching a single assertion. The plugins' own sheets, which their
 * frontend modules import, follow it, as they do in a build.
 */
const entry = new URL("../src/styles.css", import.meta.url);
const repository = new URL("..", import.meta.url);

async function read(url: URL): Promise<string> {
  const source = await Bun.file(url).text();
  const parts: string[] = [];
  for (const line of source.split("\n")) {
    const imported = line.match(/^@import\s+"([^"]+)"/);
    if (imported) {
      parts.push(await read(new URL(imported[1], url)));
    } else {
      parts.push(line);
    }
  }
  return parts.join("\n");
}

const pluginSheets = [...new Bun.Glob("plugins/formats/*/frontend/**/*.css").scanSync(repository.pathname)].sort();

export const stylesheet = [
  await read(entry),
  ...(await Promise.all(pluginSheets.map((path) => read(new URL(path, repository))))),
].join("\n");
