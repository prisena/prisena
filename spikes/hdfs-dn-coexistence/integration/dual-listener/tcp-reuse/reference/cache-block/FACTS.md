# Exact cache defaults and block display

HdfsClientConfigKeys96–101: dfs.client.socketcache.capacity=16 and
dfs.client.socketcache.expiryMsec=3000. DfsClientConf copies these defaults.
The existing private DN keepalive is5000ms; proposed phase observations1s and
first-to-second2s are smaller. This is a configured interval, not an observed
cache-age guarantee; held socket/Thread identity predicates remain required.

Block150–152: getBlockName returns blk_ followed by blockId.
Block177–182/194–195: toString returns blk_<blockId>_<generationStamp>.
ExtendedBlock.toString prefixes poolId and colon. Thus trace blockIdentifier
contains more than Reader public blockName; parse/bind that name separately,
never equate the entire string to blockName. None is a bearer credential.

Original modes/blobs/licenses are inventoried. No source-to-vendor-binary or
runtime acceptance is claimed, and no target code was imported/executed.
