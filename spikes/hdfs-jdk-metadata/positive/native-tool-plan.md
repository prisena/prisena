# Native fixture tools: source-qualified next plan, not execution

Current observations are the [static tool-only cohort](tool-verification.json):
MIT packages1.20.1-6ubuntu2.10, three exact `/usr/sbin` file hashes and no installed
manpage at the eight inspected paths. No Kerberos tool, credential, KDC, Java,
GSS context or authentication was executed. The following is the concrete proposed
normal-fixture setup for root review; this document grants no execution authority.
Its purpose is a healthy missing-metadata RED and later same-context GREEN,
never SASL/HDFS, adverse validation or a retry of the stopped validation.

## Version-bound primary basis and its limits

The [single finite source inventory](source-inventory.json) now contains110
unmodified inputs,1776773 bytes:59 JDK source/legal files,22 official MIT1.20.1
source/doc files plus its tag receipt, and27 Ubuntu patch/rules/legal inputs plus
the exact source descriptor. MIT tag krb5-1.20.1-final resolves commit
e35b32f81f9defbcce4f2398d93a975ffb807ee7. All retained source paths/hashes/Git blobs
and original notices are explicit; [NOTICE](tool-source/mit1201/NOTICE) and
[README](tool-source/mit1201/README) retain upstream licensing information.

The actual Ubuntu version's [DSC](tool-source/ubuntu-source.dsc) names a132764-byte
Debian patch archive, SHA-256
e3a9136f4c3d93f41b5ffb3533ff472fedf52efecebaba79127fbc1fbdced6ca.
The fetched archive matched both length and SHA-256. Its complete
[24-patch series](tool-source/ubuntu/debian/patches/series) and all patch texts are
retained. Patch-header review names none of KDC main/listener, DB create,
read_pwd/prompter, local-admin Makefile/keytab or server-init paths. Distribution
patches do change defaults, KDC enctype/session behavior and other code: do not
call the whole distribution pristine or transfer upstream-only security results.
The DSC signature was not verified; the8,661,660-byte original source archive was not
downloaded/reconstructed and installed binaries were not rebuilt. These facts
qualify the version-bound documented selection, not binary/source equivalence,
complete source/native/loader/plugin closure, release or application adoption.
Python TLS initially lacked its issuer; a system TLS-validating fetch succeeded.
There was no TLS-verification bypass. Failure evidence remains in the private
source cache; no authentication or executable probe was used as a substitute.

## Foreground process and exact loopback profile

Source [KDC main.c](tool-source/mit1201/src/kdc/main.c):61–62 initializes
nofork/workers to0;756–761 selects nofork with `-n` and workers only with `-w`;
1009–1027 skips daemonization with nofork and creates workers only when positive.
Propose one directly owned foreground process, no `-w`, not a daemon/service
manager. Exact future argv, with all paths inside the new private fixture tree:

```text
/usr/sbin/krb5kdc -n -r PRISENA.METADATA.INVALID -d /state/principal
```

Use new explicit `KRB5_CONFIG=/state/krb5.conf` and
`KRB5_KDC_PROFILE=/state/kdc.conf`, containing no include/directory directives or
external realms. [init_os_ctx.c](tool-source/mit1201/src/lib/krb5/os/init_os_ctx.c):292–320/340–363
reads those overrides. Files are0600 beneath0700 state, umask077, with explicit
DB2 database/stash paths and private FILE logging. No raw KDC/admin authentication
log is copied to host output or committed.

Set both realm entries exactly `kdc_listen = 127.0.0.1:61189` and
`kdc_tcp_listen = 127.0.0.1:61189`; no port-only/wildcard/IPv6/host name entry.
[Exact kdc.conf source](tool-source/mit1201/doc/admin/conf_files/kdc_conf.rst):312–342
defines address/port syntax and otherwise wildcard defaults.
Main.c:258–277/975–983 passes the supplied strings to UDP/TCP registration;
[net-server.c](tool-source/mit1201/src/lib/apputils/net-server.c):815–849 resolves
the requested address. This is not an observed bind result. A later controller
must inspect actual sockets owned by the exact KDC PID and require only the
selected loopback endpoints before starting Java; a banner/PID-file/port count
alone is insufficient. No failed authentication readiness probe. Preserve
network-none/no published ports and the separate whole-container deadline.

## Private master-password input without argv, environment or TTY

Proposed future DB creation argv:

```text
/usr/sbin/kdb5_util -r PRISENA.METADATA.INVALID -d /state/principal -k aes256-cts-hmac-sha384-192 -sf /state/stash create -s
```

