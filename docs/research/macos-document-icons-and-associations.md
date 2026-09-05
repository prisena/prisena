# macOS Document Icons and Alternate Viewer Associations

- **Status:** research input, independently reverified 2026-08-28
- **Issue:** [Research macOS Document Icons and Alternate Viewer associations](https://github.com/prisena/prisena/issues/206)
- **Source policy:** Apple documentation, pinned Tauri/Tao source, and the
  current repository only
- **Scope:** regular-file document identity, Finder/Open With registration,
  native open delivery, and the boundary that still requires a disposable
  macOS spike; no production association or icon asset is implemented here

## Question

How can Prisena supply a distinct macOS document identity for each currently
supported local file format, register as a read-only secondary opener, and
receive Finder/Open With launches without bypassing its Window-owned Workbench
model? Which facts are established by Apple and the pinned Tauri stack, and
which behaviors still require an isolated native experiment?

## Resolution

Four document identities cover the five currently admitted regular-file
extensions:

| Prisena document identity | Extensions | UTI evidence | Association |
| --- | --- | --- | --- |
| Apache Parquet | `.parquet`, `.pq` | Host extension lookup was dynamic; no Apple-provided type was resolved | One document type and one icon shared by both aliases |
| Apache ORC | `.orc` | Host extension lookup was dynamic; no Apple-provided type was resolved | One document type and one icon |
| Apache Avro OCF | `.avro` | Host extension lookup was dynamic; no Apple-provided type was resolved | One document type and one icon |
| CSV | `.csv` | Host extension lookup was dynamic, but Apple separately declares `public.comma-separated-values-text` | One document type and one icon |

The current repository's Workspace discovery independently classifies exactly
those extensions. Its picker labels and filters match them except that the
macOS Avro picker deliberately omits an extension filter, leaving the decoder
to validate the selected file. All four kernel Open paths reject non-regular
files. Paimon is opened as a table directory through a folder picker and is
deliberately outside this document-association set.
[current pickers](../../src-tauri/src/lib.rs#L547-L714),
[current Workspace candidate classification](../../crates/prisena-core/src/workspace_root.rs#L3225-L3250),
[Parquet regular-file admission](../../crates/prisena-parquet/src/lib.rs#L868-L879),
[ORC, Avro, and CSV regular-file admission](../../crates/prisena-core/src/lib.rs#L4860-L5095)

The established platform and toolchain conclusions are:

1. Each format can have a separate `CFBundleDocumentTypes` dictionary and a
   separate `CFBundleTypeIconFile`; `.parquet` and `.pq` belong to the same
   dictionary because they are one document identity.
   [Apple `CFBundleDocumentTypes`](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes),
   [Apple `CFBundleTypeIconFile`](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes/cfbundletypeiconfile)
2. `CFBundleTypeRole = Viewer` truthfully declares read-and-present capability
   without edit/save capability. `LSHandlerRank = Alternate` ranks Prisena as a
   secondary viewer below `Owner` and `Default`; it does not itself promise
   what Finder will choose when no better handler exists.
   [Apple document roles and handler rank](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/20001431-101685),
   [Apple `LSHandlerRank`](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes/lshandlerrank)
3. CSV references Apple's declared UTI and must not redeclare it. Parquet, ORC,
   and Avro require imported declarations only after their exact identifiers
   and tag specifications are fixed. They must not use Tauri's exported-type
   convenience merely because the system lacks built-in declarations.
   [Apple defining file and data types](https://developer.apple.com/documentation/uniformtypeidentifiers/defining-file-and-data-types-for-your-app),
   [Apple imported declarations](https://developer.apple.com/documentation/bundleresources/information-property-list/utimportedtypedeclarations),
   [Apple CSV type](https://developer.apple.com/documentation/uniformtypeidentifiers/uttypecommaseparatedtext)
4. Explicit multi-representation `.icns` resources are a supported document
   icon path. Apple's newer `UTTypeIcons` dictionary is another supported path
   that lets the system composite a standard folded-corner icon. Research does
   not choose between them; the visual/toolchain spike must compare them.
   [Apple document icon rules](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/TP40009249-SW9),
   [Apple `UTTypeIcons`](https://developer.apple.com/documentation/bundleresources/information-property-list/utimportedtypedeclarations/uttypeicons)
5. Tauri CLI 2.11.4 cannot generate a per-document icon or an imported UTI
   declaration. Its `fileAssociations` schema generates document dictionaries
   and optional **exported** declarations only. A complete tracked/generated
   `src-tauri/Info.plist` fragment and copied resources are therefore required
   unless a later Tauri upgrade proves a different capability.
   [Tauri CLI 2.11.4 `FileAssociation`](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-utils/src/config.rs#L1185-L1273),
   [Tauri CLI 2.11.4 plist generator](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-utils/src/config.rs#L1302-L1412)
6. Finder/AppKit open delivery reaches the pinned stack as
   `tauri::RunEvent::Opened { urls }`. Prisena currently ends with the
   convenience `Builder::run`, whose user event callback is empty, so the app
   has no implementation that consumes those URLs.
   [Tauri 2.11.5 `RunEvent`](https://github.com/tauri-apps/tauri/blob/tauri-v2.11.5/crates/tauri/src/app.rs#L220-L260),
   [Tauri 2.11.5 convenience run](https://github.com/tauri-apps/tauri/blob/tauri-v2.11.5/crates/tauri/src/app.rs#L2445-L2451),
   [current Prisena run call](../../src-tauri/src/lib.rs#L1430-L1437)
7. Directory-backed targets are not document packages in the current product.
   Prisena must declare neither `com.apple.package` conformance nor the legacy
   `LSTypeIsPackage` flag for Paimon, Iceberg, Hudi, Delta, LanceDB, or ordinary
   directories. Finder remains their directory browser.

These points establish feasibility and the implementation seam. They do **not**
prove the effective Finder icon, Launch Services ranking/cache behavior,
cold-start delivery, batch ordering, duplicate handling, or multi-Window
routing. Those remain native-spike gates.

## Apple declaration contract

### Four document entries, five extension tags

`CFBundleDocumentTypes` is an array of dictionaries describing document types
an app can open. A dictionary may supply a display name, an icon resource, the
app's role and rank, and one or more UTIs in `LSItemContentTypes`.
[Apple document-type schema](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes)

For current macOS, `LSItemContentTypes` is the authoritative type relationship.
When present, it takes precedence over the legacy
`CFBundleTypeExtensions`, `CFBundleTypeMIMETypes`, and
`CFBundleTypeOSTypes` keys. Extension tags for a custom type belong in its
`UTTypeTagSpecification`; duplicating them in `CFBundleTypeExtensions` is only
legacy metadata and is not the modern binding mechanism.
[Apple Information Property List Key Reference](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/20001431-101685)

A later implementation should therefore generate four document dictionaries,
not five. The Parquet dictionary's referenced content-type set must collectively
cover both `parquet` and `pq`; if no canonical owner publishes a UTI, one
Prisena-specific imported type may carry both tags. ORC, Avro, and CSV each have
one document dictionary. Exact identifier values and Parquet UTI cardinality
are not invented by this research.

An illustrative document entry is:

```xml
<key>CFBundleDocumentTypes</key>
<array>
  <dict>
    <key>CFBundleTypeName</key>
    <string>Apache Parquet</string>
    <key>CFBundleTypeIconFile</key>
    <string>Prisena-Parquet</string>
    <key>CFBundleTypeRole</key>
    <string>Viewer</string>
    <key>LSHandlerRank</key>
    <string>Alternate</string>
    <key>LSItemContentTypes</key>
    <array>
      <string>PLACEHOLDER-PARQUET-UTI</string>
    </array>
  </dict>
</array>
```

The placeholder is intentionally not an implementation value.

### Viewer and Alternate state different things

`Viewer` is a capability statement: the app can read and present the type but
cannot manipulate or save it. `Alternate` is a ranking statement: the app is a
secondary viewer, ordered below `Owner` and `Default`. Apple documents
`Default` as the value used when rank is omitted, so the rank must be explicit.
[Apple document roles](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/20001431-101685),
[Apple handler-rank values](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes/lshandlerrank)

An explicit user binding for one file, or for its whole type through Finder's
Change All action, takes precedence over implicit selection. Without an
explicit binding, Launch Services chooses from registered candidates; Apple
reserves the right to change the implicit criteria.
[Apple user-specified bindings and preferred applications](https://developer.apple.com/library/archive/documentation/Carbon/Conceptual/LaunchServicesConcepts/LSCConcepts/LSCConcepts.html#//apple_ref/doc/uid/TP30000998-CH202-SW7)

The same Launch Services document-binding operation is used when macOS needs
the best icon, kind string, or opening app. Consequently it is safe to claim
that Prisena **supplies** distinct document icons, but not that installing an
Alternate viewer globally replaces every matching Finder icon. Which icon is
effective in each competing-handler state is an empirical acceptance gate.
[Apple preferred-application binding](https://developer.apple.com/library/archive/documentation/Carbon/Conceptual/LaunchServicesConcepts/LSCConcepts/LSCConcepts.html#//apple_ref/doc/uid/TP30000998-CH202-SW8)

### Imported and exported type ownership

Apple distinguishes type ownership from type support:

- Export a type only when the app is the canonical source of information for
  it.
- Import a type when the app supports a type another app defines, or supports a
  proprietary type the system does not declare.
- When another owner already defines a type, import the owner's exact
  identifier rather than inventing another.
- When using a type supplied by the Uniform Type Identifiers framework, do not
  redeclare it.

[Apple defining file and data types](https://developer.apple.com/documentation/uniformtypeidentifiers/defining-file-and-data-types-for-your-app)

On the reviewed host, `UTType(filenameExtension:)` returned an undeclared
dynamic identifier for all five extensions. Apple's explicit CSV constant was
still declared and public:

```text
macOS 26.5.2 (25F84), Xcode 26.4 (17E192)
parquet  dyn.ah62d4rv4ge81a2pwsf40n7a  declared=false  dynamic=true
pq       dyn.ah62d4rv4ge81a6k           declared=false  dynamic=true
orc      dyn.ah62d4rv4ge8086xd          declared=false  dynamic=true
avro     dyn.ah62d4rv4ge80c7xwr6        declared=false  dynamic=true
csv      dyn.ah62d4rv4ge80g650           declared=false  dynamic=true
UTType.commaSeparatedText = public.comma-separated-values-text
                           declared=true public=true preferredExtension=csv
```

This host observation is not a clean-machine registry survey. It proves only
that extension inference is not a stable declaration strategy. The spike must
decide the three binary-format identities' identifier set by checking
first-party ownership and a disposable clean system. If no owner publishes a
canonical identifier, Prisena needs one unique reverse-DNS identifier per
binary document identity in
`UTImportedTypeDeclarations`, conforming at minimum to `public.data` and
carrying their filename-extension tags. CSV needs no imported declaration.

Apple further recommends document conformance to `public.content` for AirDrop
sharing and permits more specific functional conformance such as
`public.database`. Whether those additional conformances truthfully fit these
analytics formats is a later declaration decision, not settled here.

## Document icon resources

### Explicit `.icns`

`CFBundleTypeIconFile` names the `.icns` resource associated with one macOS
document type. If the plist omits the filename extension, macOS looks for the
same name with `.icns` in the bundle's main resources directory. An `.icns`
file contains multiple representations of the same icon.
[Apple document icons](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/TP40009249-SW9)

Apple's iconset convention provides standard and `@2x` representations at 16,
32, 128, 256, and 512 points:

```text
icon_16x16.png             icon_16x16@2x.png
icon_32x32.png             icon_32x32@2x.png
icon_128x128.png           icon_128x128@2x.png
icon_256x256.png           icon_256x256@2x.png
icon_512x512.png           icon_512x512@2x.png
```

```bash
xcrun iconutil --convert icns --output Prisena-Parquet.icns \
  Prisena-Parquet.iconset
```

The same pixel dimensions at different point sizes can need different optical
treatment; the design system must not assume that one master merely scaled ten
times is acceptable.
[Apple High Resolution Guidelines](https://developer.apple.com/library/archive/documentation/GraphicsAnimation/Conceptual/HighResolutionOSX/Optimizing/Optimizing.html#//apple_ref/doc/uid/TP40012302-CH7-SW14)

Names such as `Prisena-Parquet.icns`, `Prisena-Orc.icns`,
`Prisena-Avro.icns`, and `Prisena-Csv.icns` illustrate the required one-resource
per-document mapping. The Semantic Mark Registry must own the eventual names;
this research does not freeze them and no such production assets exist today.

### System-composited `UTTypeIcons`

Since macOS 11, imported and exported type declarations may contain
`UTTypeIcons`. Apple says the system can layer any combination of an asset
catalog background fill, badge image, and text label onto the standard
folded-corner document shape. Omitted subkeys fall back to no custom fill, the
app icon as badge, and the extension as label.
[Apple imported-type `UTTypeIcons`](https://developer.apple.com/documentation/bundleresources/information-property-list/utimportedtypedeclarations/uttypeicons)

This route may fit the desired common document silhouette better than four
hand-authored `.icns` files and their optical renditions, but the current Tauri
generator supports neither imported declarations nor `UTTypeIcons`. The spike
must compare:

- small-size legibility and appearance fidelity;
- light/dark behavior;
- asset-catalog build and Tauri bundling reproducibility;
- effective Finder behavior when Prisena is Alternate versus effective
  handler; and
- whether the type-level icon metadata affects other apps' declarations in an
  undesirable way.

Research therefore leaves the delivery choice open. It does not label the
explicit `.icns` path or the system-composited path as accepted V1.

## What the pinned Tauri stack does

### Version evidence

The current lockfiles resolve:

- `@tauri-apps/cli` / `tauri-cli` 2.11.4;
- Rust `tauri` 2.11.5;
- `tauri-runtime-wry` 2.11.4;
- `tao` 0.35.3; and
- `tauri-utils` 2.9.3 in the Rust application graph.

[JavaScript lockfile](../../bun.lock#L291-L297),
[Tao and Tauri lock entries](../../Cargo.lock#L6425-L6485),
[runtime and utilities lock entries](../../Cargo.lock#L6678-L6710)

`bunx tauri -V` also reported `tauri-cli 2.11.4` during this review.

### `fileAssociations` generation limits

At CLI 2.11.4, `FileAssociation` exposes extensions, optional content types,
name, role, rank, MIME type, and one optional **exported** type. It exposes no
per-document icon, imported declaration, `UTTypeIcons`, or legacy
`LSTypeIsPackage` field.
[Tauri CLI 2.11.4 configuration source](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-utils/src/config.rs#L1185-L1273)

The absence of `LSTypeIsPackage` is not itself a modern package blocker:
Apple ignores that legacy key when `LSItemContentTypes` is present, while an
exported custom package can be expressed by Tauri's `conformsTo` field using
`com.apple.package`. Prisena's blocker is different: its current directory
targets must not be packages at all, and the foreign binary formats need
imported—not exported—declarations.

The generator emits optional `UTExportedTypeDeclarations` and
`CFBundleDocumentTypes`. Its document dictionaries contain extensions,
inferred/explicit content types, name, role, and rank; they contain no document
icon key.
[Tauri CLI 2.11.4 plist generator](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-utils/src/config.rs#L1302-L1412)

Its extension and MIME inference tables contain none of `parquet`, `pq`, `orc`,
`avro`, or `csv`. Listing only extensions would therefore produce no
`LSItemContentTypes`; explicit type identifiers are required.
[Tauri CLI 2.11.4 inference tables](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-utils/src/config.rs#L1415-L1480)

### User plist merge behavior

The macOS bundler inserts generated file associations first, then inserts every
top-level key from the configured user plist. Inserting a duplicate key replaces
the complete value; arrays and nested dictionaries are not deep-merged.
[Tauri CLI 2.11.4 macOS plist assembly](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-bundler/src/bundle/macos/app.rs#L212-L365)

The current `src-tauri/Info.plist` is valid and contains only the app-level
`CFBundleIconFile` and `CFBundleIconName`. `tauri.conf.json` contains no
`fileAssociations`; it maps generated `Assets.car` into resources and declares
the app-level `AppIcon.icns`. The generated `src-tauri/icons/` directory is
ignored and was absent before running the icon generator during this review.
[current plist](../../src-tauri/Info.plist),
[current bundle configuration](../../src-tauri/tauri.conf.json#L35-L47),
[current ignored generated icons](../../.gitignore#L51)

A later implementation should have the Semantic Mark compiler generate or
validate one complete association projection: four `CFBundleDocumentTypes`, an
imported declaration for each required binary content type not supplied by the
deployment platform, and the chosen icon metadata/resources. When another
canonical owner publishes an identifier, Prisena's imported declaration must
reuse it. When no owner does, the minimal mapping is three imported types, one
per binary document identity. The implementation should keep
`bundle.fileAssociations` absent unless it becomes the single expressive
source; otherwise the two arrays look additive in source but replace each other
at bundle assembly.

The acceptance gate is the final `.app/Contents/Info.plist` and
`Contents/Resources`, not source configuration alone.

## Finder/Open With delivery

AppKit calls `application:openURLs:` when an application is asked to open one or
more URL resources. Apple explicitly says the list may include documents
declared through `CFBundleDocumentTypes` even when the app has no associated
`NSDocument` class.
[Apple `NSApplicationDelegate.application(_:open:)`](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/application%28_%3Aopen%3A%29)

The pinned stack forwards that callback as follows:

1. Tao 0.35.3 installs `application:openURLs:`, parses each `NSURL`, and calls
   `AppState::open_urls` with `Event::Opened`.
   [Tao delegate registration and forwarding](https://github.com/tauri-apps/tao/blob/tao-v0.35.3/src/platform_impl/macos/app_delegate.rs#L58-L68),
   [Tao URL conversion](https://github.com/tauri-apps/tao/blob/tao-v0.35.3/src/platform_impl/macos/app_delegate.rs#L137-L147)
2. `tauri-runtime-wry` 2.11.4 maps it to runtime `RunEvent::Opened`.
   [runtime mapping](https://github.com/tauri-apps/tauri/blob/tauri-runtime-wry-v2.11.4/crates/tauri-runtime-wry/src/lib.rs#L4386-L4389)
3. Rust `tauri` 2.11.5 exposes `RunEvent::Opened { urls: Vec<Url> }`.
   [Tauri `RunEvent`](https://github.com/tauri-apps/tauri/blob/tauri-v2.11.5/crates/tauri/src/app.rs#L220-L260)

Prisena currently calls `.run(tauri::generate_context!())`. That convenience
method builds the app and runs it with `|_, _| {}`. No Prisena code consumes an
`Opened` event today. An implementation must build the app and supply an
explicit `App::run` callback; ordinary macOS document delivery does not require
a file-association plugin.
[current lifecycle call](../../src-tauri/src/lib.rs#L1430-L1437),
[Tauri convenience implementation](https://github.com/tauri-apps/tauri/blob/tauri-v2.11.5/crates/tauri/src/app.rs#L2445-L2451)

### Window ownership remains unresolved

`RunEvent::Opened` is application-level and carries only a vector of URLs. It
contains no Prisena Window label. Current shell commands derive the Workbench
from the invoking `WebviewWindow`, so blindly sending a path to an arbitrary
renderer would weaken the existing authority boundary.
[Tauri event payload](https://github.com/tauri-apps/tauri/blob/tauri-v2.11.5/crates/tauri/src/app.rs#L244-L253),
[Prisena caller-owned Workbench](../../src-tauri/src/window_runtime.rs#L79-L98)

Tao 0.35.3's `AppState::open_urls` passes the event directly to the currently
installed callback; unlike events submitted through Tao's queue functions,
this path has no explicit pre-callback buffer. That source detail does not prove
that macOS can arrive too early, but it makes cold-launch ordering a correctness
gate rather than a presentation detail.
[Tao handler and open path](https://github.com/tauri-apps/tao/blob/tao-v0.35.3/src/platform_impl/macos/app_state.rs#L203-L211),
[Tao `open_urls`](https://github.com/tauri-apps/tao/blob/tao-v0.35.3/src/platform_impl/macos/app_state.rs#L309-L311)

The later implementation needs a native-owned buffering and routing seam, but
this research does not choose its exact policy. The spike must provide evidence
for all choices that would otherwise be guesses:

- whether a cold-launch open event reaches the Tauri callback before, during,
  or after the main WebView becomes ready;
- whether one Finder multi-selection remains one ordered vector;
- which live Window receives a warm event, and what happens when none exists;
- whether repeated opens focus an exact existing Session/Tab or create a fresh
  revision-bound Session;
- how mixed valid and invalid items report independent failures;
- how an incoming batch interacts with the one foreground Open Attempt per
  Window; and
- how focus changes during event delivery affect routing.

Any accepted implementation must still enforce these repository invariants:

- accept only native `file:` URLs that convert to local paths;
- admit only the four recognized regular-file formats;
- use the existing format-specific kernel Open paths and Open Attempt
  lifecycle;
- never infer or replace a Workspace Root from the file's parent directory;
- never expose a generic renderer-supplied arbitrary-path command; and
- preserve one-Workbench-per-Window ownership.

The previously suggested “most recently focused Window, otherwise main” rule is
not an Apple or Tauri fact and is intentionally not resolved by this ticket.

## Directory and package boundary

Apple's modern rule is type conformance: a stored document type must conform to
`public.data` or `com.apple.package` so Finder can represent it. A package type
uses `com.apple.package`; Finder then presents the directory as one file-like
document. The legacy `LSTypeIsPackage` Boolean similarly says a bundle directory
is treated as a file, but Apple says that key is ignored when
`LSItemContentTypes` is present.
[Apple defining file and data types](https://developer.apple.com/documentation/uniformtypeidentifiers/defining-file-and-data-types-for-your-app),
[Apple document packages](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/DocumentPackages/DocumentPackages.html),
[Apple `LSTypeIsPackage`](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html#//apple_ref/doc/uid/20001431-101685)

Launch Services otherwise treats a file-system folder as a document whose
preferred application is Finder. Current Paimon targets are recognized by
inspecting directory contents, not by a stable filename extension, and Prisena
still needs users to browse them as directories.
[Apple folder binding rule](https://developer.apple.com/library/archive/documentation/Carbon/Conceptual/LaunchServicesConcepts/LSCConcepts/LSCConcepts.html#//apple_ref/doc/uid/TP30000998-CH202-SW8)

Therefore the current association projection must contain:

- no `LSTypeIsPackage` key;
- no imported/exported UTI conforming to `com.apple.package`;
- no Paimon, Iceberg, Hudi, Delta, or LanceDB directory identity; and
- no Velox, LevelDB, or RocksDB engine/store identity masquerading as a file.

Those identities remain in-application Target Icons until a future adapter and
product decision define a genuine system-open contract.

## Required reproducible macOS spike

Apple documents the plist schema, but it explicitly leaves implicit binding
selection changeable. Source inspection also cannot prove Launch Services
cache behavior, effective Finder artwork, or cold-launch event timing.

Run the spike in a disposable macOS user account or VM. Use unique bundle and
test-UTI identifiers, disposable fixtures, and a competing control app. Do not
reset the developer account's whole Launch Services database and do not change
its default handlers.

Apple's documented `LSRegisterURL(..., true)` may be used to update the
disposable app registration after a bundle change; the `true` parameter forces
registered information to update even when its modification date did not.
[Apple `LSRegisterURL`](https://developer.apple.com/documentation/coreservices/1446350-lsregisterurl)

### Inputs

- Four unmistakable document identities for `.parquet`/`.pq`, `.orc`,
  `.avro`, and `.csv`, all declared `Viewer + Alternate`.
- One control build using explicit `.icns`, and one using `UTTypeIcons` if the
  Tauri/asset-catalog spike can package it reproducibly.
- A fixture for each of the five extensions and a multi-selection of at least
  three files.
- A competing app claiming one unique test UTI at `Owner` or `Default`, with
  Prisena-spike claiming the same type at `Alternate`.
- A unique-test-extension pass for deterministic mechanics, followed by a
  clean-user pass over the five real extensions.

### Static bundle gates

1. `plutil -lint` succeeds for the source and final bundle plists.
2. The final `Contents/Info.plist` has exactly four current document
   dictionaries, with the expected UTI set, icon metadata, `Viewer`, and
   `Alternate`.
3. The Parquet document dictionary and its referenced type declarations cover
   both `parquet` and `pq`; no fifth Parquet-alias document dictionary exists.
4. CSV references `public.comma-separated-values-text` and is not redeclared.
5. The final `Contents/Resources` contains every selected icon/asset-catalog
   resource. For the `.icns` lane, convert each file back to an iconset with
   `iconutil --convert iconset` and verify all expected representations.
6. Neither the plist nor UTI declarations contain package semantics or future
   directory/engine/store targets.

### Launch Services and Finder matrix

Record the candidate set and suitability order with
`NSWorkspace.urlsForApplications(toOpen:)`, the effective opener with
`NSWorkspace.urlForApplication(toOpen:)`, and the effective file icon with
`NSWorkspace.icon(forFile:)`. Apple documents the candidate result as
suitability-sorted, best match first.
[Apple suitable-app query](https://developer.apple.com/documentation/appkit/nsworkspace/urlsforapplications%28toopen%3A%29-ualk),
[Apple effective-app query](https://developer.apple.com/documentation/appkit/nsworkspace/urlforapplication%28toopen%3A%29-7qkzf),
[Apple file-icon query](https://developer.apple.com/documentation/appkit/nsworkspace/icon%28forfile%3A%29)

Also capture Finder list/icon views, Open With membership, and a native event
log containing an opaque sequence plus URL basename only.

| Scenario | Evidence required |
| --- | --- |
| Prisena-spike is the only registered Alternate | Candidate membership, effective opener, effective icon, Open With entry |
| Competing Owner/Default plus Prisena Alternate | Prisena remains a candidate; record whether default and icon remain with the competing app |
| Explicit per-file binding to Prisena | Opener and icon before/after without assuming the result |
| Type-wide Change All binding to Prisena | Opener and icon before/after |
| Updated icon, same bundle identifier | Forced reregistration result without database reset |
| Cold Finder open | Every URL reaches native code exactly once; readiness order is recorded |
| Warm Finder open | Existing process receives URLs; destination-Window evidence is recorded |
| Finder multi-select Open | Vector grouping/order and per-item outcomes are recorded |
| Repeated same-file open | Focus-versus-fresh-Session behavior and duplicate count are recorded |
| Mixed file/non-file/directory/unsupported URLs | Invalid items cannot create arbitrary path authority or erase valid siblings |
| Two live Prisena Windows | Exactly one documented native routing result, without relying on renderer selection |
| Ordinary and Paimon directories | Finder remains the preferred directory browser; Prisena is not a package handler |

### Acceptance threshold

The association design is implementation-ready only when the spike proves:

- all four document identities are distinct and both Parquet extensions share
  one identity;
- each chosen icon path is reproducibly present in the final bundle and legible
  at Finder-relevant sizes;
- `Viewer + Alternate` leaves an existing competing Owner/Default and explicit
  user bindings intact in the tested clean environment;
- product wording preserves the limitation that installation does not promise
  a global Finder re-skin;
- cold, warm, repeated, and batched launches lose or duplicate no URL;
- the chosen native routing policy preserves Window-owned Workbench authority;
  and
- ordinary and table directories remain unclaimed.

## Handoff: settled versus open

Settled by first-party source and current-repository evidence:

- four document identities cover five regular-file extensions;
- use `Viewer + Alternate` explicitly;
- CSV uses Apple's public UTI without redeclaration;
- non-system foreign types are imported, never exported merely for
  convenience;
- Tauri CLI 2.11.4 cannot generate the required complete plist;
- the user plist replaces duplicate top-level generated arrays;
- Tauri 2.11.5 exposes `RunEvent::Opened`, while current Prisena does not
  consume it; and
- current directory-backed targets are not macOS packages.

Still open until the isolated spike or a later product decision:

- the exact Parquet, ORC, and Avro imported identifiers;
- `.icns` versus `UTTypeIcons` delivery;
- the effective Finder icon and opener in every handler/binding state;
- Launch Services reregistration/cache behavior;
- cold-start ordering and event grouping; and
- the native multi-Window, repeat-open, and failure-routing policy.

No final icon asset, association plist, native event handler, routing queue, or
Finder acceptance result exists as a consequence of this research alone.
