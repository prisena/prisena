# ADR-0300: Preserve HDFS file layout refusals in Storage Browser (CR-7)

- **Date:** 2026-11-23
- **Status:** Accepted for the contract under the owner's standing request to
  complete [#1078](https://github.com/prisena/prisena/issues/1078) and the
  [execution plan §5.2](../research/storage-browser-execution-plan-20261029.md#52-共享文件规则).
  [#1229](https://github.com/prisena/prisena/issues/1229) owns the contract.
  [#1220](https://github.com/prisena/prisena/issues/1220) owns the producer,
  presentation, and source-bound verification.
- **Supplements:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md)
  decision 1 and [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md)
  item 7 for these evidence values. The file layout policy comes from
  [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md)
  item 12.

An observed HDFS file can carry a specific unsupported layout while remaining
visible in a directory. The generic unsupported kind loses that distinction
between Explorer and the Open selection refusal. An entry kind and a terminal
error preserve the evidence under the existing bounded observation and Open
contracts.

## Decision

1. The v2 `BrowserEntryKind` and `BrowserErrorCode` enums each admit
   `hdfsErasureCoded` and `hdfsEncryptionZone`. The entry kinds describe
   observed files. The error codes describe the corresponding terminal Open
   selection refusals. The containing directories use the ordinary Directory
   kind.
2. Each entry keeps its existing position, identity and observed metadata.
   Admission to a supported file still requires the regular File kind and
   the existing authority checks. A live read uses its existing
   `unsupportedSource` code with the layout-specific subject.
3. The contract PR regenerates the schemas and WebView decoding together.
   Current v2 event encodings still decode. Builds that consume the two new
   values pair the Host and WebView that understand them. Existing observation
   windows, sequence rules, and resource limits apply.
