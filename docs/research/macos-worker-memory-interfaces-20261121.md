# macOS Worker memory interfaces and codec allocation paths

The public macOS interfaces support sampling a Worker’s physical footprint
and limiting virtual mapping growth. M0 uses the footprint reading as an
observation, with scheduler and termination delay measured separately. The
Rust allocator counter measures requested bytes on its own allocation path.
DuckDB, the bundled C Zstandard library, and the bundled XZ library contribute
native allocations when their paths execute. [M0 · #1068](https://github.com/prisena/prisena/issues/1068)

This note uses Prisena source `891e7656c75e464ed0b557bb27d6768e071eb1ea`,
an arm64 macOS 27.0.1 host (26A434, Darwin 27.0.0), and the local macOS 27.2
SDK. The SDK headers and the local experiment establish the observed host
behavior. Apple’s published XNU source explains the mechanisms and is
independent of the running kernel build.

## Observe the Worker

| Interface | Reading and scope |
| --- | --- |
| `proc_pid_rusage(pid, RUSAGE_INFO_V4, ...)` | The public SDK’s `<libproc.h>` marks the function available on macOS since 10.9. It takes a PID, including a live process or a zombie, and reports success separately from the returned fields. `ri_phys_footprint` and `ri_resident_size` are current byte readings. `ri_lifetime_max_phys_footprint` is the process’s high-water reading since launch, so a previous workload can own that peak. XNU fills `ri_interval_max_phys_footprint` under `CONFIG_LEDGER_INTERVAL_MAX`. [Apple’s V4 fields](https://developer.apple.com/documentation/kernel/rusage_info_v4) · [XNU V4 collection](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c#L3169-L3223) |
| `proc_pidinfo(pid, PROC_PIDTASKINFO, ...)` and `task_info(..., TASK_VM_INFO, ...)` | The existing probe reads thread count with `PROC_PIDTASKINFO` and checks the returned struct length. The same flavor has a separate virtual-size field. `TASK_VM_INFO` exposes VM readings to a caller that already owns the required Mach task right. [Worker resource probe](../../crates/prisena-default-worker/src/host_policy_probes.rs#L89-L123) · [Mach task-info structure](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/task_info.h) |
| Dispatch memory-pressure events | The public Dispatch source reports system-wide pressure transitions. A handler can prompt cleanup. It carries system pressure state and has no PID or per-Worker byte threshold. [Apple’s Dispatch source](https://developer.apple.com/documentation/dispatch/dispatch_source_type_memorypressure) |

Physical footprint is a kernel accounting charge. Apple’s Instruments guide
describes dirty pages and their compressed or swapped charges as footprint,
with the charge for compressed or swapped pages based on their original size.
RSS counts pages currently resident, which can include clean file-backed or
shared-library pages. A Rust requested-byte counter describes the allocator
requests made through the selected Rust allocator. Native allocations, page
faults, mappings, allocator rounding and cached memory can affect the process
readings independently. Report all three metrics separately.
[Apple’s VM Tracker explanation](https://developer.apple.com/documentation/xcode/analyzing-the-memory-usage-of-your-metal-app)

For the watchdog, use the current footprint from the supervised Worker’s
process sample. Measure the actual intervals and the time to observe exit
after a termination request. Keep process identity and confirmed reap in
the supervision path. Use a failed sample as an unavailable observation.
A sampled threshold gives a trigger condition, with crossings between
observations and additional growth before exit addressed by the M0
overshoot measurements. Treat the lifetime peak as belonging to the complete
process run. [Worker spawn and reap ownership](../../crates/prisena-format-plugin-host/src/supervision.rs#L822-L839) · [Resource probe](../../crates/prisena-default-worker/src/host_policy_probes.rs#L72-L123)

## Resource controls in the public surface

| Control | Effective scope |
| --- | --- |
| `setrlimit(RLIMIT_AS)` and `RLIMIT_RSS` | The inspected SDK’s `<sys/resource.h>` assigns `RLIMIT_AS` resource number 5 and gives `RLIMIT_RSS` the same number as a compatibility alias. Published XNU sets the VM map’s size limit and returns `EINVAL` if the existing map exceeds the proposed limit. The mapping path can refuse further virtual mappings. The archive Apple manual’s RSS wording describes an older interface. [Apple’s archived manual](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/setrlimit.2.html) · [XNU SDK-equivalent definitions](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource.h) · [XNU resource handling](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c#L1560-L1567) · [XNU mapping checks](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/vm/vm_map.c#L3450-L3497) |
| `setrlimit(RLIMIT_DATA)`, `RLIMIT_MEMLOCK` and `RLIMIT_STACK` | Published XNU also checks the data limit in its VM mapping path. The wired-memory resource applies to user-locked pages. The stack resource controls the process stack region, subject to the kernel’s stack maximum and custom-stack handling. These controls target virtual mapping, wired pages or stack growth. [XNU resource handling](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c#L1426-L1459) · [XNU wired-memory handling](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c#L1590-L1596) |
| `launchd.plist` resource limits | The documented soft and hard resource dictionaries apply `setrlimit` variables to launchd jobs. Prisena’s Worker is a directly supervised `posix_spawn` child. [Apple’s launchd manual source](https://github.com/apple-oss-distributions/launchd/blob/main/man/launchd.plist.5) · [Prisena’s spawn path](../../crates/prisena-format-plugin-host/src/supervision.rs#L808-L835) |
| `os_proc_available_memory` and memory-limit entitlements | The inspected `<os/proc.h>` marks this advisory current-app reading unavailable on macOS. Apple’s increased-memory-limit entitlement requests a higher system limit on supported devices. It accepts a Boolean, so it supplies no configurable footprint ceiling for a supervised Worker. [Apple’s available-memory interface](https://developer.apple.com/documentation/os/os_proc_available_memory) · [Apple’s entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.kernel.increased-memory-limit) |

The checked public types and callable interfaces supply process observations
and resource-specific controls. Numeric physical-footprint setters for a
supervised child are outside this audited public surface. XNU includes
internal memorystatus memory-limit controls, and the installed public SDK has
no `kern_memorystatus.h` or documented equivalent setter. The reviewed
deployment keeps private SPI out. [XNU internal memory-limit controls](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/kern_memorystatus.h#L442-L455) · [Apple’s platform memory-pressure guidance](https://developer.apple.com/documentation/xcode/identifying-high-memory-use-with-jetsam-event-reports)

### Bounded check of the mapping limits

A fresh terminal process mapped 32 MiB of anonymous memory and left it
untouched. It read its virtual size with `PROC_PIDTASKINFO`, set the selected
resource’s soft limit to that size plus 16 MiB, then tried another 32 MiB map.
Both cases refused the second map with `ENOMEM`. Writing one byte per page
in the original mapping charged another 32 MiB of physical footprint while
the virtual size stayed fixed. All values below are bytes except errno.

| Resource | Virtual size before and after writes | Soft limit | Extra map errno | RSS before → after | Footprint before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| `RLIMIT_RSS` / `RLIMIT_AS` (5) | 500,545,945,600 | 500,562,722,816 | 12 | 1,671,168 → 35,258,368 | 1,196,392 → 34,800,000 |
| `RLIMIT_DATA` (2) | 500,545,077,248 | 500,561,854,464 | 12 | 1,671,168 → 35,258,368 | 1,196,392 → 34,800,000 |

This checks ordinary anonymous mappings in an independent arm64 process on
the host above. It illustrates why setting the same number for a useful
footprint threshold and a VM-map threshold would describe different
resources.

To reproduce, save this probe as `probe.c` in a disposable directory. Run
`xcrun clang -Wall -Wextra -Werror -O2 probe.c -o probe`, then `./probe rss`
and `./probe data`. Each invocation confines its resource change to its own
process.

```c
#include <errno.h>
#include <inttypes.h>
#include <libproc.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <unistd.h>

static uint64_t virtual_size(void) {
    struct proc_taskinfo info = {0};
    int size = proc_pidinfo(getpid(), PROC_PIDTASKINFO, 0, &info, sizeof(info));
    return size == sizeof(info) ? info.pti_virtual_size : 0;
}

static void sample(const char *label) {
    struct rusage_info_v4 info = {0};
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)&info)) {
        perror("proc_pid_rusage");
        return;
    }
    printf("%s virtual=%" PRIu64 " rss=%" PRIu64 " footprint=%" PRIu64 "\n",
        label, virtual_size(), info.ri_resident_size, info.ri_phys_footprint);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const int resource = strcmp(argv[1], "rss") == 0 ? RLIMIT_RSS : RLIMIT_DATA;
    const size_t length = 32 * 1024 * 1024;
    struct rlimit limit;
    if (getrlimit(resource, &limit)) return 3;
    void *original = mmap(NULL, length, PROT_READ | PROT_WRITE,
        MAP_ANON | MAP_PRIVATE, -1, 0);
    if (original == MAP_FAILED) return 4;
    sample("mapped");
    uint64_t mapped_size = virtual_size();
    if (!mapped_size) return 5;
    limit.rlim_cur = mapped_size + length / 2;
    if (setrlimit(resource, &limit)) {
        perror("setrlimit");
        return 6;
    }
    printf("resource=%d AS=%d RSS=%d soft_limit=%" PRIu64 "\n",
        resource, RLIMIT_AS, RLIMIT_RSS, (uint64_t)limit.rlim_cur);
    errno = 0;
    void *extra = mmap(NULL, length, PROT_READ | PROT_WRITE,
        MAP_ANON | MAP_PRIVATE, -1, 0);
    int map_errno = errno;
    printf("extra_mmap_ok=%d errno=%d\n", extra != MAP_FAILED, map_errno);
    size_t page = (size_t)getpagesize();
    for (size_t i = 0; i < length; i += page) {
        ((volatile unsigned char *)original)[i] = (unsigned char)(i / page);
    }
    sample("dirtied original");
    if (extra != MAP_FAILED) munmap(extra, length);
    munmap(original, length);
    return 0;
}
```

## Allocation paths in the pinned Worker selections

The locked arm64 Cargo normal/build graphs for the 14 checked-in
selections all resolve C Zstandard 1.5.7 via `zstd-sys 2.0.16+zstd.1.5.7`,
C liblzma via `liblzma-sys 0.4.7` with `static`, Rust `lz4_flex 0.14.0`,
and `bzip2 0.6.1` with `libbz2-rs-sys 0.2.5` and `rust-allocator`. The
checked-in default and Delta selections have the same named codec graph.
The ORC, format, and all-formats selections also resolve `lz4_flex 0.11.6`.
DuckDB and all-formats select `libduckdb-sys 1.20000.0`. Paimon and all-formats
enable Zstandard’s experimental bindings for the static context. ORC,
Iceberg, format, and all-formats enable the legacy and dictionary-builder
features of the Cargo Zstandard dependency. These are feature-resolution
facts. Attribute a codec’s memory to an individual Job only with evidence
of that Job’s decode or encode path. M0 measured entire operations and their native process
readings.
[Lockfile](../../Cargo.lock) · [Worker feature selection](../../scripts/build-worker.ts)

For the default selection the command below captures the dependency and
feature evidence. To check a development selection, use its
`plugin-<id>` list plus the flags derived by the Worker builder.

```sh
cargo tree --locked --offline -p prisena-default-worker --no-default-features \
  --target aarch64-apple-darwin --edges normal,build \
  --features plugin-parquet,query,generate --prefix none --format '{p}|{f}'
```

| Backend | Actual allocation path and what the backend can limit |
| --- | --- |
| DuckDB C++ | `libduckdb-sys 1.20000.0` selects `bundled,capi-v1` without default features. Its exact archive’s standard allocator calls C `malloc`. Prisena verifies the native settings `memory_limit=64MiB`, `threads=1`, and `max_temp_directory_size=0B`. The first limits the buffer manager. Vectors, query result storage, and some algorithm state can be allocated outside it. Thread and spill settings have separate effects. The native base compiles its embedded Zstandard 1.5.6. The archive assigns `third_party/lz4/lz4.cpp` to the optional DuckDB Parquet extension, which these features leave disabled. [Native feature selection](../../crates/prisena-duckdb/Cargo.toml) · [Native configuration](../../crates/prisena-duckdb/src/native.rs#L135-L155) · [Pinned archive identity and scope](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md) · [DuckDB’s buffer manager limit](https://duckdb.org/docs/stable/configuration/pragmas#memory-limit) |
| Cargo Zstandard | The C codec allocates dynamic context storage through its native allocator. Parquet 59.3.0 uses bulk compression and decompression contexts. The Zstandard API’s `ZSTD_d_windowLogMax` constrains streaming history storage, and the checked Arrow Avro and ORC decoders set it to 23, giving an 8 MiB window. Those callers limit decoded output separately. Paimon’s finite metadata profile uses a caller-owned static context with a 128 KiB workspace ceiling, a preflight 8 MiB frame window ceiling and a 1 MiB output ceiling. The static-context rule covers that context body and its qualified call path. [Parquet 59.3.0 codec source](https://docs.rs/crate/parquet/59.3.0/source/src/compression.rs) · [Zstandard 1.5.7 streaming window](https://github.com/meta/zstd/blob/v1.5.7/lib/zstd.h#L595-L602) · [Static contexts](https://github.com/meta/zstd/blob/v1.5.7/lib/zstd.h#L1682-L1709) · [Checked Avro](../../third_party/arrow-avro/src/compression.rs#L120-L147) · [Checked ORC](../../third_party/orc-rust/src/bounded/compression.rs#L110-L125) · [Paimon qualification](paimon-zstd-native-qualification-20261026.md) |
| LZ4 | The selected Parquet and ORC Rust codec packages are `lz4_flex`. The checked ORC decoder calls its `decompress_into` API with caller-owned output storage sized from the admitted bound. That bounds the output for the call. Rust allocation paths belong to the Rust counter. The LZ4 C safe decoder also accepts a destination capacity, applicable to C callers of that API. [lz4_flex 0.14.0 source](https://docs.rs/crate/lz4_flex/0.14.0/source/src/lib.rs) · [Checked ORC](../../third_party/orc-rust/src/bounded/compression.rs#L98-L114) · [Upstream LZ4 C decoder](https://github.com/lz4/lz4/blob/v1.9.4/lib/lz4.h) |
| liblzma / XZ | `liblzma-sys 0.4.7` with `static` compiles its bundled XZ Utils 5.8.3 C source. The usual decoder allocator uses native allocation. liblzma’s `memlimit` argument belongs to the configured decoder. The checked Avro streaming decoder sets it to 64 MiB and separately bounds decoded output. Use that limit only when reporting the checked Avro path. [Pinned build script](https://docs.rs/crate/liblzma-sys/0.4.7/source/build.rs) · [XZ decoder and memory-limit API](https://github.com/tukaani-project/xz/blob/v5.8.3/src/liblzma/api/lzma/container.h#L683-L711) · [Allocator API](https://github.com/tukaani-project/xz/blob/v5.8.3/src/liblzma/api/lzma/base.h) · [Checked Avro](../../third_party/arrow-avro/src/compression.rs#L139-L147) |
| Bzip2 | `bzip2 0.6.1` selects the Rust `libbz2-rs-sys 0.2.5` backend with its Rust allocator. The C-compatible API alone says nothing about its allocator. The backend derives its internal block workspace from the validated block-size code and has a lower-level custom allocator API. The selected high-level decoder uses normal workspace mode. The checked Avro caller caps decoded output; its Rust decode workspace belongs to the Rust allocator counter. [Bzip2 0.6.1 manifest](https://docs.rs/crate/bzip2/0.6.1/source/Cargo.toml) · [Published Rust backend source](https://static.crates.io/crates/libbz2-rs-sys/libbz2-rs-sys-0.2.5.crate) · [Checked Avro](../../third_party/arrow-avro/src/compression.rs#L129-L134) |

### Where each plugin calls the native backends

These are the named codec and database routes for the admitted local
profiles at the measured source. The pinned graph above also includes
dependencies that a given plugin does not call. The measured Parquet
and Delta workflows exercised two of these profiles.

| Plugin | Callable path and limit | M0 workload |
| --- | --- | --- |
| Parquet | Ordinary Parquet data decoding and Zstd Generate can call the native C Zstandard codec. The bulk reader sizes the destination from the page data. Dynamic C context requests sit outside its output check. The selected LZ4 implementation is Rust. [Parquet codec dispatch](https://docs.rs/crate/parquet/59.3.0/source/src/compression.rs) · [Preview reader](../../crates/prisena-parquet/src/inspection.rs#L1956-L1976) · [Generator selection](../../crates/prisena-generator/src/writers/parquet.rs) | The tracked fixture has 180 ZSTD Column Chunks. Open captures structure. Preview and Query read data. |
| CSV | Open and Preview read plain CSV/TSV from the original input. Query uses the plain DataFusion CSV source. The named native codecs in the graph are inherited dependencies for this path. [Preview and Query bindings](../../plugins/formats/csv/native/src/lib.rs#L483-L511) | Outside the workload set. |
| ORC | ZSTD metadata and checked stripe-data paths reach C Zstandard with the 8 MiB window limit and independently bounded output. LZ4 is Rust with a pre-sized output buffer. [Metadata decoder](../../crates/prisena-orc/src/compression.rs#L108-L123) · [Checked row decoder](../../third_party/orc-rust/src/bounded/compression.rs#L98-L125) | Outside the workload set. |
| Avro | Open checks OCF framing. Decoded Block views and checked rows can reach C Zstandard and C liblzma. The checked decoder uses the 8 MiB Zstd window and 64 MiB XZ decoder limits, plus independent decoded-output limits. Bzip2 uses the Rust backend. [Avro limits and Block view](../../crates/prisena-avro/README.md) · [Checked codec dispatch](../../third_party/arrow-avro/src/compression.rs#L120-L147) | Outside the workload set. |
| Delta | The ordinary checkpoints and checked data ranges use the shared physical helper's UNCOMPRESSED and Rust Snappy Page subset. Retained CDF reads captured declarations and calls no data codec. Native codecs elsewhere in the selected graph are outside those paths. [Checkpoint reader](../../crates/prisena-delta/src/checkpoint_rows.rs#L675-L688) · [Data range preparation](../../plugins/formats/delta/native/src/range_reader.rs#L463-L483) · [Physical codec gate](../../crates/prisena-parquet-admission/src/physical/pages.rs#L138-L144) | Version 0 JSON and the 601-row Parquet member with 50 uncompressed Column Chunks. [Fixture exporter](../../plugins/formats/delta/native/host_tests/document.rs#L405-L417) |
| Iceberg | Complete list and manifest readers admit Null and strict raw Deflate with Rust zlib-rs. Compiled Zstd, Bzip2 and XZ paths are outside that codec policy. Checked held data/delete readers use the shared UNCOMPRESSED and Rust Snappy Page subset. [Complete codec policy](../TABLE_FORMAT_PLUGIN_PLAN.md) · [Held range preparation](../../plugins/formats/iceberg/native/src/row_runtime/ranges.rs#L745-L771) | Outside the workload set. |
| Hudi | Checked v6 COW and MOR Parquet data use UNCOMPRESSED, Rust Snappy and the bounded one-member GZIP profile backed by Rust miniz_oxide. The admitted MOR Delete block is separate, and AvroData blocks refuse. The listed native libraries are outside these codec paths. [v6 COW scan](../../plugins/formats/hudi/native/src/row_source/scan.rs#L158-L166) · [MOR scan](../../plugins/formats/hudi/native/src/row_source/mor_scan.rs#L624-L631) · [GZIP helper](../../crates/prisena-parquet-admission/src/physical/gzip.rs) · [MOR scope](../HUDI_PLUGIN_PLAN.md) | Outside the workload set. |
| Paimon | Selected OCF metadata can call C Zstandard through the qualified 128 KiB caller-owned static context and independent 8 MiB window and 1 MiB output limits. Checked append and primary-key Parquet data use UNCOMPRESSED and Rust Snappy under their separate physical codec gate. [Static context limits](../../crates/prisena-paimon/src/zstd.rs#L13-L18) · [Append and PK profile](../../plugins/formats/paimon/native/README.md) | Outside the workload set. |
| DuckDB | Catalog, Preview and Query enter the private bundled C++ engine, which can use C allocation outside Rust. The core includes the C Zstandard 1.5.6 storage decoder. The 64 MiB buffer manager setting and separate thread and spill settings apply under ADR-0218. [Native settings](../../crates/prisena-duckdb/src/native.rs#L135-L155) · [Qualified boundary](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md) | Outside the workload set. |

Stack, VM, allocator overhead, and other native work also contribute to
process readings. A compiled dependency describes a possible backend.
Attribution to an actual Job requires evidence from that Job's decode
or encode path. M0 measured entire operations and their native process
readings.