Do not supply `-P` or put a password in configuration/environment. Source
[kdb5_create.c](tool-source/mit1201/src/kadmin/dbutil/kdb5_create.c):201–221,
when no mkey_password is supplied, allocates its bounded buffer and calls
krb5_read_password with two prompts.
[read_pwd.c](tool-source/mit1201/src/lib/krb5/os/read_pwd.c):41–76 performs the two
hidden prompts and comparison. [prompter.c](tool-source/mit1201/src/lib/krb5/os/prompter.c):59–116
duplicates STDIN, disables buffering, reads each line with fgets and prints only
the prompt/newline;169–171 explicitly accepts non-TTY input.

Choose a newly generated bounded ASCII password and a **private pipe** to this
owned child's stdin containing the same password twice, newline terminated.
Close the write end and actually wait/reap the child. No PTY/echo interaction or
password-bearing command is needed by this source route. Do not retain pipe
bytes, diagnostic repr/input data, raw stdout/stderr or secret-derived oracle
material. A later controller must retain only fixed allowlisted nonsecret
outcomes and exit/retirement facts; unexpected prompts/status stop setup, with
private state retained until owning PIDs are dead. No such password/pipe/tool
execution or erasure guarantee was tested here.

Set `master_key_type = aes256-cts-hmac-sha384-192` and
`supported_enctypes = aes256-cts-hmac-sha384-192:normal` in the appropriate
native realm profile;
[kdc.conf source](tool-source/mit1201/doc/admin/conf_files/kdc_conf.rst):373–377/430–439/861–892
names the exact modern type and explains SHA2 availability. The master key's
`-k` is explicit too. Do not infer actual AS/TGS/context key roles from config;
future observations and the GREEN metadata20/32 assertion remain required.

## Local random fixture keys, no admin network daemon

Use `/usr/sbin/kadmin.local`, explicit realm/DB and an explicit fictional `-p`
caller, with positional command arguments passed as an argv array. Explicit-p
only bypasses automatic principal lookup: kadmin.c427–440 still resolves/opens
the default cache. Root selected `KRB5CCNAME=MEMORY:prisena_metadata_admin` in
the stripped native environment to close ambient cache selection. Do not pass-c,
which selects init_with_creds at548; this fixture-local cache selects no
production cache/acquisition policy. Do not use
`-q`: [exact admin documentation](tool-source/mit1201/doc/admin/admin_commands/kadmin_local.rst):148–163
says positional script mode fails with nonzero query status while `-q` keeps
interactive behavior. [kadmin.c](tool-source/mit1201/src/kadmin/cli/kadmin.c):315–316/402–408
uses the leading+ option parser and sets script_mode for remaining arguments.
This avoids shell parsing and strengthens later result checking; it is not an
actual successful admin command observation.

Create only the fixed client and service principals using `addprinc -randkey`
and explicit `-e aes256-cts-hmac-sha384-192:normal`, normal preauthentication and
nonforwardable/nonproxiable flags. Extract each to its exact private keytab with
`ktadd -k /state/<role>.keytab -norandkey`, without `-e` on ktadd. No globs,
password options, default keytab, captured credentials or ordinary kadmin client.
The exact admin source documents these flags; kadmin.c:1248–1265 selects random
key creation without prompting. [keytab_local.c](tool-source/mit1201/src/kadmin/cli/keytab_local.c)
enables the local -norandkey option; [keytab.c](tool-source/mit1201/src/kadmin/cli/keytab.c):319–324
retrieves existing keys instead of randomizing. Do not claim secret-free native
memory or production keytab import authority from this fixture operation.

[CLI Makefile](tool-source/mit1201/src/kadmin/cli/Makefile.in):16–20 links the local
tool to KADMSRV, distinct from the ordinary client. Its
[server_init.c](tool-source/mit1201/src/lib/kadm5/srv/server_init.c):158–245 opens
the local DB. No kadmind is proposed. Static ELF candidates support only the
recorded package/file selection; actual dynamic loader/plugin origins remain
unqualified, and the exact frozen artifact cohort must be reviewed before auth.

## Remaining execution gate

Root must separately review/freeze the later controller, setup argv/environment,
explicit private profiles, allowed public GSS consumer, exact runtime artifacts
and actual process/socket ownership checks. The programmatic-JAAS/public-factory
selection is in [source-paths.md](source-paths.md). The earlier healthy-only
RED/GREEN plan remains: phaseA selector plus unchanged context must first produce
UNAVAILABLE on a genuinely healthy established acceptor, then only the metadata
case may be added for GREEN and one same-context confidential wrap/unwrap.

Every future native/Java child must have finite real deadlines and actual
stop/wait/reap; no credential/state cleanup until their owning processes are
confirmed dead, and no success from generic Docker inspect failure. Fresh RED
and GREEN state/container cohorts must be separate. No tool invocation,
credential creation, KDC/GSS run, negative protocol case, cleanup-fault proof,
whole-runtime closure, full authentication804, native funding or application
qualification is authorized or completed by this source/tool prerequisite.
