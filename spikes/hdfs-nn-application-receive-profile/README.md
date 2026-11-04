# NN application receive requested-allocation probe

This excluded, synthetic-only program measures the selected provider's synchronous
unwrap through Cargo's public compiler-artifact report. It opens no network or
credential file. It preserves the NN crate's `forbid(unsafe_code)`; the external
forwarding allocator counts requested Layout bytes, not usable size or RSS.

From the repository root, using the same target directory/feature selection as
the source cohort being checked:

```sh
cargo build -p prisena-hdfs-nn --locked --message-format=json > /tmp/nn-receive-artifacts.jsonl
python3 spikes/hdfs-nn-application-receive-profile/measure.py --artifacts /tmp/nn-receive-artifacts.jsonl --output /tmp/nn-receive-measure
```

The report includes unrotated, RRC-37 and tampered 1 MiB synthetic records and
fixed cipher/HMAC/mechanism owners. Inputs and reporting stay outside the counter
scope; all allocations made inside it retire before the scope ends. It directly
measures provider unwrap, not native caller authorization, async IO/actor owners,
allocator failure recovery or complete stack depth. Source analysis and the
production original-payer gates remain necessary. See ADR-0250 and the owning
source/verification record.
