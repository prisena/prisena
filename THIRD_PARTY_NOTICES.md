# Third-party notices

Prisena's own source code is licensed under the
[Apache License, Version 2.0](LICENSE). The following notices cover
third-party material included by the development application, which keeps its
own licenses.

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

## Rust crates of the SFTP transport (russh 0.65.0)

The Host links [russh 0.65.0](https://github.com/Eugeny/russh) (Apache-2.0)
with default features disabled and only `ring`, for the read-only SFTP
Namespace Driver (WP10a). `Cargo.lock` resolves 68 further crates.io packages
for it: Apache-2.0; MIT; Apache-2.0 OR MIT; MIT OR Apache-2.0 OR BSD-1-Clause
(`fiat-crypto`); and BSD-3-Clause for the two crates below, whose notices
binary redistribution must reproduce. The package list with each license is in
[the WP10a verification record](docs/research/storage-browser-sftp-driver-verification-20261029.md).
A complete notice inventory of every Rust dependency remains a distribution
gate ([SECURITY](SECURITY.md#security-gates-before-distribution)).

### curve25519-dalek 5.0.0 and ed25519-dalek 3.0.0

curve25519-dalek: Copyright (c) 2016-2021 isis agora lovecruft. All rights
reserved. Copyright (c) 2016-2021 Henry de Valence. All rights reserved.

ed25519-dalek: Copyright (c) 2017-2019 isis agora lovecruft. All rights
reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

1. Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

curve25519-dalek's `ACKNOWLEDGEMENTS.md` also credits portions derived from
Adam Langley's Go ed25519 implementation, Copyright (c) 2012 The Go Authors,
under the same three-clause terms (naming Google Inc. in clause 3).
