# ORC Generator native resources

The private `prisena-orc-writer` executable statically links Apache ORC 2.3.1
and its selected C/C++ dependencies. It parses bounded private input using
nlohmann/json 3.12.0. Java, Maven, HDFS, ORC tools and upstream tests are not
part of this build. System libc++ and libSystem remain dynamic macOS libraries.

Exact source URLs and SHA-256 values are in `sources.lock.json`. Prepared
resources retain the corresponding license/notice files under `licenses/`.

| Component | License |
| --- | --- |
| Apache ORC and ORC format | Apache-2.0 |
| Protobuf | BSD-3-Clause |
| Snappy | BSD-3-Clause |
| zlib | Zlib |
| Zstandard library | BSD-3-Clause (selected from the upstream dual license) |
| LZ4 library | BSD-2-Clause |
| nlohmann/json | MIT |

The compression/protobuf versions and their archive hashes follow the fixed
Apache ORC release's `cmake_modules/ThirdpartyToolchain.cmake`. zlib follows its
exact pinned commit. The ORC source archive was checked against the Apache
release SHA-512 before recording its SHA-256 here. No library is resolved from
Homebrew or downloaded by CMake; preparation supplies every verified source.

Source archives, extracted sources and native build output remain in project
scratch and are not application resources. This resource inventory does not
establish signing, notarization or distribution acceptance for the prototype.
