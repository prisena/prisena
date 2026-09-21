# Third-party notices

Prisena itself does not yet have an owner-selected distribution license. The
following notices cover third-party material included by the development
application and do not license Prisena's own source code.

## Code-OSS 1.132.0

Selected theme values and small presentation rules are adapted from
[Microsoft's Code-OSS repository](https://github.com/microsoft/vscode/tree/1.132.0).
The exact inputs are listed in
[`docs/UPSTREAM_VSCODE.md`](docs/UPSTREAM_VSCODE.md).

Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## VS Code Codicons 0.0.46-28

The application includes the official
[`@vscode/codicons`](https://github.com/microsoft/vscode-codicons) font and CSS,
version `0.0.46-28`, by Microsoft Corporation. The package code is available
under MIT; the icon font and artwork are licensed under the
[Creative Commons Attribution 4.0 International license](https://creativecommons.org/licenses/by/4.0/).
Changes in Prisena are limited to selecting icon names through a local React
adapter; the packaged font and glyph artwork are unmodified.

Visual Studio Code, VS Code, and Microsoft marks belong to Microsoft. Their use
as upstream identification here does not imply sponsorship or endorsement.


## Code syntax palettes

Prisena's optional code themes adapt colour values from three published
open-source palettes into its own `--sql-syntax-*` tokens in
`src/styles/code-themes.css`. No upstream theme package, editor extension, or
stylesheet is vendored; only the colour values are referenced, and each theme's
light and dark renditions come from that palette's own definitions rather than
being derived by Prisena.

- **Solarized** by Ethan Schoonover —
  [ethanschoonover/solarized](https://github.com/altercation/solarized), MIT.
- **Gruvbox** by Pavel Pertsev —
  [morhetz/gruvbox](https://github.com/morhetz/gruvbox), MIT.
- **GitHub** — the Primer syntax scales by GitHub, Inc.,
  [primer/primitives](https://github.com/primer/primitives), MIT.

The default "Workbench" palette is not third-party in this sense: it is adapted
from the Code-OSS theme defaults already recorded in
[docs/UPSTREAM_VSCODE.md](docs/UPSTREAM_VSCODE.md) under ADR-0032.

Theme names are used to identify the palette a user is choosing. Their use here
does not imply sponsorship or endorsement by their authors.
