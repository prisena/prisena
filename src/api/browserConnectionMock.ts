import type { ConnectionRegistryRuntime, HdfsCheckOutcome, HdfsConnectionCheckRequest, HdfsConnectionCheckResponse, HdfsRootCheckRequest, HdfsRootCheckResponse } from "../generated/wire/types";

/** Development presentation fixtures. No access to native settings or remote storage. */
export const browserConnectionRegistry: ConnectionRegistryRuntime = {
  kind: "ready",
  registry: {
    documentRevision: 1,
    connections: [
      {
        connectionId: "connection.demo",
        displayName: "HDFS sample",
        presentationOrder: 0,
        connectionRevision: "revision.demo",
        credentialBindingId: "binding.demo",
        credentialSource: { kind: "anonymous" },
        availability: "unchecked",
        access: {
          protocol: "hdfs",
          config: {
            schemaVersion: 2,
            authentication: { kind: "simple", userName: "data-reader" },
            nameNodes: [{ endpoint: { host: "nn.example.test", port: 8020 } }],
            minimumProtection: "followCluster",
            dataNodeAddressMode: "ip",
          },
        },
      },
      {
        connectionId: "connection.previous",
        displayName: "Legacy HDFS sample",
        presentationOrder: 1,
        connectionRevision: "revision.previous",
        credentialBindingId: "binding.previous",
        credentialSource: { kind: "vaultStatic" },
        availability: "updateRequired",
        access: {
          protocol: "hdfs",
          config: {
            schemaVersion: 1,
            realm: "EXAMPLE.TEST",
            clientPrincipal: "data-reader@EXAMPLE.TEST",
            kdcEndpoints: [{ host: "kdc.example.test", port: 88 }],
            nameNode: {
              endpoint: { host: "nn.example.test", port: 8020 },
              servicePrincipal: "hdfs/nn.example.test@EXAMPLE.TEST",
            },
            dataNodeMappings: [{
              advertisedEndpoint: { host: "dn.example.test", port: 9866 },
              connectEndpoint: { host: "dn.example.test", port: 19866 },
              servicePrincipal: "hdfs/dn.example.test@EXAMPLE.TEST",
            }],
            protection: "aes256Sha2GssapiPrivacyV1",
          },
        },
      },
    ],
    mountedRoots: [{
      mountId: "mount.demo",
      connectionId: "connection.demo",
      displayName: "Daily imports",
      root: { protocol: "hdfs", config: { absolutePath: "/data/imports" } },
    }],
  },
};

const sampleCheck: HdfsCheckOutcome = {
  kind: "verified", protection: { authentication: "simple", nameNode: "none", respondingNameNode: "nn.example.test:8020" },
};

export function browserHdfsConnectionCheck({ connectionId, connectionRevision }: HdfsConnectionCheckRequest): HdfsConnectionCheckResponse {
  return { connectionId, connectionRevision, outcome: sampleCheck };
}

export function browserHdfsRootCheck({ mountId, connectionRevision, expectedDocumentRevision }: HdfsRootCheckRequest): HdfsRootCheckResponse {
  return { mountId, connectionId: "connection.demo", absolutePath: "/data/imports", connectionRevision,
    documentRevision: expectedDocumentRevision, outcome: sampleCheck };
}
