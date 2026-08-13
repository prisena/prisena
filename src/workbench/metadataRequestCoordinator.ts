export interface MetadataRequestCoordinator {
  run(
    lane: string,
    key: string,
    canJoin: () => boolean,
    request: () => Promise<void>,
  ): Promise<void>;
}

/**
 * Shares the one metadata request that the Session reducer still admits.
 * A different target, or a Route transition that cleared the reducer request,
 * orphans the old Promise even though its native call may still be running;
 * callers must then start a fresh request instead of joining that Promise.
 */
export function createMetadataRequestCoordinator(): MetadataRequestCoordinator {
  const activeByLane = new Map<
    string,
    { key: string; pending: Promise<void> }
  >();

  return {
    run(lane, key, canJoin, request) {
      const active = activeByLane.get(lane);
      if (active?.key === key && canJoin()) return active.pending;

      const pending = request();
      activeByLane.set(lane, { key, pending });
      const clear = () => {
        if (activeByLane.get(lane)?.pending === pending) {
          activeByLane.delete(lane);
        }
      };
      void pending.then(clear, clear);
      return pending;
    },
  };
}
