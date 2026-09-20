# Application Worker Cutover rollback record

Recorded 2026-09-20 for
[Cut over the application to the complete default Format Worker](https://github.com/prisena/prisena/issues/322),
which requires that a source rollback plus a rebuild of the prior exact receipt
be recorded before the cutover merges.

The rollback of this cutover is an exact source revert and a rebuilt prior
artifact, never an in-process fallback. This record proves that path works and
states precisely how far the rebuilt receipt matches.

## Method

The cutover branch tip was `fabe64cb0b63b27a911c314aa863b6ec57eabfb7`; the
pre-cutover source is `main` at
`470594b098ac62057ac8190ae0c834f8db8c9223` (the #321 merge). Both builds ran on
the same machine, from the same repository path, at the same absolute location,
so `workspaceSha256` is constant by construction.

1. The `application` receipt produced from `main` on 2026-09-19 was preserved
   before any cutover build ran.
2. The working tree was reverted to `470594b` with `git switch --detach`, its
   `bun install --frozen-lockfile` dependencies restored, and the branch's
   `.scratch/format-build` cache parked so the rebuild started cold.
3. `bun run prisena:build` rebuilt the prior application.
4. The rebuilt `application` receipt was compared field by field and artifact by
   artifact against the preserved one.
5. The branch and its caches were restored.

The reproducible driver is kept with the run evidence under
`.scratch/issue-322-rollback/` (ignored, not tracked).

## Result

The rollback rebuild succeeded (`exit 0`, 7 minutes 41 seconds cold).

| Receipt field | Prior | Rebuilt | Equal |
| --- | --- | --- | --- |
| `schemaVersion` | `prisena-application-build-receipt-v2` | same | yes |
| `phase` | `application` | same | yes |
| `workspaceSha256` | `3a30f58b…` | same | yes |
| `planSha256` | `4e059020…` | same | yes |
| `sourceManifestSha256` | `67a3c463…` | same | yes |
| `identities` | startup contract, function catalog, operation contract, Worker catalog, frontend inputs | same | yes |
| `receiptId` | `9b3f1843…` | `b5f5f626…` | no |

1389 of the 1390 declared artifacts are byte-identical, including every host
binary, the complete Default Format Worker package, both helper closures and the
whole frontend bundle. Exactly one artifact differs:

```text
Contents/Resources/Assets.car
  prior   sha256 79ff121c5ed7047a4af2b5b5f6ce68a526e185a30f004d75f98b8469f3518100
  rebuilt sha256 595e95a57b88be9e63370cc2135c48cc431c01d9f7a7877029dee6fa31632f89
  bytes   1302888 in both
```

Because the receipt identity binds every artifact digest, that one difference
changes `receiptId`.

## Cause: the compiled asset catalog is not reproducible

`Assets.car` is produced by `xcrun actool` from the tracked
`src-tauri/AppIcon.icon` document, driven by `scripts/generate-app-icon.ts`.
Compiling that unchanged document twice in a row, into two fresh directories,
yields two different files of identical length:

```text
run 1 sha256 251e684518c0fa984e55dc239059c5d2aa6fe8fc5b1a1bd695fb9583d5a8aee9
run 2 f8233238f904a8d7bbb73fedb7f15e8a7dac738e5edc9f72647acc2a13cda109
```

The asset catalog compiler embeds per-run content of its own. No Prisena source,
plan input or build ordering is involved.

This is a property of the Application Build Plan introduced by #321, not of the
cutover: the same divergence appears between any two `application` builds of the
same source on the same machine. It means an `application` receipt currently
proves the host, Worker, helper and frontend artifacts exactly, and the app icon
only by size and path.

Deciding what to do about it belongs to the build plan, not to this cutover. The
options are to normalize or pin the compiler output, to declare the asset catalog
by a stable identity rather than its compiled bytes, or to accept and document
the exception in the receipt contract.

## Conclusion

The rollback path required by #322 works. Reverting the source and rebuilding
restores the prior application byte for byte apart from the compiled icon
catalog, which no build of that source can reproduce. No in-process fallback,
compatibility alias or retained legacy oracle is involved in the rollback.
