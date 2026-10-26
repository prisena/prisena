# Hudi properties-only Open fixture

This hand-authored Java InputStream-properties fixture exercises the bounded
configuration-only plugin slice. It intentionally contains no timeline or
data files and establishes no valid Hudi snapshot or logical row count.
It covers escaped JSON separators, ordered duplicate keys, continuation and
Unicode escapes. It is not a Hudi writer or an oracle for row semantics.
