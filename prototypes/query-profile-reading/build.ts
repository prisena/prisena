// PROTOTYPE / THROWAWAY (issue #655). Bundles the prototype into one
// self-contained HTML page (React, data, styles and the codicon font inline),
// the form a claude.ai artifact takes.
//   bun prototypes/query-profile-reading/build.ts <out.html>
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const here = import.meta.dir;
const out = process.argv[2];
if (!out) throw new Error("usage: bun build.ts <out.html>");

const result = await Bun.build({
  entrypoints: [join(here, "main.tsx")],
  minify: true,
  target: "browser",
  define: { "process.env.NODE_ENV": '"production"' },
});
if (!result.success) {
  for (const log of result.logs) console.error(log);
  process.exit(1);
}
const script = (await result.outputs[0].text()).replace(/<\/script/gi, "<\\/script");

const font = readFileSync(join(here, "../../node_modules/@vscode/codicons/dist/codicon.ttf")).toString("base64");
let css = readFileSync(join(here, "prisena-ui.css"), "utf8")
  .replace('url("ds/prisena/fonts/codicon.ttf")', `url("data:font/ttf;base64,${font}")`);
// Dark is the bare :root; the light palette also follows a viewer whose system is light.
const light = /\[data-theme="light"\] \{([\s\S]*?)\n\}/.exec(css);
if (!light) throw new Error("light palette not found");
css = css.replace(light[0], `${light[0]}\n@media (prefers-color-scheme: light) {\n  :root:not([data-theme="dark"]) {${light[1]}\n  }\n}`);
css += `\n${readFileSync(join(here, "prototype.css"), "utf8")}`;

const html = `<title>Profile 阅读原型</title>
<meta name="claude:viewport-fit-sides" content="cover">
<style>
${css}
</style>
<div id="root"></div>
<script type="module">
${script}
</script>
`;
writeFileSync(out, html);
console.error(`${out}: ${Math.round(html.length / 1024)} KiB`);
