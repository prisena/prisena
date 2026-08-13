# Liquid Glass Rendering for the Prisena Mark

Status: historical research snapshot, 2026-08-03. Its runtime SVG recommendation
and later generated-icon implementation were superseded by ADR-0047's tracked,
system-material Icon Composer document.

Research date: 2026-08-03

Update, 2026-08-09: the recommended technique shipped, on a different subject.
The mark is now the optical stack — three glass panes pierced by one focused
beam — drawn in a `512 512` view box, where every pane, bore, and the tile share
one plane projection, and the panes widen and thicken downward so the stack
reads as a pedestal. Each pane refracts a clipped copy of the beam through the
single reused `feTurbulence -> feDisplacementMap -> feGaussianBlur` chain
described below, with the filter region pinned in user space to the stack, and
each pane does it at its own wavelength: the light it spills onto its surface,
the flare across its bore, and the light it pipes out of its rim all carry that
pane's hue, which is where the prism in the product name shows up.
No SVG reference filter is routed through CSS `backdrop-filter`, and no Liquid
Glass, canvas, or 3D dependency was added. What changed against the sections
below: there is no front lens, the plates are a stack rather than a row, and the
two themes now differ only in palette, not geometry — the light variant keeps
its bores dark so the beam core still burns white inside them, and carries the
free-air run of the beam on saturation instead of brightness.

Historical update, 2026-08-13: the same component supplied the external application
icon without freezing it to one palette. `bun run icon` resolves the component
once with the light palette and once with the dark palette, places those SVGs
as mutually exclusive Default/Dark layers in an Apple Icon Composer `.icon`
document, and compiles it with Xcode `actool`. The bundled `Assets.car` lets
macOS select the external appearance; `AppIcon.icns` remains the fallback for
older systems. A conventional macOS `.appiconset` was tested and rejected for
this purpose because `actool` treated its luminosity-specialized children as
unassigned; the adaptive contract depends on the newer `.icon` document.

Later on 2026-08-13, ADR-0047 replaced that generated, single-artwork document
with the four-group tracked source now described in `docs/APP_ICON_SPEC.md`.

## Recommendation

Keep the mark as one small React-owned inline SVG and build the refraction effect in-house. Do not add a Liquid Glass, canvas, or 3D dependency for the 29px product mark.

The useful distinction is between two techniques that are often given the same name:

- `backdrop-filter: url(#svg-filter)` tries to run an SVG reference filter over previously painted HTML. This is the basis of several Liquid Glass component libraries, but it is currently a blocking compatibility problem in Prisena's macOS Tauri WebView.
- A `<filter>` applied directly to graphics inside the same inline SVG processes that SVG's `SourceGraphic`. This does not depend on CSS backdrop reference filters. It can visibly displace a clipped copy of the beam and background inside each glass shape while retaining a plain-gradient fallback.

The latter is the recommended implementation. It gives the mark actual local pixel displacement instead of only translucent overlays, while remaining proportionate to a static icon whose final presentation is only 29 CSS pixels.

## Target constraints

