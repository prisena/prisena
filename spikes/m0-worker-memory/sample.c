#include <libproc.h>
#include <mach/mach_time.h>
#include <stdint.h>
#include <sys/resource.h>
#include <time.h>

int m0_sample(int pid, uint64_t values[5]) {
    struct rusage_info_v4 usage = {0};
    struct timespec stamp;
    if (proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&usage) != 0
        || clock_gettime(CLOCK_MONOTONIC, &stamp) != 0) {
        return -1;
    }
    values[0] = (uint64_t)stamp.tv_sec * 1000000000ULL + (uint64_t)stamp.tv_nsec;
    values[1] = usage.ri_user_time + usage.ri_system_time;
    values[2] = usage.ri_phys_footprint;
    values[3] = usage.ri_resident_size;
    values[4] = usage.ri_lifetime_max_phys_footprint;
    return 0;
}

int m0_cpu_timebase(uint32_t values[2]) {
    mach_timebase_info_data_t timebase;
    if (mach_timebase_info(&timebase) != KERN_SUCCESS) return -1;
    values[0] = timebase.numer;
    values[1] = timebase.denom;
    return 0;
}
