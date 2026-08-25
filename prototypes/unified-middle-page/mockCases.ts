// PROTOTYPE / THROWAWAY. Static in-memory design evidence only — no native
// bridge, decoder, source, or remote request. Five cases prove that one page
// grammar expresses every target kind plus a query Run.

import type { InspectionCase } from "./evidenceModel";

const MOCK_WARNING =
  "PROTOTYPE / Browser Mock only. No native source, decoder, planner, or remote request was used.";

// ---------------------------------------------------------------------------
// Case 1 — Parquet file: the deepest containment chain
// file → row group → column chunk → page
// ---------------------------------------------------------------------------

const parquetCase: InspectionCase = {
  id: "parquet",
  tabLabel: "events_2026q3.parquet",
  icon: "parquet",
  statusLine: "512.4 MiB · rev fp-8c21",
  rootId: "pq-file",
  pages: {
    "pq-file": {
      id: "pq-file",
      tone: "file",
      icon: "parquet",
      kindLabel: "Parquet file · bound revision",
      name: "events_2026q3.parquet",
      address: "/Browser Mock/warehouse/events_2026q3.parquet · rev fp-8c21",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "1,204,981" },
        { id: "rgs", icon: "rowGroup", tone: "unit", label: "Row groups", value: "320", drill: "pq-rg-0" },
        { id: "cols", icon: "schema", tone: "schema", label: "Leaf columns", value: "18" },
        { id: "size", icon: "evidence", tone: "file", label: "Compressed", value: "486.2 MiB", of: "of 512.4 MiB stored" },
      ],
      sections: [
        {
          id: "schema",
          tone: "schema",
          icon: "schema",
          title: "Schema",
          question: "What shape does one row take?",
          coverage: { status: "complete", retained: 18 },
          provenance: "decoderNative",
          body: {
            kind: "fields",
            fields: [
              { name: "event_id", type: "INT64", detail: "id", marks: ["REQUIRED"] },
              { name: "occurred_at", type: "INT64 · TIMESTAMP(µs)", marks: ["REQUIRED"] },
              { name: "region", type: "BYTE_ARRAY · STRING" },
              {
                name: "payload",
                type: "group",
                children: [
                  { name: "kind", type: "BYTE_ARRAY · ENUM" },
                  { name: "value", type: "DOUBLE" },
                  { name: "attributes", type: "group · MAP", children: [
                    { name: "key", type: "BYTE_ARRAY · STRING", marks: ["REQUIRED"] },
                    { name: "value", type: "BYTE_ARRAY · STRING" },
                  ] },
                ],
              },
              { name: "ingest_batch", type: "INT32" },
            ],
          },
        },
        {
          id: "row-groups",
          tone: "unit",
          icon: "rowGroup",
          title: "Row groups",
          question: "How are rows physically chunked?",
          coverage: { status: "window", offset: 0, limit: 100, total: 320 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "unit",
            columns: [
              { key: "ordinal", label: "Ordinal" },
              { key: "rows", label: "Rows", align: "right" },
              { key: "compressed", label: "Compressed", align: "right" },
              { key: "ratio", label: "Ratio", align: "right" },
            ],
            rows: [
              { id: "rg0", cells: ["0", "4,096", "1.6 MiB", "1.5×"], drill: "pq-rg-0" },
              { id: "rg1", cells: ["1", "4,096", "1.7 MiB", "1.4×"], drill: "pq-rg-1" },
              { id: "rg2", cells: ["2", "4,096", "1.5 MiB", "1.6×"] },
              { id: "rg3", cells: ["3", "4,096", "1.8 MiB", "1.3×"] },
            ],
          },
        },
        {
          id: "codec",
          tone: "slice",
          icon: "columnChunk",
          title: "Encodings & compression",
          coverage: { status: "complete", retained: 18 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Codec summary", value: "ZSTD ×14 · SNAPPY ×4", rank: "lead" },
                  { term: "Value encodings", value: "PLAIN, RLE_DICTIONARY", kind: "code" },
                  { term: "Dictionary pages", value: "302 of 320 row groups", rank: "support" },
                ],
              },
            ],
          },
        },
        {
          id: "indexes",
          tone: "file",
          icon: "pageIndex",
          title: "Integrity indexes",
          question: "Which pruning structures exist?",
          coverage: { status: "complete", retained: 3 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Column index", value: "Loaded", kind: "status-ok" },
                  { term: "Offset index", value: "Loaded", kind: "status-ok" },
                  { term: "Bloom filter", value: "Not present in this file", kind: "missing" },
                ],
              },
            ],
          },
        },
      ],
      boundary: {
        reads: [
          { term: "Footer read", value: "128.0 KiB", rank: "support" },
          { term: "Metadata decode", value: "18 ms", rank: "trace" },
        ],
        warnings: [MOCK_WARNING],
      },
      children: ["pq-rg-0", "pq-rg-1"],
      childrenLabel: "Row groups · 2 of 320 retained",
    },
    "pq-rg-0": {
      id: "pq-rg-0",
      tone: "unit",
      icon: "rowGroup",
      kindLabel: "Row group",
      name: "Row group 0",
      address: "events_2026q3.parquet · ordinal 0 · offset 0x0004",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "4,096" },
        { id: "size", icon: "evidence", tone: "unit", label: "Compressed", value: "1.6 MiB", of: "of 2.4 MiB stored" },
        { id: "chunks", icon: "columnChunk", tone: "slice", label: "Column chunks", value: "18", drill: "pq-cc-payload" },
      ],
      sections: [
        {
          id: "storage",
          tone: "unit",
          icon: "evidence",
          title: "Storage account",
          coverage: { status: "complete", retained: 6 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Total byte size", value: "2.4 MiB", rank: "lead", magnitude: { value: 2_516_582, of: 537_395_200 } },
                  { term: "Byte offset", value: "0x0000_0004", kind: "code" },
                  { term: "Sort key", value: "occurred_at ASC", rank: "support" },
                  { term: "Index coverage", value: "18 of 18 chunks", rank: "support" },
                ],
              },
            ],
          },
        },
        {
          id: "chunks",
          tone: "slice",
          icon: "columnChunk",
          title: "Column chunks",
          question: "How does each column land in this group?",
          coverage: { status: "complete", retained: 18 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "slice",
            columns: [
              { key: "path", label: "Column path" },
              { key: "codec", label: "Codec" },
              { key: "values", label: "Values", align: "right" },
              { key: "compressed", label: "Compressed", align: "right" },
            ],
            rows: [
              { id: "cc0", cells: ["event_id", "ZSTD", "4,096", "212.4 KiB"] },
              { id: "cc1", cells: ["occurred_at", "ZSTD", "4,096", "188.9 KiB"] },
              { id: "cc2", cells: ["payload.value", "ZSTD", "4,096", "402.1 KiB"], drill: "pq-cc-payload" },
              { id: "cc3", cells: ["region", "SNAPPY", "4,096", "61.0 KiB"] },
            ],
          },
        },
      ],
      children: ["pq-cc-payload"],
      childrenLabel: "Column chunks · 1 of 18 retained",
    },
    "pq-rg-1": {
      id: "pq-rg-1",
      tone: "unit",
      icon: "rowGroup",
      kindLabel: "Row group",
      name: "Row group 1",
      address: "events_2026q3.parquet · ordinal 1 · offset 0x0026_6668",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "4,096" },
        { id: "size", icon: "evidence", tone: "unit", label: "Compressed", value: "1.7 MiB", of: "of 2.4 MiB stored" },
        { id: "chunks", icon: "columnChunk", tone: "slice", label: "Column chunks", value: "18" },
      ],
      sections: [
        {
          id: "storage",
          tone: "unit",
          icon: "evidence",
          title: "Storage account",
          coverage: { status: "complete", retained: 4 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Total byte size", value: "2.4 MiB", rank: "lead" },
                  { term: "Byte offset", value: "0x0026_6668", kind: "code" },
                  { term: "Sort key", value: "occurred_at ASC", rank: "support" },
                ],
              },
            ],
          },
        },
      ],
    },
    "pq-cc-payload": {
      id: "pq-cc-payload",
      tone: "slice",
      icon: "columnChunk",
      kindLabel: "Column chunk",
      name: "payload.value",
      address: "Row group 0 · leaf 12 · ZSTD",
      claims: [
        { id: "values", icon: "results", tone: "data", label: "Values", value: "4,096" },
        { id: "nulls", icon: "error", tone: "slice", label: "Nulls", value: "12" },
        { id: "pages", icon: "page", tone: "page", label: "Pages", value: "5", drill: "pq-page-0" },
      ],
      sections: [
        {
          id: "stats",
          tone: "slice",
          icon: "evidence",
          title: "Statistics",
          question: "What value range does this chunk admit?",
          coverage: { status: "complete", retained: 5 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Minimum", value: "0.0004", kind: "code", rank: "lead" },
                  { term: "Maximum", value: "9,981.22", kind: "code", rank: "lead" },
                  { term: "Column index", value: "Loaded", kind: "status-ok" },
                  { term: "Offset index", value: "Loaded", kind: "status-ok" },
                  { term: "Bloom filter", value: "Not present", kind: "missing" },
                ],
              },
            ],
          },
        },
        {
          id: "pages",
          tone: "page",
          icon: "page",
          title: "Pages",
          coverage: { status: "window", offset: 0, limit: 3, total: 5 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "page",
            columns: [
              { key: "ordinal", label: "Ordinal" },
              { key: "kind", label: "Kind" },
              { key: "values", label: "Values", align: "right" },
              { key: "stored", label: "Stored", align: "right" },
            ],
            rows: [
              { id: "p0", cells: ["0", "dictionary", "1,024", "18.2 KiB"] },
              { id: "p1", cells: ["1", "data v2", "2,048", "196.4 KiB"], drill: "pq-page-0" },
              { id: "p2", cells: ["2", "data v2", "2,048", "187.5 KiB"] },
            ],
          },
        },
      ],
      children: ["pq-page-0"],
      childrenLabel: "Pages · 1 of 5 retained",
    },
    "pq-page-0": {
      id: "pq-page-0",
      tone: "page",
      icon: "pageData",
      kindLabel: "Data page v2",
      name: "Page 1",
      address: "payload.value · row range 1,024–3,071 (offset index)",
      claims: [
        { id: "values", icon: "results", tone: "data", label: "Values", value: "2,048" },
        { id: "stored", icon: "evidence", tone: "page", label: "Stored", value: "196.4 KiB", of: "of 288.0 KiB decoded" },
      ],
      sections: [
        {
          id: "header",
          tone: "page",
          icon: "pageData",
          title: "Page header",
          coverage: { status: "complete", retained: 5 },
          provenance: "sourceArtifact",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Value encoding", value: "RLE_DICTIONARY", kind: "code", rank: "lead" },
                  { term: "Definition levels", value: "RLE · 412 B", rank: "support" },
                  { term: "Repetition levels", value: "absent (flat column)", kind: "missing" },
                  { term: "Row range source", value: "offset index", rank: "trace" },
                ],
              },
            ],
          },
        },
        {
          id: "bytes",
          tone: "page",
          icon: "introspect",
          title: "Stored bytes",
          question: "What is physically on disk here?",
          coverage: { status: "sample", sampledBytes: 256, totalBytes: 201_113, truncated: true },
          provenance: "sourceArtifact",
          body: {
            kind: "bytes",
            hex: "28 b5 2f fd 60 c4 01 6d 05 00 e4 92 4b 31 40 87\n19 63 9c 25 84 10 42 ab aa aa 6a db b6 6d 5b 96\n65 59 96 45 51 14 45 31 8c 61 18 86 51 14 c5 30\n0c c3 30 0c a3 28 8a a2 18 86 61 18 46 51 14 c5",
          },
        },
      ],
    },
  },
};

