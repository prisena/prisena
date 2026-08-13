import { expect, test } from "bun:test";
import { createMetadataRequestCoordinator } from "../src/workbench/metadataRequestCoordinator";

test("coalesces matching metadata prerequisites until the first request settles", async () => {
  const coordinator = createMetadataRequestCoordinator();
  let resolveRequest!: () => void;
  let starts = 0;
  let accepted = true;
  const request = () => {
    starts += 1;
    return new Promise<void>((resolve) => {
      resolveRequest = resolve;
    });
  };

  const first = coordinator.run(
    "session",
    "file:columns:0:0",
    () => accepted,
    request,
  );
  const duplicate = coordinator.run(
    "session",
    "file:columns:0:0",
    () => accepted,
    request,
  );
  expect(duplicate).toBe(first);
  expect(starts).toBe(1);

  resolveRequest();
  await Promise.all([first, duplicate]);

  const next = coordinator.run(
    "session",
    "file:columns:0:0",
    () => accepted,
    async () => {
      starts += 1;
    },
  );
  expect(next).not.toBe(first);
  await next;
  expect(starts).toBe(2);
});

test("does not coalesce the same ordinals across opaque file subjects", async () => {
  const coordinator = createMetadataRequestCoordinator();
  const starts: string[] = [];

  await Promise.all([
    coordinator.run("session", "file-a:columns:0:0", () => true, async () => {
      starts.push("file-a");
    }),
    coordinator.run("session", "file-b:columns:0:0", () => true, async () => {
      starts.push("file-b");
    }),
  ]);

  expect(starts.sort()).toEqual(["file-a", "file-b"]);
});

test("does not rejoin an orphaned A request after A to B to A", async () => {
  const coordinator = createMetadataRequestCoordinator();
  const resolvers: Array<() => void> = [];
  let acceptedKey = "A";
  const start = (key: string) => coordinator.run(
    "session",
    key,
    () => acceptedKey === key,
    () => new Promise<void>((resolve) => {
      resolvers.push(resolve);
    }),
  );

  const firstA = start("A");
  acceptedKey = "B";
  const requestB = start("B");
  acceptedKey = "A";
  const secondA = start("A");

  expect(secondA).not.toBe(firstA);
  expect(resolvers).toHaveLength(3);
  resolvers.forEach((resolve) => resolve());
  await Promise.all([firstA, requestB, secondA]);
});

test("keeps request admission lanes independent between Sessions", async () => {
  const coordinator = createMetadataRequestCoordinator();
  let resolveA!: () => void;
  let resolveB!: () => void;
  const requestA = coordinator.run(
    "session-a",
    "columns:0:0",
    () => true,
    () => new Promise<void>((resolve) => { resolveA = resolve; }),
  );
  const requestB = coordinator.run(
    "session-b",
    "columns:0:0",
    () => true,
    () => new Promise<void>((resolve) => { resolveB = resolve; }),
  );

  expect(requestB).not.toBe(requestA);
  resolveA();
  resolveB();
  await Promise.all([requestA, requestB]);
});
