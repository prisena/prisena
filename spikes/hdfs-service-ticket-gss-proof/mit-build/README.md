# Explicit clean-v3 MIT build entry

`build.py` accepts an explicit official MIT Kerberos 1.22.2 archive and creates
a new owner-private output directory. It downloads nothing, refuses an existing
output, installs only inside that output, and starts no services. Run from any
cwd; the adjacent source manifests and patch are resolved from the script.

```sh
python3 spikes/hdfs-service-ticket-gss-proof/mit-build/build.py \
  --archive /ABSOLUTE/krb5-1.22.2.tar.gz \
  --output /ABSOLUTE/NEW/OWNED/build-output --jobs 3
```

Use `--prepare-only` to verify/extract/patch without compiling, and optionally
`--compare-source /ABSOLUTE/PRIOR/source` to compare the whole prepared tree.
Archive SHA256/length and patch SHA256 are fixed. The shared stdlib-only
[archive helper](../client/bootstrap.py) safely extracts at most 6,000 members,
64 MiB expanded, 4 MiB per file, preserving original published modes. It
refuses links, special files, duplicate/noncanonical names and extended/sparse
members, and checks the same opened archive descriptor before extraction.
All original files are inventoried; the seven changed files must match both
original and modified manifest hashes; every other byte/mode must be unchanged.
Original `README`, `NOTICE`, source headers and licenses remain in the source.

This is a macOS compiler/make build, not a containerized or reproducible-binary
toolchain. It uses existing compiler/toolchain inputs and does not install one.
It configures a private prefix/sysconfdir with
`PRISENA_GSS_EXPLICIT_PROFILE_PROOF`, then bounds configure/make/install to
180/900/180 seconds, 1–4 make jobs and 32 MiB per output file. Logs, full source
inventories, script/patch identities and actual installed library/symlink
identities are recorded in the output. Different prefixes embed different
install names and do not promise matching binary hashes. Phase timeouts are
controller bounds; process-group shutdown/quiescence is not established here.

The source manifest's `origin.localArchive`/`localPristineSource` are historical
acquisition metadata only. The current entry never reads those paths.

`history/` preserves the actual previous controller and records: v2 failed to
link an unexported `profile_copy`; the source was restored/repatched and v3
completed incrementally. Those records and their machine paths describe what
happened; they are not a clean-v3 replay or current input configuration. New
clean-v3 results must remain separate from that historical artifact and the
original HDFS matrix.

This artifact is not an application pin, bundle, multi-profile implementation
or accepted credential architecture. In particular, read the
[file-backed profile audit](../native/mit-patch/PROFILE_AUDIT.md) before treating
the prototype's “sealed” API name as a frozen configuration guarantee.
