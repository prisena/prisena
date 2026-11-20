# HDFS file observation decoder

This dependency-free decoder restores the protobuf preflight and borrowed
closed-file shape from Prisena `71f2d41a1`. The NameNode client correlates
the RPC before calling `preflight_located_file_body` and uses the bounded
scratch requirements to borrow the complete content and replica views. The
decoder checks a nonzero File ID, contiguous ordered coverage, unique block
identities and coherent redundant tail evidence when present.

The response body has an 8 MiB ceiling. A response holds at most 4,096 block
occurrences including a redundant tail, eight replicas per block and
32,768 locations total. The caller selects token-free or token-bearing
observation. Token-free replies contain empty token fields. The token-bearing
mode admits the stock opaque token shape, including empty SIMPLE tokens.

The Storage Access Layer publishes the token-free content witness. The
admitted operation owns the temporary read observation and its token and
replica data. The borrowed views have compile-fail lifetime checks. The
NameNode and Storage Access tests exercise the decoder with scripted wire
replies.
[HDFS remote reading](../../docs/HDFS_REMOTE_READING.md#stock-simple-backend)
