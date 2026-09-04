# Bundled Generator runtime notices

Prisena's local test-data Generator uses Apache ORC 2.2.0 and Apache Hudi
0.15.0, distributed under the Apache License 2.0. Their public writer APIs
produce ORC files and Hudi COPY_ON_WRITE version-6 tables. This helper is a
Prisena adapter and does not imply endorsement by the Apache Software Foundation.

The included Eclipse Temurin OpenJDK 17.0.20.1+1 runtime is built from the
official macOS release using `jlink`. OpenJDK is distributed under GPLv2 with
the Classpath Exception and additional component terms. Its complete selected
module legal notices are retained under `runtime/legal/`. The matching source
release is [Eclipse Temurin 17.0.20.1+1](https://github.com/adoptium/temurin17-binaries/releases/tag/jdk-17.0.20.1%2B1);
the upstream source tag is `jdk-17.0.20.1+1_adopt` in
[adoptium/jdk17u](https://github.com/adoptium/jdk17u).

Apache ORC core 2.2.0 and its ORC-format 1.1.0 schema artifact use matching
`shaded-protobuf` classifiers. The packaged protobuf classes come from the
core artifact once; the redundant copy inside ORC-format is excluded while
its generated schema classes and notices remain. The transitive ORC 1.6.0
artifact is excluded so it cannot shadow the selected implementation.

`dependencies.lock.json` records every resolved Java runtime dependency's exact
Maven coordinates, source URL, SHA-256 and inclusion status. `licenses/` retains
embedded LICENSE, NOTICE and COPYING files plus each dependency's Maven POM,
including its license and source-project declarations. The helper JAR also
preserves combined Apache notices and the service descriptors used by the
official libraries. The runtime preparation manifest records the verified JDK
and Maven input identities and the SHA-256 of each generated resource.

The build tool Apache Maven 3.9.11 is downloaded into developer scratch and is
not included in the application. Spark, Docker, the Silo service, and the
repository's reference fixture pipelines are not inputs to this runtime.

The generated resources are implementation artifacts. Their presence does not
close Prisena's separate macOS signing, notarization, entitlement, or release
acceptance gates.