// ---------------------------------------------------------------------------
// Case 2 — Paimon table: accounts, coverage states, lineage vs current state
// ---------------------------------------------------------------------------

const paimonCase: InspectionCase = {
  id: "paimon",
  tabLabel: "orders",
  icon: "paimon",
  statusLine: "main @ snapshot-4 · schema-1",
  rootId: "pm-table",
  pages: {
    "pm-table": {
      id: "pm-table",
      tone: "file",
      icon: "paimon",
      kindLabel: "Paimon table · bound revision",
      name: "orders",
      address: "/Browser Mock/warehouse/orders · main @ snapshot-4 · schema-1",
      claims: [
        { id: "records", icon: "results", tone: "data", label: "Records", value: "8,940,210", of: "delta +120,411" },
        { id: "snapshot", icon: "snapshot", tone: "snapshot", label: "Snapshot", value: "4 · APPEND", drill: "pm-snapshot" },
        { id: "dfs", icon: "dataFile", tone: "data-file", label: "Data files", value: "1,286", of: "merged active identities", drill: "pm-data-files" },
        { id: "manifests", icon: "manifest", tone: "manifest", label: "Manifests", value: "42", drill: "pm-manifests" },
      ],
      sections: [
        {
          id: "revision",
          tone: "snapshot",
          icon: "snapshot",
          title: "Bound revision",
          question: "Which immutable state am I looking at?",
          coverage: { status: "complete", retained: 4 },
          provenance: "sourceArtifact",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Branch", value: "main", rank: "lead" },
                  { term: "Commit kind", value: "APPEND", rank: "support" },
                  { term: "Commit user", value: "etl-runner", rank: "support" },
                  { term: "Committed at", value: "2026-07-13 22:41:07", rank: "trace" },
                ],
              },
            ],
          },
        },
        {
          id: "lineage",
          tone: "manifest",
          icon: "outline",
          title: "Metadata lineage",
          question: "How did this revision come to be?",
          coverage: { status: "complete", retained: 3 },
          provenance: "accountDerived",
          body: {
            kind: "collection",
            itemTone: "manifest",
            columns: [
              { key: "account", label: "Account" },
              { key: "population", label: "Population", align: "right" },
              { key: "state", label: "State" },
            ],
            rows: [
              { id: "snap", cells: ["Snapshot metadata", "1", "available"], drill: "pm-snapshot" },
              { id: "schema", cells: ["Bound schema", "17 fields", "available"], drill: "pm-schema" },
              { id: "manifests", cells: ["Manifest occurrences", "42", "available"], drill: "pm-manifests" },
            ],
          },
        },
        {
          id: "current",
          tone: "data-file",
          icon: "dataFile",
          title: "Current state",
          question: "What does the table physically hold right now?",
          coverage: { status: "complete", retained: 4 },
          provenance: "accountDerived",
          body: {
            kind: "collection",
            itemTone: "data-file",
            columns: [
              { key: "account", label: "Account" },
              { key: "population", label: "Population", align: "right" },
              { key: "state", label: "State" },
            ],
            rows: [
              { id: "dfs", cells: ["Data file membership", "1,286 active", "available"], drill: "pm-data-files" },
              { id: "layout", cells: ["Physical layout", "12 partitions · 4 buckets", "available"] },
              { id: "changelog", cells: ["Changelog artifacts", "—", "not retained"], state: "warn" },
              { id: "indexes", cells: ["Table indexes", "2", "available"] },
            ],
          },
        },
      ],
      boundary: {
        warnings: [MOCK_WARNING],
      },
      children: ["pm-snapshot", "pm-schema", "pm-manifests", "pm-data-files"],
      childrenLabel: "Bound revision accounts",
    },
    "pm-snapshot": {
      id: "pm-snapshot",
      tone: "snapshot",
      icon: "snapshot",
      kindLabel: "Snapshot metadata",
      name: "Snapshot 4",
      address: "orders · main @ snapshot-4",
      claims: [
        { id: "records", icon: "results", tone: "data", label: "Total records", value: "8,940,210" },
        { id: "delta", icon: "duplicate", tone: "snapshot", label: "Delta records", value: "+120,411" },
      ],
      sections: [
        {
          id: "facts",
          tone: "snapshot",
          icon: "snapshot",
          title: "Snapshot account",
          coverage: { status: "complete", retained: 6 },
          provenance: "sourceArtifact",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Snapshot ID", value: "4", rank: "lead" },
                  { term: "Schema ID", value: "1", rank: "support" },
                  { term: "Commit identifier", value: "9223372036854775807", kind: "code", rank: "trace" },
                  { term: "Base manifest list", value: "manifest-list-4-base.avro", kind: "code" },
                  { term: "Delta manifest list", value: "manifest-list-4-delta.avro", kind: "code" },
                  { term: "Changelog manifest list", value: "absent for APPEND", kind: "missing" },
                ],
              },
            ],
          },
        },
        {
          id: "raw",
          tone: "snapshot",
          icon: "introspect",
          title: "Raw snapshot JSON",
          coverage: { status: "sample", sampledBytes: 402, totalBytes: 402, truncated: false },
          provenance: "sourceArtifact",
          body: {
            kind: "raw",
            language: "json",
            authority: "authoritative",
            text: `{
  "version": 3,
  "id": 4,
  "schemaId": 1,
  "baseManifestList": "manifest-list-4-base.avro",
  "deltaManifestList": "manifest-list-4-delta.avro",
  "commitUser": "etl-runner",
  "commitKind": "APPEND",
  "totalRecordCount": 8940210,
  "deltaRecordCount": 120411
}`,
          },
        },
      ],
    },
    "pm-schema": {
      id: "pm-schema",
      tone: "schema",
      icon: "schema",
      kindLabel: "Bound schema",
      name: "Schema 1",
      address: "orders · schema-1",
      claims: [
        { id: "fields", icon: "schema", tone: "schema", label: "Fields", value: "17" },
        { id: "pk", icon: "check", tone: "schema", label: "Primary keys", value: "order_id, region" },
      ],
      sections: [
        {
          id: "fields",
          tone: "schema",
          icon: "schema",
          title: "Fields",
          coverage: { status: "complete", retained: 17, of: 17 },
          provenance: "sourceArtifact",
          body: {
            kind: "fields",
            fields: [
              { name: "order_id", type: "BIGINT", marks: ["PK", "NOT NULL"] },
              { name: "region", type: "STRING", marks: ["PK", "PARTITION"] },
              { name: "customer_id", type: "BIGINT" },
              { name: "amount", type: "DECIMAL(12, 2)" },
              { name: "placed_at", type: "TIMESTAMP(3)" },
              { name: "status", type: "STRING", detail: "merge-engine aggregates last value" },
            ],
          },
        },
        {
          id: "options",
          tone: "schema",
          icon: "settings",
          title: "Table options",
          coverage: { status: "complete", retained: 4 },
          provenance: "sourceArtifact",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "file.format", value: "parquet", kind: "code", rank: "lead" },
                  { term: "bucket", value: "4", kind: "code" },
                  { term: "merge-engine", value: "deduplicate", kind: "code" },
                  { term: "changelog-producer", value: "none", kind: "code", rank: "trace" },
                ],
              },
            ],
          },
        },
      ],
    },
    "pm-manifests": {
      id: "pm-manifests",
      tone: "manifest",
      icon: "manifest",
      kindLabel: "Manifest occurrences",
      name: "Manifest occurrences",
      address: "orders · snapshot-4 · base + delta lists",
      claims: [
        { id: "occ", icon: "manifest", tone: "manifest", label: "Occurrences", value: "42" },
        { id: "entries", icon: "dataFile", tone: "data-file", label: "Entries", value: "1,412" },
      ],
      sections: [
        {
          id: "occurrences",
          tone: "manifest",
          icon: "manifest",
          title: "Occurrences",
          question: "Which manifests carry this revision?",
          coverage: { status: "window", offset: 0, limit: 100, total: 42 },
          provenance: "sourceArtifact",
          body: {
            kind: "collection",
            itemTone: "manifest",
            columns: [
              { key: "list", label: "List" },
              { key: "file", label: "Manifest file" },
              { key: "entries", label: "Entries", align: "right" },
              { key: "size", label: "Size", align: "right" },
            ],
            rows: [
              { id: "m0", cells: ["base", "manifest-18ac2.avro", "96", "48.1 KiB"] },
              { id: "m1", cells: ["base", "manifest-18ac3.avro", "88", "44.7 KiB"] },
              { id: "m2", cells: ["delta", "manifest-2210f.avro", "31", "16.0 KiB"] },
              { id: "m3", cells: ["delta", "manifest-2211a.avro", "12", "6.2 KiB"] },
            ],
          },
        },
      ],
    },
    "pm-data-files": {
      id: "pm-data-files",
      tone: "data-file",
      icon: "dataFile",
      kindLabel: "Data file membership",
      name: "Data file identities",
      address: "orders · snapshot-4 · merged active identities",
      claims: [
        { id: "active", icon: "dataFile", tone: "data-file", label: "Active", value: "1,286" },
        { id: "inactive", icon: "clearAll", tone: "data-file", label: "Inactive", value: "112" },
        { id: "conflict", icon: "error", tone: "data-file", label: "Conflicts", value: "1" },
      ],
      sections: [
        {
          id: "identities",
          tone: "data-file",
          icon: "dataFile",
          title: "Identities",
          question: "Which physical files make up the table?",
          coverage: { status: "window", offset: 0, limit: 100, total: 1_399 },
          provenance: "accountDerived",
          body: {
            kind: "collection",
            itemTone: "data-file",
            columns: [
              { key: "file", label: "File" },
              { key: "partition", label: "Partition" },
              { key: "bucket", label: "Bucket", align: "right" },
              { key: "level", label: "Level", align: "right" },
              { key: "state", label: "Membership" },
            ],
            rows: [
              { id: "df0", cells: ["data-5f21.parquet", "region=east", "0", "0", "active"], drill: "pm-df" },
              { id: "df1", cells: ["data-5f22.parquet", "region=east", "1", "2", "active"] },
              { id: "df2", cells: ["data-4e10.parquet", "region=west", "0", "3", "active"] },
              { id: "df3", cells: ["data-31bb.parquet", "region=west", "2", "1", "conflict"], state: "conflict" },
            ],
          },
        },
        {
          id: "dv",
          tone: "data-file",
          icon: "error",
          title: "Deletion vectors",
          coverage: { status: "complete", retained: 2 },
          provenance: "accountDerived",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "index-dv-01.bin → data-5f21", value: "exact association", kind: "status-ok" },
                  { term: "index-dv-02.bin → data-4e10", value: "weak name-only association", kind: "status-warn" },
                ],
              },
            ],
          },
        },
      ],
      children: ["pm-df"],
      childrenLabel: "Identities · 1 of 1,286 retained",
    },
    "pm-df": {
      id: "pm-df",
      tone: "data-file",
      icon: "dataFile",
      kindLabel: "Data file identity",
      name: "data-5f21.parquet",
      address: "region=east · bucket 0 · level 0",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Row count", value: "42,881" },
        { id: "size", icon: "evidence", tone: "data-file", label: "File size", value: "18.4 MiB" },
        { id: "format", icon: "parquet", tone: "file", label: "Format", value: "Parquet" },
      ],
      sections: [
        {
          id: "membership",
          tone: "data-file",
          icon: "manifest",
          title: "Membership",
          coverage: { status: "complete", retained: 4 },
          provenance: "accountDerived",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "State", value: "active", kind: "status-ok", rank: "lead" },
                  { term: "Recorded by", value: "manifest-2210f.avro · entry 8", kind: "code" },
                  { term: "Reveal paths", value: "membership · bucket coordinate · manifest entry", rank: "trace" },
                ],
              },
            ],
          },
        },
        {
          id: "structure",
          tone: "file",
          icon: "parquet",
          title: "Format-native structure",
          question: "Can I open the physical file itself?",
          coverage: { status: "complete", retained: 1 },
          provenance: "decoderNative",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Availability", value: "available — opens the Parquet grammar", kind: "status-ok", rank: "lead" },
                  { term: "Row groups", value: "11" },
                  { term: "Leaf columns", value: "17" },
                ],
              },
            ],
          },
        },
      ],
    },
  },
};