- Prisena currently targets macOS and Tauri uses the system WebKit through `WKWebView`; Tauri does not bundle a fixed browser engine, so available behavior varies with the installed macOS WebKit version. [Tauri webview versions](https://v2.tauri.app/reference/webview-versions/#webkit-macos-ios--linux)
- At the research date, the mark was a React inline SVG with a `48 48` view box
  and CSS theme variables; ADR-0047 later removed that component.
- The required composition is not a generic card or pill: it needs three differently sized and tinted perspective plates, followed by a perspective circular lens that reads as an ellipse with thickness.
- The output must remain legible in light and dark modes at 29px, without a continuous animation or a separate rendering lifecycle.

## The decisive WebKit constraint

Basic CSS `backdrop-filter` is usable for blur, saturation, and similar filter functions. Safari 18 made the unprefixed property available, and WebKit describes it as filtering the content painted behind a translucent element. [WebKit's Safari 18 notes](https://webkit.org/blog/15865/webkit-features-in-safari-18-0/#backdrop-filter) The CSSWG draft defines this as copying the backdrop into a temporary buffer, filtering it, clipping it to the element, and compositing it again. It also notes that backdrop-root interactions can multiply render work and memory use. [Filter Effects Level 2](https://drafts.csswg.org/filter-effects-2/#BackdropFilterProperty)

That base support does **not** make SVG displacement in `backdrop-filter` safe for Prisena. WebKit bug 245510 records that `backdrop-filter: url(#some-svg-filter)` does not apply `feDisplacementMap`; as of 2026-07-16 it remained `NEW`, with implementation pull requests still under review. [WebKit bug 245510](https://bugs.webkit.org/show_bug.cgi?id=245510) The related WPT issue says WebKit silently drops a backdrop-filter chain containing a `url(...)` reference and still marks the affected tests as failing. [WebKit bug 317059](https://bugs.webkit.org/show_bug.cgi?id=317059)

This rules out relying on a library that combines CSS backdrop filtering with an SVG URL displacement filter. A fix landing in a future WebKit build would not immediately solve the product constraint because Tauri inherits the WebKit version installed with macOS.

Direct inline SVG filtering is a different path. Filter Effects Level 1 defines `feDisplacementMap` as displacing the pixels of its `in` image using channel values from `in2`, and defines `scale` as the maximum displacement range. It also warns that large displacement can require substantial buffering, which is why the icon should use a very small scale and tight filter bounds. [W3C `feDisplacementMap`](https://www.w3.org/TR/filter-effects-1/#feDisplacementMapElement) The same specification defines `feSpecularLighting` as lighting an alpha-channel bump map with the Blinn-Phong specular model. [W3C `feSpecularLighting`](https://www.w3.org/TR/filter-effects-1/#feSpecularLightingElement)

The recommended SVG therefore filters only duplicated SVG artwork clipped inside each plate or lens. It does not pass an SVG filter URL to CSS `backdrop-filter`, does not filter HTML or `foreignObject`, and does not require access to the live page backdrop.

## Options compared

| Option | React and design fit | Runtime and WebView fit | Package health and license | Decision |
| --- | --- | --- | --- | --- |
| CSS `backdrop-filter` only | Native CSS and easy to theme, but blur/saturate alone cannot bend the beam. A transformed element can look like a perspective plate, but its internal optics remain flat. | Base blur is supported in current WebKit, but each backdrop filter requires another buffered/composited pass. It contributes little over a nearly solid 29px tile. [WebKit performance note](https://webkit.org/blog/3632/introducing-backdrop-filters/) | No dependency or license risk. | Use only as an optional frosted auxiliary effect, not as the refraction engine. |
| In-house inline SVG filter | Exact control over three independent paths, per-plate color, unequal dimensions, clipped beam copies, an elliptical front lens, thickness bands, highlights, and theme variables. React already provides unique IDs with `useId`. | Static SVG; no canvas, DOM capture, WebGL context, or animation loop. It avoids the broken `backdrop-filter: url(...)` path. A visible gradient/rim fallback remains if a primitive renders differently. | No new package, supply-chain, or license surface. | **Adopt.** |
| [`liquid-glass-react`](https://github.com/rdev/liquid-glass-react) | React 18+ and configurable blur, aberration, radius, and light-background mode, but its public geometry is a rounded container rather than four custom perspective optical parts. Its source applies an SVG URL filter and a CSS backdrop filter to an HTML warp layer. [Source](https://github.com/rdev/liquid-glass-react/blob/master/src/index.tsx) | The project's own README says Safari and Firefox do not show displacement. [Compatibility warning](https://github.com/rdev/liquid-glass-react#readme) This removes the defining effect in macOS Tauri. | MIT; 16 repository commits and no GitHub releases. npm `1.1.1` was last published about a year ago; the package has React/React DOM peer dependencies and no runtime dependency. [Package metadata](https://www.npmjs.com/package/liquid-glass-react?activeTab=versions) | Reject for this target. |
| [`vaso`](https://github.com/huozhi/vaso) | React 18/19 and zero runtime dependencies. It generates a canvas displacement map, but exposes a rounded rectangular HTML glass container, not arbitrary SVG plate and lens paths. | Its source sets `backdropFilter` to `url(#filter) ...`, exactly the WebKit path that currently drops reference filters. [Vaso source](https://github.com/huozhi/vaso/blob/main/src/index.tsx) | MIT, version `0.4.0`, about 47 commits. It is active enough for experimentation but cannot overcome the target engine limitation. [Package metadata](https://raw.githubusercontent.com/huozhi/vaso/main/package.json) | Reject for this target. |
| [`@ybouane/liquidglass`](https://github.com/ybouane/liquidglass) | A vanilla TypeScript API can be wrapped in React. It has refraction, chromatic aberration, Fresnel, specular, and per-element settings, but is organized around rectangular/pill/dome HTML panels and direct-child scene capture, not a single semantic SVG mark. | It rasterizes non-glass DOM through `html-to-image`/SVG `foreignObject`, injects a canvas, and runs a multi-pass WebGL pipeline. Its own docs call DOM capture expensive, state that each instance opens a WebGL context, and quote a typical 100–500ms asynchronous initialization. [Implementation and limits](https://github.com/ybouane/liquidglass#how-it-works) | Version `1.0.3`, roughly 68 commits, and still a young package. MIT is declared in `package.json` and README. [Package metadata](https://raw.githubusercontent.com/ybouane/liquidglass/main/package.json) | Technically capable, but disproportionate and structurally awkward for 29px. Consider only for a future large interactive brand hero. |
| [PixiJS](https://pixijs.com/8.x/guides/components/filters) | Strong 2D scene graph with blur, color matrix, displacement, noise, masks, and custom WebGL/WebGPU shaders. React integration would add another adapter and the plate/lens system would still be bespoke shader work. | A canvas renderer and filter passes are unnecessary for a static title-bar mark. Pixi's own guide says filters are expensive and recommends a fixed `filterArea` when possible. [PixiJS performance guide](https://pixijs.com/8.x/guides/concepts/performance-tips#filters) | Mature and active, with thousands of commits; MIT. [Official repository](https://github.com/pixijs/pixijs) | Overkill. Revisit only if the mark becomes a larger animated canvas identity. |
| [Three.js](https://threejs.org/docs/pages/MeshPhysicalMaterial.html) | Best geometric fidelity: true perspective geometry and `MeshPhysicalMaterial` parameters for transmission, thickness, IOR, attenuation, and iridescence. It would also require a camera, environment/lighting, render lifecycle, and likely a React integration layer. | Current `WebGLRenderer` requires WebGL 2. Transmission uses an additional render target; Three exposes `transmissionResolutionScale` specifically to trade quality for performance. [Three.js renderer docs](https://threejs.org/docs/pages/WebGLRenderer.html#transmissionResolutionScale) That lifecycle is not justified for 29px. | Very mature and active; MIT, with current npm releases and extensive adoption. [Official repository](https://github.com/mrdoob/three.js) [MIT license](https://github.com/mrdoob/three.js/blob/dev/LICENSE) | Overkill for runtime rendering. It remains suitable for offline high-resolution brand renders. |

## Recommended SVG construction

### Geometry

1. Define three separate front-face paths rather than reusing one identically sized plate. Keep their normals visually parallel, but vary height, width, offset, corner softness, and tint.
2. Give each plate a subtle rear-face offset and a narrow side band. The side band carries stronger tint and blur so the plate reads as thick, soft glass instead of a transparent colored sticker.
3. Replace the front circle with a perspective lens composed of a front ellipse/path, a slightly offset rear ellipse, and the connecting visible side band. Align its major/minor axes with the projected direction of the plates.
4. Draw the unfiltered beam once behind all glass. For each plate and the lens, draw a second copy of the relevant beam/background slice inside that object's clip path; this copy is the input to refraction.

### Refraction and material cues

- Use one restrained `feTurbulence -> feDisplacementMap -> feGaussianBlur` chain for the clipped optical content. `feTurbulence` supplies a low-amplitude irregular normal field, `feDisplacementMap` bends the copied beam, and a sub-pixel blur softens the sampled result. The primitives and their composability are defined by Filter Effects Level 1. [W3C Filter Effects Level 1](https://www.w3.org/TR/filter-effects-1/)
- Keep displacement under roughly one SVG view-box unit and blur well below one unit. At a 48-unit view box rendered to 29px, larger values will erase rather than enrich the beam. This is an implementation inference to validate visually, not a browser guarantee.
- Make each material distinct through its own translucent gradient, center opacity, clipped-refraction opacity, and side-band blur. Do not create separate animation loops or canvas maps.
- Use hand-authored rim gradients and short asymmetric highlight arcs as the primary surface cue. Optionally merge a very low-opacity `feSpecularLighting` result for irregular glints, but do not let it determine the silhouette at 29px.
- Simulate chromatic dispersion with tiny RGB-offset copies only where the beam crosses an edge. Full-surface rainbow fringes will read as color noise at icon size.

### Theme adaptation

Expose semantic CSS variables for:

- tile start/mid/end and tile rim;
- three independent plate tints and side-band tints;
- lens tint, rim, and inner shadow;
- beam start/mid/end, glow opacity, and focal highlight.

Light mode should use a pale cool tile but darker colored rims and a slightly darker internal beam so glass boundaries survive. Dark mode should use a deep navy tile, brighter rims, and lower white-highlight opacity to avoid a pasted-on appearance. The geometry and filter graph remain identical across themes; only semantic color and opacity variables change.

## Performance and fallback rules

- Keep the icon static. Do not create `requestAnimationFrame`, pointer tracking, DOM screenshots, or a WebGL context.
- Reuse at most one or two filter definitions and constrain their `x`, `y`, `width`, and `height` to the optical region. The W3C specification notes that displacement can require buffering proportional to its scale. [W3C displacement buffering note](https://www.w3.org/TR/filter-effects-1/#feDisplacementMapElement)
- Keep all filtered content inside the inline SVG. Do not apply reference filters to HTML, `backdrop-filter`, or SVG `foreignObject`; current WebKit issues specifically affect those cross-context paths. [WebKit backdrop reference-filter issue](https://bugs.webkit.org/show_bug.cgi?id=245510) [WebKit `foreignObject` filter issue](https://bugs.webkit.org/show_bug.cgi?id=313914)
- Preserve unfiltered fills, borders, side bands, and the base beam beneath the filtered layer. If an SVG primitive fails or is disabled, the mark must still communicate three plates, a lens, and a focused beam.

## Verification gate

Before accepting the result:

1. Inspect the icon at 29px, 58px, and the SVG's native 48-unit size; details that only work in a large preview do not count.
2. Test light and dark themes on the normal `1440 x 920` window and the minimum `1080 x 700` window.
3. Run the native Tauri application and inspect the actual WKWebView, not only the Vite browser preview.
4. Verify on the oldest supported macOS/WebKit and on the current macOS release because Tauri inherits the system engine.
5. Confirm that removing the filter layer leaves a coherent fallback and that no new runtime dependency enters the bundle.

## Decision summary

No current library satisfies all four requirements at once: WKWebView-safe refraction, arbitrary perspective plate/lens geometry, themeable per-glass materials, and a runtime cost proportionate to 29px. A small purpose-built inline SVG is the lowest-risk and highest-control option. The useful ideas from the libraries are their displacement-map, edge-dispersion, and rim-lighting techniques; those ideas can be implemented directly in the existing React component without adopting their rendering systems.
