import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";

const lineBudgets = new Map([
  ["docs/PLUGINS.md", 2_000],
  ["docs/ARCHITECTURE.md", 3_500],
]);

interface MarkdownDocument {
  readonly anchors: Set<string>;
  readonly links: string[];
}

function maintainedGuide(path: string): boolean {
  return !path.includes("/")
    || /^docs\/[^/]+\.md$/.test(path)
    || path.startsWith("docs/agents/")
    || path.startsWith("plugins/formats/")
    || path.startsWith("crates/")
    || /^third_party\/[^/]+\/README\.prisena\.md$/.test(path);
}

function readMarkdown(source: string): MarkdownDocument {
  const anchors = new Set<string>();
  const headingIds = new Set<string>();
  const links: string[] = [];
  Bun.markdown.render(source, {
    heading(text) {
      const base = text.trim().toLowerCase().replace(/[^\p{L}\p{M}\p{N}_ -]/gu, "").replaceAll(" ", "-");
      let anchor = base;
      for (let suffix = 1; headingIds.has(anchor); suffix++) anchor = `${base}-${suffix}`;
      headingIds.add(anchor);
      anchors.add(anchor);
      return text;
    },
  });
  new HTMLRewriter()
    .on("[id], a[name], [href], [src]", {
      element(node) {
        const id = node.getAttribute("id");
        const name = node.tagName === "a" ? node.getAttribute("name") : null;
        const href = node.getAttribute("href");
        const src = node.getAttribute("src");
        if (id) anchors.add(id);
        if (name) anchors.add(name);
        if (href) links.push(href);
        if (src) links.push(src);
      },
    })
    .transform(Bun.markdown.html(source));
  return { anchors, links };
}

function insideRepository(root: string, target: string): boolean {
  const remainder = relative(root, target);
  return remainder !== ".." && !remainder.startsWith(`..${sep}`) && !isAbsolute(remainder);
}

function check(root: string): boolean {
  const tracked = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "*.md"], {
    cwd: root, encoding: "utf8",
  });
  const guides = [...new Set(tracked.split("\0"))]
    .filter((path) => path !== "" && maintainedGuide(path) && existsSync(resolve(root, path)))
    .sort();
  const issues: string[] = [];
  const parsed = new Map<string, MarkdownDocument>();
  const document = (path: string): MarkdownDocument => {
    const cached = parsed.get(path);
    if (cached) return cached;
    const value = readMarkdown(readFileSync(path, "utf8"));
    parsed.set(path, value);
    return value;
  };

  for (const [path, maximum] of lineBudgets) {
    const body = readFileSync(resolve(root, path), "utf8");
    const lines = body === "" ? 0 : body.replace(/\n$/, "").split("\n").length;
    if (lines > maximum) {
      issues.push(`${path} has ${lines} lines (maximum ${maximum}). Move acceptance records to their owning guides.`);
    }
  }
  let linksChecked = 0;
  for (const guide of guides) {
    const file = resolve(root, guide);
    for (const link of new Set(document(file).links)) {
      if (/^[a-z][a-z0-9+.-]*:/i.test(link) && !/^file:/i.test(link)) continue;
      linksChecked++;
      try {
        const [path, fragment] = link.split("#", 2);
        const targetPath = decodeURIComponent(path!.split("?", 1)[0]!);
        const target = targetPath ? resolve(dirname(file), targetPath) : file;
        if (isAbsolute(targetPath) || /^file:/i.test(targetPath) || !insideRepository(root, target)) {
          issues.push(`${guide} links outside the repository ${link}`);
        } else if (!existsSync(target)) {
          issues.push(`${guide} links to missing path ${link}`);
        } else if (!insideRepository(root, realpathSync(target))) {
          issues.push(`${guide} links outside the repository ${link}`);
        } else if (fragment && target.endsWith(".md") && !document(target).anchors.has(decodeURIComponent(fragment))) {
          issues.push(`${guide} links to missing heading ${link}`);
        }
      } catch (error) {
        if (!(error instanceof URIError)) throw error;
        issues.push(`${guide} links to invalid encoded path or heading ${link}`);
      }
    }
  }

  if (issues.length > 0) {
    for (const issue of issues) console.error(`docs: ${issue}`);
    return false;
  }
  console.log(`docs: checked ${linksChecked} relative links across ${guides.length} guides and both line budgets`);
  return true;
}

if (!check(realpathSync(resolve(import.meta.dir, "..")))) process.exitCode = 1;
