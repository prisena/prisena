# ADR-0069: Freeze csv-standard-v1 as one Read Contract

- **Status:** Accepted and implemented for local and contained-S3 prototype sources on 2026-08-24
- **Relates to:** ADR-0050 through ADR-0052
- **Remote status:** bounded sequential adapter implemented; release acceptance remains pending

## Decision

Add `prisena-csv` with exactly one interpretation: `csv-standard-v1`. It fixes
UTF-8 with at most one leading UTF-8 BOM, comma delimiter, double-quote quoting,
doubled-quote escape, required unique non-empty Header, no comments, strict
record width, one external CRLF-or-LF style, quoted newlines, empty string rather
than SQL NULL, and an all-`Utf8` Schema.

CSV has no format metadata, Block, Page, Stripe, Introspect, type inference,
dialect settings, directory dataset, or Paimon family. Open retains the Read
Contract and Header fields; Preview and Query use the same checked sequential
reader. Remote Open reads through a 1 MiB bounded buffer and never stages the
complete object. The shell adds exactly three commands: picker, contract projection, and
Preview. Query stays on the shared Run command.

## Evidence

Exact empty-string preservation, quoted CRLF, bounded local Open/Preview, and a
streaming DataFusion Run pass. Duplicate or empty Headers, invalid UTF-8,
UTF-16/32 BOMs, mixed endings, bare CR, width mismatch, and source/field/count
budget breaches fail closed.
The rebuilt native WKWebView opened `test-data/csv-standard-v1.csv`, retained
two rows and three fields, previewed the empty `name` field as an empty string
and the quoted newline as one `note` value, and completed the default explicit
column Query as two rows and one batch.

The 2026-08-24 presentation refinement reuses the shared Target Header,
four-metric strip, and grouped Structure Ledger for CSV Overview and Read
Contract. This is presentation parity, not structural normalization: CSV still
has no Block, Page, Stripe, Introspect, Stored payload, detected dialect,
inferred type, or SQL-NULL substitution.
