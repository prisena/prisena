/** Explicit POSIX probe/build children only. Never a production Job/Worker control path. */
class LocalProcessError extends Error {}
const fail = (message: string) => new LocalProcessError(message);
const cleanupMs = 2_000;

async function settledWithin(work: Promise<unknown>, milliseconds: number): Promise<boolean> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      work.then(() => true, () => true),
      new Promise<boolean>(resolve => { timer = setTimeout(() => resolve(false), milliseconds); }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export async function runCommand(
  argv: string[],
  env: Record<string, string | undefined> = process.env,
  max = 2 * 1024 * 1024,
  deadlineMs = 15 * 60 * 1000,
) {
  if (!Number.isSafeInteger(max) || max < 1 || max > 32 * 1024 * 1024 ||
      !Number.isSafeInteger(deadlineMs) || deadlineMs < 1 || deadlineMs > 60 * 60 * 1000) {
    throw fail("Invalid local process budget.");
  }
  if (process.platform === "win32") throw fail("Local process groups are unavailable on this platform.");
  let child: Bun.Subprocess<"ignore", "pipe", "pipe">;
  try {
    // setsid gives this explicit experiment a separate process group; never signal ours.
    child = Bun.spawn(argv, { env, stdin: "ignore", stdout: "pipe", stderr: "pipe", detached: true });
  } catch {
    throw fail("Local process could not be started.");
  }
  const readers = [child.stdout.getReader(), child.stderr.getReader()];
  const signalGroup = (signal: NodeJS.Signals): boolean => {
    try {
      process.kill(-child.pid, signal);
      return true;
    } catch (error) {
      if (error && typeof error === "object" && "code" in error && error.code === "ESRCH") return true;
      // Still stop the leader if the group operation itself fails.
      try { child.kill(signal); } catch {}
      return false;
    }
  };
  const drain = async (reader: ReadableStreamDefaultReader<Uint8Array>) => {
    // Fixed capacity also bounds bookkeeping for arbitrarily small or empty chunks.
    const out = new Uint8Array(max);
    let n = 0;
    try {
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value.byteLength > max - n) throw fail("Local process output exceeded its byte limit.");
        out.set(value, n);
        n += value.byteLength;
      }
    } catch (error) {
      throw error instanceof LocalProcessError ? error : fail("Local process output could not be read.");
    }
    try { return new TextDecoder("utf-8", { fatal: true }).decode(out.subarray(0, n)); }
    catch { throw fail("Local process output is not valid UTF-8."); }
  };
  const streams = readers.map(drain);
  const allSettled = Promise.allSettled([...streams, child.exited]);
  const completed = Promise.all([streams[0], streams[1], child.exited] as const);
  let timedOut = false;
  let deadline: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<never>((_, reject) => {
    deadline = setTimeout(() => {
      timedOut = true;
      signalGroup("SIGTERM");
      reject(fail("Local process exceeded its deadline; this experiment is incomplete."));
    }, deadlineMs);
  });
  try {
    const [out, err, status] = await Promise.race([completed, expired]);
    if (timedOut) throw fail("Local process exceeded its deadline; this experiment is incomplete.");
    if (status !== 0) throw fail("Local process failed; this experiment is incomplete.");
    // A successful leader cannot leave same-group background probes behind either.
    if (!signalGroup("SIGKILL")) throw fail("Local process group could not be stopped.");
    return { out, err };
  } catch (error) {
    if (deadline) { clearTimeout(deadline); deadline = undefined; }
    // Deadline failures allow TERM's bounded grace, but can never become success.
    if (timedOut) await settledWithin(allSettled, cleanupMs);
    let killed = signalGroup("SIGKILL");
    const cancellations = readers.map(async reader => { try { await reader.cancel(); } catch {} });
    if (!await settledWithin(Promise.allSettled([allSettled, ...cancellations]), cleanupMs)) {
      throw fail("Local process could not be reaped and drained within its cleanup deadline.");
    }
    // Darwin can report EPERM for a group containing only an unreaped zombie.
    // Recheck after bounded leader reap; a genuinely inaccessible group stays a failure.
    if (!killed) killed = signalGroup("SIGKILL");
    if (!killed) throw fail("Local process group could not be stopped.");
    throw error instanceof LocalProcessError ? error : fail("Local process failed; this experiment is incomplete.");
  } finally {
    if (deadline) clearTimeout(deadline);
    for (const reader of readers) { try { reader.releaseLock(); } catch {} }
  }
}
