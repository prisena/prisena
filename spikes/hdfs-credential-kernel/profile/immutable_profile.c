#include "immutable_profile.h"

#include <errno.h>
#include <stdlib.h>
#include <string.h>

struct owned_relation {
    size_t depth;
    size_t value_count;
    size_t path[HDFS_PROFILE_MAX_DEPTH];
    size_t values[HDFS_PROFILE_MAX_VALUES];
};

struct snapshot {
    size_t count;
    struct owned_relation relations[HDFS_PROFILE_MAX_RELATIONS];
    char bytes[HDFS_PROFILE_MAX_TOTAL_BYTES];
};

static void
cleanup(void *data)
{
    free(data);
}

static long
copy(void *data, void **out)
{
    struct snapshot *duplicate = malloc(sizeof(*duplicate));

    *out = NULL;
    if (duplicate == NULL)
        return ENOMEM;
    memcpy(duplicate, data, sizeof(*duplicate));
    *out = duplicate;
    return 0;
}

static long
get_values(void *data, const char *const *names, char ***out)
{
    const struct snapshot *snapshot = data;
    size_t i, j, depth = 0;
    char **values;

    *out = NULL;
    if (names == NULL)
        return PROF_BAD_NAMESET;
    while (depth <= HDFS_PROFILE_MAX_DEPTH && names[depth] != NULL)
        depth++;
    if (depth < 2 || depth > HDFS_PROFILE_MAX_DEPTH)
        return PROF_BAD_NAMESET;
    for (i = 0; i < snapshot->count; i++) {
        const struct owned_relation *relation = &snapshot->relations[i];

        if (relation->depth != depth)
            continue;
        for (j = 0; j < depth; j++) {
            if (strcmp(snapshot->bytes + relation->path[j], names[j]) != 0)
                break;
        }
        if (j != depth)
            continue;
        values = calloc(relation->value_count + 1, sizeof(*values));
        if (values == NULL)
            return ENOMEM;
        for (j = 0; j < relation->value_count; j++)
            values[j] = (char *)snapshot->bytes + relation->values[j];
        *out = values;
        return 0;
    }
    return PROF_NO_RELATION;
}

static void
free_values(void *data, char **values)
{
    (void)data;
    free(values);
}

static long
copy_bytes(struct snapshot *snapshot, size_t *used,
           const struct hdfs_profile_bytes *input, size_t cap,
           int allow_empty, size_t *offset)
{
    if (input->data == NULL || (!allow_empty && input->len == 0))
        return EINVAL;
    if (input->len > cap || input->len + 1 > sizeof(snapshot->bytes) - *used)
        return E2BIG;
    if (memchr(input->data, '\0', input->len) != NULL)
        return EINVAL;
    *offset = *used;
    memcpy(snapshot->bytes + *used, input->data, input->len);
    *used += input->len;
    snapshot->bytes[(*used)++] = '\0';
    return 0;
}

long
hdfs_profile_create(const struct hdfs_profile_relation *relations,
                    size_t relation_count, profile_t *out)
{
    struct profile_vtable vtable = {
        .minor_ver = 1,
        .get_values = get_values,
        .free_values = free_values,
        .cleanup = cleanup,
        .copy = copy
    };
    struct snapshot *snapshot;
    size_t i, j, k, prior, used = 0;
    long ret;

    if (out == NULL)
        return EINVAL;
    *out = NULL;
    if (relation_count > HDFS_PROFILE_MAX_RELATIONS)
        return E2BIG;
    if (relation_count != 0 && relations == NULL)
        return EINVAL;
    snapshot = calloc(1, sizeof(*snapshot));
    if (snapshot == NULL)
        return ENOMEM;
    snapshot->count = relation_count;
    for (i = 0; i < relation_count; i++) {
        const struct hdfs_profile_relation *input = &relations[i];
        struct owned_relation *owned = &snapshot->relations[i];

        ret = EINVAL;
        if (input->depth < 2 || input->value_count == 0 ||
            input->path == NULL || input->values == NULL)
            goto fail;
        ret = E2BIG;
        if (input->depth > HDFS_PROFILE_MAX_DEPTH ||
            input->value_count > HDFS_PROFILE_MAX_VALUES)
            goto fail;
        owned->depth = input->depth;
        owned->value_count = input->value_count;
        for (j = 0; j < input->depth; j++) {
            ret = copy_bytes(snapshot, &used, &input->path[j],
                             HDFS_PROFILE_MAX_NAME_BYTES, 0, &owned->path[j]);
            if (ret != 0)
                goto fail;
        }
        for (j = 0; j < input->value_count; j++) {
            ret = copy_bytes(snapshot, &used, &input->values[j],
                             HDFS_PROFILE_MAX_VALUE_BYTES, 1,
                             &owned->values[j]);
            if (ret != 0)
                goto fail;
            for (k = 0; k < j; k++) {
                if (strcmp(snapshot->bytes + owned->values[k],
                           snapshot->bytes + owned->values[j]) == 0) {
                    ret = EEXIST;
                    goto fail;
                }
            }
        }
        for (prior = 0; prior < i; prior++) {
            const struct owned_relation *other = &snapshot->relations[prior];

            if (other->depth != owned->depth)
                continue;
            for (k = 0; k < owned->depth; k++) {
                if (strcmp(snapshot->bytes + other->path[k],
                           snapshot->bytes + owned->path[k]) != 0)
                    break;
            }
            if (k == owned->depth) {
                ret = EEXIST;
                goto fail;
            }
        }
    }
    ret = profile_init_vtable(&vtable, snapshot, out);
    if (ret == 0)
        return 0;
fail:
    free(snapshot);
    return ret;
}
