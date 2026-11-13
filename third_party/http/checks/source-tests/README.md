# Actual primary HTTP source checks

This independent primary target compiles ../../src/lib.rs as crate http, rather
than treating the maintained library as a Clippy-exempt dependency. Its library
unit tests and all Rustdoc examples (including the unchanged original README
through doc-comment) therefore use the actual source. The original source
manifests/lock/licenses stay unchanged. The primary package declares the same
1.57 library floor; tests still execute on pinned 1.98.1, without an old-compiler
claim. Root alone normalizes and records this
harness lock before --locked execution.

The active application dependencies and reachable inactive constraints select
the exact application's versions/checksums; the maintained bytes source remains
the same original source. The only upstream test-only package additions are
doc-comment 0.3.4 (published original lock checksum
780955b8b195a21ab8e4ac6b60dd1dbdcec1dc6c51c0617964b08c81785e12c9) and
quickcheck 1.1.0 (original published lock checksum
95c589f335db0f6aaa168a7cd27b1fc6920f5e1470c804f814d9cd6e62a0f70b).
Quickcheck logging/regex defaults are disabled; generated inputs and property
checks stay active, avoiding an unrelated test-only logging dependency cohort.
The active rand/serde/serde_json versions are the exact application selections.
The clippy.toml preserves the source-declared Rust 1.57 API floor while Root
executes the pinned current toolchain; this is no Rust 1.57 compiler claim.

Coordinator commands after independent lock normalization:

    cargo +1.98.1 test --manifest-path checks/source-tests/Cargo.toml --lib --locked --offline -- --test-threads=1
    cargo +1.98.1 test --manifest-path checks/source-tests/Cargo.toml --doc --locked --offline
    cargo +1.98.1 test --manifest-path checks/source-tests/Cargo.toml --tests --locked --offline -- --test-threads=1
    CLIPPY_CONF_DIR=checks/source-tests cargo +1.98.1 clippy --manifest-path checks/source-tests/Cargo.toml --lib --locked --offline -- -D warnings
    cargo +1.98.1 clippy --manifest-path checks/Cargo.toml --all-targets --locked --offline -- -D warnings

Fuzz/property execution, primary source strict checks, the actual System-free
observer and normal source compatibility are component gates, never production
currency, complete outer Source/profile or paired native Reader acceptance.

The production primary --lib strict check uses the original 1.57 API floor.
The separate checks/Cargo.toml strict check uses the current harness floor because its
System generation observer and upstream random/property dependencies are test
code, not a claim that they compile on the original library toolchain.

Run the exact source/version/checksum gate after Root normalizes the lock:

    python3 checks/verify-source-cohort.py --application-lock <actual-application-Cargo.lock>

Run source ownership mutations only after the positive full primary/fixture
gates, using the same validated Bytes source and fresh unique primary targets:

    python3 checks/run-source-ownership-gates.py --work-root <persistent-provenance-dir> --target-dir <fresh-target-parent> --bytes-source <validated-bytes-source>

The before-map-payment mutant allocates the real three private arrays before
asking the original payer; the refusal regression must detect those constructor
events even though they are freed during failure. The early-map-refund mutant
releases the actual map charge before its arrays; the System-generation oracle
must reject the still-live physical allocations. The unchanged positive runs
first. Compile failures never count as behavioral RED. Source, primary library
artifact, test artifact, dep-info and direct-binary results remain in each case
provenance directory. No second Cargo test invocation selects the executable.

Before adopting the three item-local pristine-pattern annotations, Root compiles the
fully restored immutable 35-file library against this same exact harness:

    python3 checks/prove-pristine-lint-baseline.py --work-root <provenance-dir> --target-dir <fresh-target-parent> --bytes-source <validated-bytes-source>

This baseline requires exactly the original three manual_non_exhaustive and
one private needless_maybe_sized lint. It records exact archive/file hashes and
compiler JSON. This is an original-source lint result, never behavioral RED.
