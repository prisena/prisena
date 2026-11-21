#include <errno.h>
#include <inttypes.h>
#include <libproc.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define MIB (1024ULL * 1024ULL)
#define BATCH_BYTES (4 * MIB)
#define MAX_BATCHES 128
#define THRESHOLD_INCREASE (128 * MIB)
#ifndef M0_ABSOLUTE_THRESHOLD_MIB
#define M0_ABSOLUTE_THRESHOLD_MIB 0
#endif

struct progress {
    _Atomic unsigned start;
    _Atomic uint64_t touched;
};

static uint64_t nanos(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) {
        perror("clock_gettime");
        exit(1);
    }
    return (uint64_t)now.tv_sec * 1000000000ULL + (uint64_t)now.tv_nsec;
}

static void pause_for(unsigned milliseconds) {
    struct timespec delay = {
        .tv_sec = milliseconds / 1000,
        .tv_nsec = (milliseconds % 1000) * 1000000L,
    };
    while (nanosleep(&delay, &delay) == -1 && errno == EINTR) {}
}

static int sample(pid_t child, struct rusage_info_v4 *usage) {
    return proc_pid_rusage(child, RUSAGE_INFO_V4, (rusage_info_t *)usage);
}

static void allocate(struct progress *progress, size_t page_size) {
    while (!atomic_load_explicit(&progress->start, memory_order_acquire)) {
        pause_for(1);
    }
    // Keep each C allocation until the parent terminates this child. Page
    // writes force actual residency instead of merely reserving addresses.
    void *held[MAX_BATCHES];
    for (size_t index = 0; index < MAX_BATCHES; ++index) {
        held[index] = malloc(BATCH_BYTES);
        if (held[index] == NULL) _exit(2);
        volatile unsigned char *bytes = held[index];
        for (size_t offset = 0; offset < BATCH_BYTES; offset += page_size) {
            bytes[offset] = (unsigned char)(offset / page_size + index);
        }
        atomic_store_explicit(&progress->touched, (index + 1) * BATCH_BYTES,
                              memory_order_release);
    }
    for (;;) pause_for(100);
}

static int trial(unsigned interval_ms, unsigned index, size_t page_size) {
    struct progress *progress = mmap(NULL, page_size, PROT_READ | PROT_WRITE,
                                     MAP_ANON | MAP_SHARED, -1, 0);
    if (progress == MAP_FAILED) return -1;
    atomic_init(&progress->start, 0);
    atomic_init(&progress->touched, 0);
    if (!atomic_is_lock_free(&progress->touched)) {
        munmap(progress, page_size);
        return -1;
    }
    const pid_t child = fork();
    if (child == 0) allocate(progress, page_size);
    if (child < 0) {
        munmap(progress, page_size);
        return -1;
    }

    struct rusage_info_v4 before = {0};
    struct rusage_info_v4 observed = {0};
    const int baseline_status = sample(child, &before);
    const uint64_t threshold = M0_ABSOLUTE_THRESHOLD_MIB
        ? (uint64_t)M0_ABSOLUTE_THRESHOLD_MIB * MIB
        : before.ri_phys_footprint + THRESHOLD_INCREASE;
    uint64_t sampled_at = 0, previous_at = nanos(), interval_at_detection = 0;
    uint64_t touched_at_detection = 0;
    unsigned observations = 0;
    const uint64_t start = previous_at;
    atomic_store_explicit(&progress->start, 1, memory_order_release);

    while (baseline_status == 0 && nanos() - start < 1500000000ULL) {
        pause_for(interval_ms);
        if (sample(child, &observed) != 0) break;
        sampled_at = nanos();
        ++observations;
        if (observed.ri_phys_footprint > threshold) {
            interval_at_detection = sampled_at - previous_at;
            touched_at_detection = atomic_load_explicit(&progress->touched, memory_order_acquire);
            break;
        }
        previous_at = sampled_at;
    }

    // This PID was returned by fork above and is ours until waitpid reaps it.
    const int signal_status = kill(child, SIGKILL);
    const uint64_t signaled_at = nanos();
    struct rusage_info_v4 after_signal = {0};
    const int end_sample_status = sample(child, &after_signal);
    int status = 0;
    pid_t reaped;
    do {
        reaped = waitpid(child, &status, 0);
    } while (reaped == -1 && errno == EINTR);
    const uint64_t touched_at_reap = atomic_load_explicit(&progress->touched, memory_order_acquire);
    munmap(progress, page_size);

    if (baseline_status != 0 || signal_status != 0 || reaped != child
        || !WIFSIGNALED(status) || WTERMSIG(status) != SIGKILL
        || observed.ri_phys_footprint <= threshold) {
        fprintf(stderr, "watchdog trial %u/%u did not observe and reap its limit crossing\n",
                interval_ms, index);
        return -1;
    }

    printf("{\"intervalMs\":%u,\"trial\":%u,\"pageBytes\":%zu,"
           "\"baselineFootprint\":%" PRIu64 ",\"threshold\":%" PRIu64 ","
           "\"detectedFootprint\":%" PRIu64 ",\"detectedResident\":%" PRIu64 ","
           "\"overshoot\":%" PRIu64 ",\"samples\":%u,"
           "\"lastIntervalNs\":%" PRIu64 ",\"detectionNs\":%" PRIu64 ","
           "\"signalDelayNs\":%" PRIu64 ",\"touchedAtDetection\":%" PRIu64 ","
           "\"touchedAtReap\":%" PRIu64 ",\"touchCap\":%" PRIu64 ","
           "\"postSignalLifetimeFootprint\":%" PRIu64 "}\n",
           interval_ms, index, page_size, before.ri_phys_footprint, threshold,
           observed.ri_phys_footprint, observed.ri_resident_size,
           observed.ri_phys_footprint - threshold, observations, interval_at_detection,
           sampled_at - start, signaled_at - sampled_at, touched_at_detection,
           touched_at_reap, (uint64_t)(MAX_BATCHES * BATCH_BYTES),
           end_sample_status == 0 ? after_signal.ri_lifetime_max_phys_footprint : 0);
    return 0;
}

int main(void) {
    const long page_size = sysconf(_SC_PAGESIZE);
    if (page_size <= 0) return 1;
    const unsigned intervals[] = {2, 5, 10, 20, 50, 100};
    for (size_t index = 0; index < sizeof(intervals) / sizeof(intervals[0]); ++index) {
        for (unsigned round = 0; round < 10; ++round) {
            if (trial(intervals[index], round, (size_t)page_size) != 0) return 1;
        }
    }
    return 0;
}