// ---------------------------------------------------------------------------
// Case 3 — ORC file: dual index/data planes, three parallel tracks
// ---------------------------------------------------------------------------

const orcCase: InspectionCase = {
  id: "orc",
  tabLabel: "telemetry.orc",
  icon: "orc",
  statusLine: "210.0 MiB · rev fp-1d09",
  rootId: "orc-file",
  pages: {
    "orc-file": {
      id: "orc-file",
      tone: "file",
      icon: "orc",
      kindLabel: "ORC file · bound revision",
      name: "telemetry.orc",
      address: "/Browser Mock/warehouse/telemetry.orc · rev fp-1d09",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "2,406,918" },
        { id: "stripes", icon: "rowGroup", tone: "unit", label: "Stripes", value: "24", drill: "orc-stripe-0" },
        { id: "streams", icon: "columnChunk", tone: "slice", label: "Streams", value: "96" },
        { id: "size", icon: "evidence", tone: "file", label: "Stored", value: "210.0 MiB" },
      ],
      sections: [
        {
          id: "schema",
          tone: "schema",
          icon: "schema",
          title: "Schema",
          coverage: { status: "complete", retained: 8 },
          provenance: "decoderNative",
          body: {
            kind: "fields",
            fields: [
              { name: "device_id", type: "bigint" },
              { name: "captured_at", type: "timestamp" },
              {
                name: "reading",
                type: "struct",
                children: [
                  { name: "metric", type: "string" },
                  { name: "value", type: "double" },
                ],
              },
              { name: "site", type: "string" },
            ],
          },
        },
        {
          id: "stripes",
          tone: "unit",
          icon: "rowGroup",
          title: "Stripes",
          question: "How are rows striped across the file?",
          coverage: { status: "complete", retained: 24 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "unit",
            columns: [
              { key: "ordinal", label: "Ordinal" },
              { key: "rows", label: "Rows", align: "right" },
              { key: "index", label: "Index", align: "right" },
              { key: "data", label: "Data", align: "right" },
            ],
            rows: [
              { id: "s0", cells: ["0", "100,000", "1.2 MiB", "8.4 MiB"], drill: "orc-stripe-0" },
              { id: "s1", cells: ["1", "100,000", "1.2 MiB", "8.6 MiB"] },
              { id: "s2", cells: ["2", "100,000", "1.1 MiB", "8.2 MiB"] },
            ],
          },
        },
        {
          id: "postscript",
          tone: "file",
          icon: "introspect",
          title: "Postscript & compression",
          coverage: { status: "complete", retained: 4 },
          provenance: "sourceArtifact",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Format version", value: "0.12", rank: "lead" },
                  { term: "Compression", value: "ZLIB · 256.0 KiB blocks", rank: "support" },
                  { term: "Writer", value: "ORC Java 1.9.2", rank: "trace" },
                  { term: "Magic position", value: "leading + trailing coherent", kind: "status-ok" },
                ],
              },
            ],
          },
        },
      ],
      boundary: {
        reads: [
          { term: "Tail read", value: "96.0 KiB", rank: "support" },
        ],
        warnings: [MOCK_WARNING],
      },
      children: ["orc-stripe-0"],
      childrenLabel: "Stripes · 1 of 24 retained",
    },
    "orc-stripe-0": {
      id: "orc-stripe-0",
      tone: "unit",
      icon: "rowGroup",
      kindLabel: "Stripe",
      name: "Stripe 0",
      address: "telemetry.orc · ordinal 0 · offset 0x0000_0003",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "100,000" },
        { id: "index", icon: "pageIndex", tone: "slice", label: "Index plane", value: "1.2 MiB" },
        { id: "data", icon: "evidence", tone: "unit", label: "Data plane", value: "8.4 MiB" },
      ],
      sections: [
        {
          id: "columns",
          tone: "slice",
          icon: "columns",
          title: "Columns",
          coverage: { status: "complete", retained: 8 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "slice",
            columns: [
              { key: "id", label: "Column" },
              { key: "encoding", label: "Encoding" },
              { key: "streams", label: "Streams", align: "right" },
              { key: "dict", label: "Dictionary", align: "right" },
            ],
            rows: [
              { id: "c1", cells: ["1 · device_id", "DIRECT_V2", "2", "—"] },
              { id: "c3", cells: ["3 · reading.metric", "DICTIONARY_V2", "3", "1,204"], drill: "orc-stream" },
              { id: "c4", cells: ["4 · reading.value", "DIRECT", "2", "—"] },
            ],
          },
        },
        {
          id: "streams",
          tone: "slice",
          icon: "columnChunk",
          title: "Streams",
          question: "Which byte streams sit on which plane?",
          coverage: { status: "complete", retained: 12 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "slice",
            columns: [
              { key: "column", label: "Column" },
              { key: "kind", label: "Kind" },
              { key: "plane", label: "Plane" },
              { key: "bytes", label: "Bytes", align: "right" },
            ],
            rows: [
              { id: "st0", cells: ["3", "ROW_INDEX", "index", "88.4 KiB"] },
              { id: "st1", cells: ["3", "PRESENT", "data", "12.5 KiB"] },
              { id: "st2", cells: ["3", "DATA", "data", "3.1 MiB"], drill: "orc-stream" },
              { id: "st3", cells: ["3", "DICTIONARY_DATA", "data", "96.2 KiB"] },
            ],
          },
        },
      ],
      children: ["orc-stream"],
      childrenLabel: "Streams · 1 of 12 retained",
    },
    "orc-stream": {
      id: "orc-stream",
      tone: "slice",
      icon: "columnChunk",
      kindLabel: "Stream",
      name: "DATA · column 3",
      address: "Stripe 0 · reading.metric · data plane",
      claims: [
        { id: "bytes", icon: "evidence", tone: "slice", label: "Stored", value: "3.1 MiB" },
        { id: "entries", icon: "range", tone: "page", label: "Storage entries", value: "213" },
      ],
      sections: [
        {
          id: "storage",
          tone: "page",
          icon: "range",
          title: "Storage entries",
          question: "How is this stream framed on disk?",
          coverage: { status: "window", offset: 0, limit: 50, total: 213 },
          provenance: "decoderNative",
          body: {
            kind: "collection",
            itemTone: "page",
            columns: [
              { key: "ordinal", label: "Ordinal" },
              { key: "kind", label: "Kind" },
              { key: "stored", label: "Stored", align: "right" },
              { key: "decoded", label: "Decoded", align: "right" },
            ],
            rows: [
              { id: "e0", cells: ["0", "compressed chunk", "64.0 KiB", "256.0 KiB"] },
              { id: "e1", cells: ["1", "compressed chunk", "63.1 KiB", "256.0 KiB"] },
              { id: "e2", cells: ["2", "original chunk", "12.4 KiB", "12.4 KiB"] },
            ],
          },
        },
        {
          id: "bytes",
          tone: "page",
          icon: "introspect",
          title: "Stored bytes",
          coverage: { status: "sample", sampledBytes: 128, totalBytes: 3_251_200, truncated: true },
          provenance: "sourceArtifact",
          body: {
            kind: "bytes",
            hex: "78 9c ec bd 07 60 1c 49 96 25 26 2f 6d ca 7b 7f\n4a f5 4a d7 e0 74 a1 08 80 60 13 24 d8 90 40 10\nec c1 88 cd e6 92 ec 1d 69 47 23 29 ab 2a 81 ca\n65 56 65 5d 66 16 40 cc ed 9d bc f7 de 7b ef bd",
          },
        },
        {
          id: "row-index",
          tone: "slice",
          icon: "pageIndex",
          title: "Row index entries",
          coverage: { status: "notRetained", reason: "row-index byte budget" },
          provenance: "decoderNative",
          body: { kind: "facts", groups: [] },
        },
      ],
    },
  },
};

