#ifndef PRISENA_IMMUTABLE_PROFILE_H
#define PRISENA_IMMUTABLE_PROFILE_H

#include <stddef.h>
#include <profile.h>

#define HDFS_PROFILE_MAX_RELATIONS 64u
#define HDFS_PROFILE_MAX_DEPTH 8u
#define HDFS_PROFILE_MAX_NAME_BYTES 255u
#define HDFS_PROFILE_MAX_VALUES 16u
#define HDFS_PROFILE_MAX_VALUE_BYTES 4096u
#define HDFS_PROFILE_MAX_TOTAL_BYTES 65536u

struct hdfs_profile_bytes {
    const char *data;
    size_t len;
};

struct hdfs_profile_relation {
    const struct hdfs_profile_bytes *path;
    size_t depth;
    const struct hdfs_profile_bytes *values;
    size_t value_count;
};

/* Freeze non-secret relation data into a read-only MIT profile. See README.md
 * for caller storage, lifetime, finite limits and error invariants. */
long hdfs_profile_create(const struct hdfs_profile_relation *relations,
                         size_t relation_count, profile_t *out);

#endif
