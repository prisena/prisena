# Explicitly modified profile for the finite GSS proof

This is a new authorized prototype profile. It does not modify or pass the
application's original Seatbelt policy. `proof_confinement.c` exports:

- `proof_validate_empty_environment(error, capacity)`: requires zero environment
  entries and cwd `/`. The Rust outer entry point alone removes the actual
  Worker's known `__CF_USER_TEXT_ENCODING` display hint before validation.
- `proof_enter_sandbox(workerScope, mitPrefix, bridgeDir, error, capacity)`:
  validates canonical owner-owned directories, then enters the profile in this
  same process. The worker scope must have no group/other permissions.

The profile imports `system.sb`, retains private worker-scope read/write and
adds read/map access to **only** the selected MIT prefix's `lib/` and the bridge
directory. It adds hosts-file and mDNSResponder Unix-socket access, and only
TCP `localhost:19100` and `localhost:19966`. It contains no broad IP grant,
`system-network`, Host-only directory grant or external authentication-file
extension. `system.sb` still supplies its normal system services; this is not
a claim that all system activity or inherited capabilities are absent.

Seatbelt's address parser rejected numeric `127.0.0.1` in the initial rule
with “host must be * or localhost”. The final supported `localhost:PORT` rules
were compiled and tested rather than replacing them with an unrestricted rule.

`selftest.c` was compiled with `-Wall -Wextra -Werror` and run with `env -i`,
cwd `/`, outside the enclosing tool sandbox. It touched only public synthetic
sentinels and TCP connects to the owned fixture; no keytab bytes or real user
credentials were read:

| Observation | Result |
| --- | --- |
| Enter modified profile | Pass |
| Read owner-private worker sentinel | Pass |
| Read external public sentinel | Refused with EPERM |
| Connect owned NN 19100 / DN 19966 | Both pass |
| Connect owned KDC 61188 | Refused with EPERM |
| Connect unrelated loopback 19001 | Refused with EPERM |

These are direct probes of the named paths and TCP endpoints, not a complete
read/UDP/system-service audit. The profile grants no UDP rule. The outside
sentinel demonstrates an ungranted fixture path; the selftest did not open the
actual synthetic Host keytab. Full confinement/token lifetime, actual HDFS
reads and final application acceptance belong to the root proof.

The root Rust wrapper's single FD198 private IPC is deliberately narrower than
the application's four inherited lanes. Native protection/import records retain `applicationAcceptance: false`; this
guide identifies the profile as explicitly modified for the finite proof.
The recorded booleans do not certify the original application profile.
