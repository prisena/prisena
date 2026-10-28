# Pure-Rust GSS API probe — compile only

> Later evidence, 2026-10-28: the separate [normal Docker integration](integration-client/VERIFICATION.md) passed pure Rust authentication and native reads. This page retains its original source/compile-only scope.

This excluded, standalone library checks whether the exact published krb5 1.0.0
APIs can be named by an external Rust crate. It has no main, tests, examples,
credential fixture, configuration discovery or automatic runtime operation.
No function is executed by cargo check. If linked and called, these functions
would perform cryptographic/context operations; no such invocation is authorized
or recorded by this compile probe.

The source intentionally does not implement credential import, a KDC client,
HDFS/RFC4752 framing, sequence policy,20-only admission, source/Job authority,
allocation funding, cancellation or secret retirement. Requested flags are
explicitly labelled requested; a successful build cannot establish negotiation,
interoperability, cryptographic correctness, Java-free HDFS server compatibility,
application behavior or adoption of this dependency.

Only the isolated candidate dependency is pinned here. The application workspace,
root Cargo.lock and accepted dependency policies stay unchanged. Resolve and
inspect the exact locked build-script/proc-macro closure before cargo check.
Do not run cargo test, examples, protocol operations or service/credential code.
