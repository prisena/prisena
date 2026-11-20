import { useEffect, useRef, useState } from "react";
import { cancelHdfsCheck, checkHdfsConnection, checkHdfsRoot } from "../../api/connections";
import type { HdfsConnectionCheckResponse, HdfsRootCheckResponse } from "../../generated/wire/types";

type CheckTarget = {
  connectionId: string;
  connectionRevision: string;
} & ({ kind: "connection" } | { kind: "root"; mountId: string; absolutePath: string; expectedDocumentRevision: number });

export function useHdfsChecks() {
  const active = useRef<string | null>(null);
  const [pending, setPending] = useState<CheckTarget | null>(null);
  const [canceling, setCanceling] = useState(false);
  const [connection, setConnection] = useState<HdfsConnectionCheckResponse>();
  const [root, setRoot] = useState<HdfsRootCheckResponse>();
  const [failed, setFailed] = useState<CheckTarget>();

  useEffect(() => () => {
    const id = active.current;
    active.current = null;
    if (id !== null) void cancelHdfsCheck(id).catch(() => {});
  }, []);

  async function run(target: CheckTarget) {
    if (active.current !== null) return;
    const checkId = `hdfs-check.${crypto.randomUUID()}`;
    const { connectionId, connectionRevision } = target;
    active.current = checkId;
    setPending(target);
    setFailed(undefined);
    try {
      if (target.kind === "connection") {
        const result = await checkHdfsConnection({ checkId, connectionId, connectionRevision });
        if (active.current === checkId) setConnection(result);
      } else {
        const result = await checkHdfsRoot({ checkId, connectionId, connectionRevision, mountId: target.mountId,
          absolutePath: target.absolutePath, expectedDocumentRevision: target.expectedDocumentRevision });
        if (active.current === checkId) setRoot(result);
      }
    } catch {
      if (active.current === checkId) setFailed(target);
    } finally {
      if (active.current === checkId) {
        active.current = null;
        setPending(null);
        setCanceling(false);
      }
    }
  }

  async function cancel() {
    const id = active.current;
    if (id === null || canceling) return;
    setCanceling(true);
    try {
      const accepted = await cancelHdfsCheck(id);
      if (!accepted && active.current === id) setCanceling(false);
    } catch {
      if (active.current === id) {
        setCanceling(false);
        setFailed(pending ?? undefined);
      }
    }
  }

  return { pending, canceling, connection, root, failed, run, cancel };
}
