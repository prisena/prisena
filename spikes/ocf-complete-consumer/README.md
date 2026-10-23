# Excluded Complete OCF consumer checks

This separate ordinary Cargo workspace exercises the **public** selected OCF
API. It is not an application dependency, source grant, Iceberg parser/provider
or format declaration. No official parser is invoked. The neutral leaf owns
record/schema/resource/codec checks; this consumer alone owns Header meaning,
field IDs and borrowed raw-metric refusal before normalization.

`fixtures/PROVENANCE.json` distinguishes pinned cached upstream inputs from NEW
trusted-test null/proper-Deflate/mutated containers. Source: Apache Iceberg Rust
5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3, Apache-2.0. The original Java1.4/1.5 lists
use two raw count-field spellings; neither is silently renamed. The original
PyIceberg sample has three unused bytes after each raw Deflate stream and stays
refused; the NEW proper-Deflate sample has a new hash and is not original/current
Rust writer output. Remote-looking paths in metadata are evidence, never opened.

`src/raw_metrics.rs` validates raw pairs before duplicate/negative/unknown-ID or
bound information can be discarded. `src/canonical.rs` is a trusted fixture
oracle, not a general canonical Header validator. Functional tests preserve all
records/columns/EOF, explicit source codec policy, old Avro type identity,
original typed errors and last-owner release. The requested-Layout example uses
System, counts realloc old+new overlap, positive controls and **caller-funded**
alias containers, and reads retained arrays after producer/Control release.
It measures Rust requested Layouts, not allocator usable bytes or process RSS.

After the first controlled offline lock resolution/prune (no registry identity
upgrade), run with the independent workspace's own normal target:

    cargo test --manifest-path spikes/ocf-complete-consumer/Cargo.toml --locked --offline -j1
    cargo test --manifest-path spikes/ocf-complete-consumer/Cargo.toml --locked --offline -j1 --features native-deflate
    cargo run --manifest-path spikes/ocf-complete-consumer/Cargo.toml --locked --offline -j1 --example requested_layout
    cargo run --manifest-path spikes/ocf-complete-consumer/Cargo.toml --locked --offline -j1 --example requested_layout --features native-deflate

Also run warnings-denied all-target Clippy in both modes and the actual accepting
workspace/artifact cohort gate described by the OCF guide. These commands are
required checks, not claims that current selected-source compilation has passed.
The original frozen throwaway prototype and its failed/green logs remain
separate evidence; they are not substituted for these normal Cargo builds.
