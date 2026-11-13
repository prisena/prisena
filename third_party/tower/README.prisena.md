# Tower 0.5.3 checked source candidate

ADR-0263 candidate only. No application pin or positive Source profile.

The immutable archive is `upstream/tower-0.5.3.crate`, SHA-256
`ebe5ef63511595f1344e2d5cfa636d973292adc0eec1f0ad45fae9f0851ab1d4`.
All 127 published files, original manifests and MIT license are preserved in
the archive and inventoried with original mode/hash in `upstream/source-inventory.json`.
`native-current.patch` is the exact maintained delta, including the optional
feature and dependency on the already selected bytes 1.12.1; default ordinary
features retain the original inline queue path.

The native feature uses the SAME existing bounded channel and semaphore, with
only Tokio's source-owned `NativeMessagePtr` in queue/retry/driver slots. Every
actual Message Box and reply oneshot is current-funded before construction;
only the independently qualified concrete Tonic factory may install a typed
connection base for structural channel growth. This candidate does not qualify
generic Req/Fut, task/driver/root, error payloads or physical peer generations.
Worker handle/root/error ownership and full source/caller/native qualification
remain closed work and must not be reported complete by these pointer changes.

`checks-primary` directly compiles `../src/lib.rs` with the actual published
module tree and original tests. `Cargo.lock.root-baseline` is an immutable copy
of the actual Root graph, not a fabricated locked harness: Root alone must
normalize local package/aliases, verify all registry versions/checksums and
write the final independent Cargo.lock before `--locked` checks. No child Cargo
commands or tests have run for this source candidate.