// ---------------------------------------------------------------------------
// Case 4 — CSV file: a read contract, and an explicit absence of physical
// structure. The grammar must express "there is nothing here" with a reason.
// ---------------------------------------------------------------------------

const csvCase: InspectionCase = {
  id: "csv",
  tabLabel: "weather_daily.csv",
  icon: "csv",
  statusLine: "1.9 MiB · rev fp-77a2",
  rootId: "csv-file",
  pages: {
    "csv-file": {
      id: "csv-file",
      tone: "file",
      icon: "csv",
      kindLabel: "CSV file · bound revision",
      name: "weather_daily.csv",
      address: "/Browser Mock/warehouse/weather_daily.csv · rev fp-77a2",
      claims: [
        { id: "rows", icon: "results", tone: "data", label: "Rows", value: "12,411" },
        { id: "cols", icon: "columns", tone: "schema", label: "Columns", value: "9" },
        { id: "size", icon: "evidence", tone: "file", label: "Stored", value: "1.9 MiB" },
        { id: "encoding", icon: "introspect", tone: "file", label: "Encoding", value: "UTF-8" },
      ],
      sections: [
        {
          id: "contract",
          tone: "file",
          icon: "check",
          title: "Read contract",
          question: "How did we agree to read this file?",
          coverage: { status: "complete", retained: 7 },
          provenance: "accountDerived",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Contract", value: "csv-standard-v1", kind: "code", rank: "lead" },
                  { term: "Delimiter", value: '","', kind: "code" },
                  { term: "Quote", value: '"\\""', kind: "code" },
                  { term: "Header row", value: "present", kind: "status-ok" },
                  { term: "Record ending", value: "LF", kind: "code" },
                  { term: "BOM", value: "absent", kind: "missing" },
                  { term: "Empty field", value: "null", rank: "trace" },
                ],
              },
            ],
          },
        },
        {
          id: "fields",
          tone: "schema",
          icon: "schema",
          title: "Fields",
          coverage: { status: "complete", retained: 9, of: 9 },
          provenance: "decoderNative",
          body: {
            kind: "fields",
            fields: [
              { name: "station_id", type: "text", detail: "column 1" },
              { name: "observed_on", type: "text", detail: "column 2" },
              { name: "temp_min_c", type: "text", detail: "column 3" },
              { name: "temp_max_c", type: "text", detail: "column 4" },
              { name: "precip_mm", type: "text", detail: "column 5" },
            ],
          },
        },
        {
          id: "physical",
          tone: "unit",
          icon: "rowGroup",
          title: "Physical structure",
          coverage: {
            status: "unavailable",
            reason: "CSV declares no substructure; records are the only physical units",
          },
          provenance: "decoderNative",
          body: { kind: "facts", groups: [] },
        },
      ],
      boundary: {
        reads: [{ term: "Dialect probe", value: "64.0 KiB prefix", rank: "support" }],
        warnings: [MOCK_WARNING],
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Case 5 — Query run: statement, pruned scan account, remote read boundary
// ---------------------------------------------------------------------------

const runCase: InspectionCase = {
  id: "run",
  tabLabel: "Run 01 · orders",
  icon: "run",
  statusLine: "412 ms · 18 rows",
  rootId: "run-summary",
  pages: {
    "run-summary": {
      id: "run-summary",
      tone: "run",
      icon: "run",
      kindLabel: "Query run · immutable",
      name: "Run 01",
      address: "orders @ main·snapshot-4 · 2026-07-14 09:12:44",
      claims: [
        { id: "duration", icon: "run", tone: "run", label: "Duration", value: "412 ms" },
        { id: "rows", icon: "results", tone: "data", label: "Result rows", value: "18", of: "2 batches" },
        { id: "scanned", icon: "dataFile", tone: "data-file", label: "Files scanned", value: "37", of: "of 1,286 members" },
      ],
      sections: [
        {
          id: "statement",
          tone: "run",
          icon: "query",
          title: "Statement",
          coverage: { status: "complete", retained: 1 },
          provenance: "sourceArtifact",
          body: {
            kind: "raw",
            language: "sql",
            authority: "authoritative",
            text: `SELECT region,
       count(*)      AS orders,
       sum(amount)   AS revenue
FROM   orders
WHERE  region = 'east'
  AND  placed_at >= TIMESTAMP '2026-07-01 00:00:00'
GROUP  BY region
ORDER  BY revenue DESC`,
          },
        },
        {
          id: "scan",
          tone: "data-file",
          icon: "plan",
          title: "Query scan account",
          question: "Why were most files never read?",
          coverage: { status: "complete", retained: 12, of: 12 },
          provenance: "accountDerived",
          body: {
            kind: "collection",
            itemTone: "data-file",
            columns: [
              { key: "scope", label: "Scope" },
              { key: "decision", label: "Decision" },
              { key: "files", label: "Files", align: "right" },
              { key: "reason", label: "Reason" },
            ],
            rows: [
              { id: "east", cells: ["region=east", "selected", "37", "predicate match"] },
              { id: "west", cells: ["region=west", "pruned", "641", "partition predicate"], state: "ok" },
              { id: "north", cells: ["region=north", "pruned", "402", "partition predicate"] },
              { id: "stats", cells: ["east · 6 files", "skipped", "6", "placed_at max below range"], state: "ok" },
            ],
          },
        },
        {
          id: "plan",
          tone: "run",
          icon: "plan",
          title: "Plan summary",
          coverage: { status: "complete", retained: 9 },
          provenance: "observedRead",
          body: {
            kind: "facts",
            groups: [
              {
                facts: [
                  { term: "Phases", value: "logical → optimized → physical", rank: "lead" },
                  { term: "Operators", value: "9 · max depth 4", rank: "support" },
                  { term: "Exchange", value: "none (single partition)", rank: "trace" },
                  { term: "Metric profile", value: "retained for 9 of 9 operators", kind: "status-ok" },
                ],
              },
            ],
          },
        },
      ],
      boundary: {
        reads: [
          { term: "Logical requests", value: "37", rank: "support" },
          { term: "HTTP attempts", value: "41 · 1 retry", kind: "status-warn" },
          { term: "Admitted source bytes", value: "96.4 MiB", rank: "lead", magnitude: { value: 101_097_472, of: 220_200_960 } },
          { term: "Cache", value: "12 hits · 25 misses", rank: "trace" },
          { term: "Limiting axis", value: "none reached", kind: "status-ok" },
        ],
        warnings: [MOCK_WARNING],
      },
    },
  },
};

export const CASES: readonly InspectionCase[] = [
  parquetCase,
  paimonCase,
  orcCase,
  csvCase,
  runCase,
];
