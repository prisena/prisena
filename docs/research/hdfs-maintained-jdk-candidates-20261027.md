# Maintained Java 17 candidates for the controlled HDFS server

2026-10-27. **Primary-source research; next isolated qualification candidate,
not a shipping baseline or dependency selection.** [ADR-0231](../decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md)
accepts the maintained Java-base/paired-module/DataNode route. This note supplies
candidate identities for [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826);
it adopts no runtime, patch artifact, application capability or production deployment.
[Controlled DataNode](../HDFS_CONTROLLED_DATANODE.md) owns integration gates.

## Recommendation and date scope

Use **Eclipse Temurin 17.0.21+9, Linux aarch64 HotSpot JDK**, as the next isolated
source/build qualification candidate. Its official platform asset was published
before the client date2026-10-27, and its vendor metadata identifies both JDK
source and build recipe. This recommendation follows those current identities,
not the availability of the old experimental image. The cached
Temurin17.0.18+8 used by the [finite metadata/RFC4752 experiment](../../spikes/hdfs-jdk-metadata/rfc4752-positive/README.md)
remains historical evidence; its overlays and results transfer no qualification.

Hadoop3.5.0 explicitly requires Java17 on servers and supports Java17/21 on
clients. That major-version requirement does not qualify a vendor, arm64 build,
the controlled modules or the shared DataNode JVM. [Hadoop3.5.0 overview](https://hadoop.apache.org/docs/r3.5.0/index.html#Java_17_Support)

Official publication times below are UTC observations from release/asset APIs.
They are compatible with the client date; no future release is assumed. A
roadmap's planned release, a mutable `latest` label and a source commit date are
not platform binary publication evidence. In particular, the Temurin support
table still lists the August update as latest while the October asset is already
published. [Temurin support roadmap](https://adoptium.net/support/),
[exact October release assets](https://github.com/adoptium/temurin17-binaries/releases/expanded_assets/jdk-17.0.21%2B9)

## Exact Temurin candidate and provenance

| Item | Observed official identity |
| --- | --- |
| Vendor/runtime | Eclipse Adoptium, Temurin17.0.21+9, Linux/aarch64, HotSpot, JDK. The vendor metadata records Java release date2026-10-20. |
| Release publication | `jdk-17.0.21+9`, published2026-10-22T17:28:09Z. |
| Platform asset publication | Created2026-10-26T11:35:29Z; updated2026-10-26T11:35:38Z. |
| Binary archive | [OpenJDK17U-jdk_aarch64_linux_hotspot_17.0.21_9.tar.gz](https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21%2B9/OpenJDK17U-jdk_aarch64_linux_hotspot_17.0.21_9.tar.gz),192336814 bytes; published SHA-256 `3e4eca7ead088f080af1476007decf010a240a1eb4e1e78c54fa32fbcc347084`. |
| Binary metadata | [The platform `.tar.gz.json`](https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21%2B9/OpenJDK17U-jdk_aarch64_linux_hotspot_17.0.21_9.tar.gz.json),29166 bytes; SHA-256 `9f28423f19f30e540ef6fd17bcabf20c4a04928ad6e84f214319fca711a0d579`. |
| Official JDK source archive | [OpenJDK17U-jdk-sources_17.0.21_9.tar.gz](https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21%2B9/OpenJDK17U-jdk-sources_17.0.21_9.tar.gz),109791166 bytes; created2026-10-22T17:28:45Z; published SHA-256 `89a455fa83b19e3a166bca47a465d51712441be607543dd465083ef2437a426d`. |

These values come from the [official release API](https://api.github.com/repos/adoptium/temurin17-binaries/releases/tags/jdk-17.0.21%2B9)
and the linked platform metadata. Binary/source archives were not downloaded;
their hashes are published assertions, not locally recomputed archive hashes.
The metadata JSON was read in memory. Signature assets exist, but signatures and
their trusted signing identities were not verified.

The platform JSON declares `scmRef=jdk-17.0.21+9_adopt` and binds:

- Vendor JDK source [551f220d8884e13cfd14f4ec8845d83e6e30d951](https://github.com/adoptium/jdk17u/commit/551f220d8884e13cfd14f4ec8845d83e6e30d951),
  committed2026-10-20T22:42:49Z.
- Vendor build recipe [1cf43d7a3e77886bfea7d550a902e151a87d724d](https://github.com/adoptium/temurin-build/commit/1cf43d7a3e77886bfea7d550a902e151a87d724d),
  committed2026-10-21T15:00:27Z.

The [vendor tag ref](https://api.github.com/repos/adoptium/jdk17u/git/ref/tags/jdk-17.0.21%2B9_adopt)
names annotated tag object `ac59039aac2fdc18a92d99a38520ca1fe0162ea3`;
the [tag object](https://api.github.com/repos/adoptium/jdk17u/git/tags/ac59039aac2fdc18a92d99a38520ca1fe0162ea3)
resolves to that vendor source commit and reports an unsigned tag. The
[upstream OpenJDK tag](https://api.github.com/repos/openjdk/jdk17u/git/tags/d84b9c8b1d7dfa420801a3f4b80905722aff3b5c)
`jdk-17.0.21+9` resolves to `e8adc958475b92b9f251145c6ce20532be16d806`.
These distinct identities require reconciliation; the vendor merge message is
not a complete source-delta audit.

Do not substitute GitHub's generated “Source code” archives of the
`temurin17-binaries` repository: that repository's release commit is not the JDK
source. Its GitHub verified-commit badge also does not verify a downloaded JDK.

## Support and the current trust-store distinction

Temurin documents quarterly maintenance/security updates, additional CSPU
releases when OpenJDK produces them, and Java17 availability at least through
October2027. Its community commitment is issue triage and fixes in subsequent
releases; an SLA requires a separate commercial provider. Build/test publication
may lag upstream by up to three weeks. These are stated support policies, not
guarantees for this project's derivative. [Temurin support](https://adoptium.net/support/)

The current security check must account for the October eMudhra incident.
Oracle's [October21 alert](https://www.oracle.com/security-alerts/alert-cve-2026-91403.html)
and [October24 follow-up](https://www.oracle.com/security-alerts/alert-cve-2026-114820.html)
describe successive trust changes; the version string17.0.21 alone cannot prove
coverage. Temurin's [maintainer response](https://github.com/adoptium/temurin/issues/317#issuecomment-6319622384)
states that the release uses Mozilla NSS3.131.1 certificate data, removing roots
associated with compromised intermediates through
[the vendor build change](https://github.com/adoptium/temurin-build/pull/4587).
The exact metadata-bound build commit above is that NSS update.

The [October26 maintainer clarification](https://github.com/adoptium/temurin/issues/317#issuecomment-6420426926)
also distinguishes Mozilla's retained trust in G1 from Oracle's broader root
removal/checker policy. Do not label an Oracle-specific checker result as proof
of Temurin remediation or failure. Preserve and review the exact vendor
certificate-data/build inputs and chosen trust policy. The actual candidate
`cacerts` bytes and behavior were not inspected or tested here; the vendor
response is provenance evidence, not local runtime acceptance or a general
claim that the candidate has no vulnerabilities.

## Maintained alternative: Amazon Corretto

The [official release](https://github.com/corretto/corretto-17/releases/tag/17.0.21.0.10)
provides **Corretto17.0.21.0.10**, published2026-10-23T05:48:43Z. Its source tag
resolves to [c131a61f3872c4fed064de6e7fcb65e5069af445](https://github.com/corretto/corretto-17/commit/c131a61f3872c4fed064de6e7fcb65e5069af445).
The [versioned changelog](https://github.com/corretto/corretto-17/blob/17.0.21.0.10/CHANGELOG.md)
declares release dateOctober20 and an OpenJDK17.0.21+9 baseline with additional
vendor changes. That declared date is distinct from GitHub publication.

The exact [amazon-corretto-17.0.21.0.10-linux-aarch64.tar.gz](https://corretto.aws/downloads/resources/17.0.21.0.10/amazon-corretto-17.0.21.0.10-linux-aarch64.tar.gz)
has published SHA-256
`495a5365af108172503c75d68476d5e8e4b0ff049908afc64feecb54b170de4c`;
the release links its [detached signature](https://corretto.aws/downloads/resources/17.0.21.0.10/amazon-corretto-17.0.21.0.10-linux-aarch64.tar.gz.sig).
Neither artifact was downloaded or verified. Archive size and the complete
vendor build/tool/source correspondence were not established in this research.

AWS's [support calendar](https://aws.amazon.com/corretto/faqs/)
lists a last planned Corretto17 update in July2029 and end of life in
October2029. Its [LTS description](https://docs.aws.amazon.com/corretto/latest/corretto-17-ug/what-is-corretto-17.html)
promises no-cost security/performance updates, planned quarterly with urgent
fixes outside that cycle; support-plan assistance is separate. This longer
stated horizon makes Corretto a real alternative, but switching vendors requires
its own complete delta and artifact qualification.

The Corretto [maintainer's issue response](https://github.com/corretto/corretto-17/issues/283)
states that17.0.21.0.10 fixes CVE-2026-91403. The
[Amazon Linux advisory page](https://explore.alas.aws.amazon.com/CVE-2026-91403.html)
was still modifiedOctober22 and listed pending package fixes when read, so its
status must not override the later release response or qualify every package.
The later October24 trust-policy coverage is separately unverified here. No
numeric comment anchor is asserted for the Corretto response.

## Next qualification boundary

Before any delivery selection, obtain and verify the chosen archives/signatures
against independently established release trust; inventory complete source,
modes, notices, vendor/build/certificate inputs and the actual runtime/module/
loading closure. Rebase and review the two-source metadata seam on that exact
base, regenerate both overlays, and establish new diagnostic/class/JAR evidence.
Old experimental binaries, source similarity and vendor Java compatibility do
not supply those proofs.

Then qualify actual startup/origins, same-context metadata and normal RFC4752,
NN/DN/token behavior, ordinary-client coexistence, bounds, funding, lifecycle and
whole-unit update/rollback under the owning guides. The separate ordinary port,
Prisena20-only NN/DN privacy and no fallback remain binding. Native/product and
distribution adoption remain open. No authentication, compiler, service,
container, binary download, security probe or stopped validation was executed by
this research; only official documentation, release APIs and public metadata
were read. No root dependency or historical proof input changes accompany it.
