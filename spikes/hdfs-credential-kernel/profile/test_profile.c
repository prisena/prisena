#include "immutable_profile.h"

#include <errno.h>
#include <krb5.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BYTES(s) { (s), sizeof(s) - 1 }
#define CHECK(expr) do { \
    if (!(expr)) { \
        fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #expr); \
        exit(1); \
    } \
} while (0)

static profile_t
realm_profile(const char *realm, size_t realm_length)
{
    const struct hdfs_profile_bytes path[] = {
        BYTES("libdefaults"), BYTES("default_realm")
    };
    const struct hdfs_profile_bytes values[] = { { realm, realm_length } };
    const struct hdfs_profile_relation relation = { path, 2, values, 1 };
    profile_t profile = NULL;

    CHECK(hdfs_profile_create(&relation, 1, &profile) == 0);
    return profile;
}

static void
expect_realm(profile_t profile, const char *expected)
{
    char *realm = NULL;

    CHECK(profile_get_string(profile, "libdefaults", "default_realm", NULL,
                             NULL, &realm) == 0);
    CHECK(realm != NULL && strcmp(realm, expected) == 0);
    profile_release_string(realm);
}

static void
caller_input_and_returned_values_cannot_mutate_the_snapshot(void)
{
    const char *names[] = { "libdefaults", "default_realm", NULL };
    const struct hdfs_profile_bytes source[] = {
        BYTES("libdefaults"), BYTES("default_realm"), BYTES("FROZEN.EXAMPLE")
    };
    struct hdfs_profile_bytes input[3];
    struct hdfs_profile_relation relation = { input, 2, input + 2, 1 };
    profile_t profile = NULL;
    char **values = NULL;
    size_t i;

    /* These readable byte spans intentionally have no trailing NUL. */
    for (i = 0; i < 3; i++) {
        char *bytes = malloc(source[i].len);

        CHECK(bytes != NULL);
        memcpy(bytes, source[i].data, source[i].len);
        input[i].data = bytes;
        input[i].len = source[i].len;
    }
    CHECK(hdfs_profile_create(&relation, 1, &profile) == 0);
    for (i = 0; i < 3; i++) {
        memset((char *)input[i].data, 'X', input[i].len);
        free((char *)input[i].data);
        input[i].data = NULL;
    }
    memset(input, 0, sizeof(input));
    memset(&relation, 0, sizeof(relation));
    expect_realm(profile, "FROZEN.EXAMPLE");
    CHECK(profile_get_values(profile, names, &values) == 0);
    values[0][0] = 'X';
    expect_realm(profile, "FROZEN.EXAMPLE");
    profile_release(profile);
    CHECK(strcmp(values[0], "XROZEN.EXAMPLE") == 0);
    profile_free_list(values);
    puts("PASS copied input and returned values cannot mutate the snapshot");
}

static void
official_copies_and_contexts_outlive_the_original(void)
{
    profile_t original = realm_profile("COPIED.EXAMPLE", 14);
    profile_t copied = NULL, from_context = NULL;
    krb5_context initial_context = NULL, context = NULL;
    char *realm = NULL;

    CHECK(krb5_init_context_profile(original, 0, &initial_context) == 0);
    profile_release(original);
    CHECK(krb5_get_profile(initial_context, &copied) == 0);
    krb5_free_context(initial_context);
    expect_realm(copied, "COPIED.EXAMPLE");
    CHECK(krb5_init_context_profile(copied, 0, &context) == 0);
    profile_release(copied);
    CHECK(krb5_get_default_realm(context, &realm) == 0);
    CHECK(strcmp(realm, "COPIED.EXAMPLE") == 0);
    krb5_free_default_realm(context, realm);
    CHECK(krb5_get_profile(context, &from_context) == 0);
    krb5_free_context(context);
    expect_realm(from_context, "COPIED.EXAMPLE");
    profile_release(from_context);
    puts("PASS official copies and contexts outlive the original");
}

struct reader {
    profile_t profile;
    const char *expected;
};

static void
expect_rejection(const struct hdfs_profile_relation *relations, size_t count,
                 long error)
{
    profile_t rejected = (profile_t)&rejected;

    CHECK(hdfs_profile_create(relations, count, &rejected) == error);
    CHECK(rejected == NULL);
}

static void
malformed_and_oversized_inputs_are_refused(void)
{
    const struct hdfs_profile_bytes valid_path[] = {
        BYTES("section"), BYTES("key")
    };
    struct hdfs_profile_bytes path[2] = { valid_path[0], valid_path[1] };
    struct hdfs_profile_bytes value = { "value", 5 };
    struct hdfs_profile_relation relation = { path, 2, &value, 1 };
    char large_name[HDFS_PROFILE_MAX_NAME_BYTES + 1];
    char large_value[HDFS_PROFILE_MAX_VALUE_BYTES + 1];
    const char embedded_nul[] = { 'a', '\0', 'b' };

    CHECK(hdfs_profile_create(&relation, 1, NULL) == EINVAL);
    expect_rejection(NULL, 1, EINVAL);
    expect_rejection(&relation, HDFS_PROFILE_MAX_RELATIONS + 1, E2BIG);
    expect_rejection(&relation, SIZE_MAX, E2BIG);
    relation.depth = 1;
    expect_rejection(&relation, 1, EINVAL);
    relation.depth = HDFS_PROFILE_MAX_DEPTH + 1;
    expect_rejection(&relation, 1, E2BIG);
    relation.depth = 2;
    relation.path = NULL;
    expect_rejection(&relation, 1, EINVAL);
    relation.path = path;
    relation.value_count = 0;
    expect_rejection(&relation, 1, EINVAL);
    relation.value_count = HDFS_PROFILE_MAX_VALUES + 1;
    expect_rejection(&relation, 1, E2BIG);
    relation.value_count = 1;
    relation.values = NULL;
    expect_rejection(&relation, 1, EINVAL);
    relation.values = &value;
    path[0].data = NULL;
    expect_rejection(&relation, 1, EINVAL);
    path[0] = valid_path[0];
    path[0].len = 0;
    expect_rejection(&relation, 1, EINVAL);
    path[0].data = embedded_nul;
    path[0].len = sizeof(embedded_nul);
    expect_rejection(&relation, 1, EINVAL);
    memset(large_name, 'n', sizeof(large_name));
    path[0].data = large_name;
    path[0].len = sizeof(large_name);
    expect_rejection(&relation, 1, E2BIG);
    path[0] = valid_path[0];
    value.data = NULL;
    expect_rejection(&relation, 1, EINVAL);
    value.data = embedded_nul;
    value.len = sizeof(embedded_nul);
    expect_rejection(&relation, 1, EINVAL);
    memset(large_value, 'v', sizeof(large_value));
    value.data = large_value;
    value.len = sizeof(large_value);
    expect_rejection(&relation, 1, E2BIG);
    value.len = SIZE_MAX;
    expect_rejection(&relation, 1, E2BIG);
    puts("PASS malformed and oversized inputs are refused with empty output");
}

static void
exact_total_byte_limit_is_accepted_and_next_byte_is_refused(void)
{
    const struct hdfs_profile_bytes path[] = { BYTES("s"), BYTES("k") };
    char bytes[HDFS_PROFILE_MAX_VALUES][HDFS_PROFILE_MAX_VALUE_BYTES];
    struct hdfs_profile_bytes values[HDFS_PROFILE_MAX_VALUES];
    struct hdfs_profile_relation relation = {
        path, 2, values, HDFS_PROFILE_MAX_VALUES
    };
    const char *names[] = { "s", "k", NULL };
    profile_t profile = NULL;
    char **returned = NULL;
    size_t i;

    for (i = 0; i < HDFS_PROFILE_MAX_VALUES; i++) {
        memset(bytes[i], 'x', sizeof(bytes[i]));
        bytes[i][0] = (char)('A' + i);
        values[i].data = bytes[i];
        values[i].len = HDFS_PROFILE_MAX_VALUE_BYTES;
    }
    /* 2 two-byte path strings + 15*4097 + 4077 = 65536. */
    values[15].len = 4076;
    CHECK(hdfs_profile_create(&relation, 1, &profile) == 0);
    CHECK(profile_get_values(profile, names, &returned) == 0);
    for (i = 0; i < HDFS_PROFILE_MAX_VALUES; i++) {
        CHECK(returned[i] != NULL);
        CHECK(returned[i][0] == (char)('A' + i));
        CHECK(returned[i][values[i].len] == '\0');
    }
    CHECK(returned[HDFS_PROFILE_MAX_VALUES] == NULL);
    profile_free_list(returned);
    profile_release(profile);
    values[15].len++;
    expect_rejection(&relation, 1, E2BIG);
    puts("PASS exact total byte limit succeeds and next byte is refused");
}

static void
maximum_relation_count_depth_and_name_length_are_readable(void)
{
    char long_name[HDFS_PROFILE_MAX_NAME_BYTES];
    char keys[HDFS_PROFILE_MAX_RELATIONS][16];
    struct hdfs_profile_bytes paths[HDFS_PROFILE_MAX_RELATIONS]
                                   [HDFS_PROFILE_MAX_DEPTH];
    const struct hdfs_profile_bytes values[] = { BYTES("bounded") };
    struct hdfs_profile_relation relations[HDFS_PROFILE_MAX_RELATIONS];
    char terminated_name[HDFS_PROFILE_MAX_NAME_BYTES + 1];
    const char *names[HDFS_PROFILE_MAX_DEPTH + 1];
    profile_t profile = NULL;
    char **returned = NULL;
    size_t i, j;
    int length;

    memset(long_name, 'n', sizeof(long_name));
    memcpy(terminated_name, long_name, sizeof(long_name));
    terminated_name[sizeof(long_name)] = '\0';
    for (i = 0; i < HDFS_PROFILE_MAX_RELATIONS; i++) {
        length = snprintf(keys[i], sizeof(keys[i]), "key%zu", i);
        CHECK(length > 0 && (size_t)length < sizeof(keys[i]));
        for (j = 0; j < HDFS_PROFILE_MAX_DEPTH - 1; j++) {
            paths[i][j].data = "s";
            paths[i][j].len = 1;
        }
        paths[i][0].data = long_name;
        paths[i][0].len = sizeof(long_name);
        paths[i][HDFS_PROFILE_MAX_DEPTH - 1].data = keys[i];
        paths[i][HDFS_PROFILE_MAX_DEPTH - 1].len = (size_t)length;
        relations[i].path = paths[i];
        relations[i].depth = HDFS_PROFILE_MAX_DEPTH;
        relations[i].values = values;
        relations[i].value_count = 1;
    }
    CHECK(hdfs_profile_create(relations, HDFS_PROFILE_MAX_RELATIONS,
                              &profile) == 0);
    names[0] = terminated_name;
    for (j = 1; j < HDFS_PROFILE_MAX_DEPTH - 1; j++)
        names[j] = "s";
    names[HDFS_PROFILE_MAX_DEPTH - 1] = "key63";
    names[HDFS_PROFILE_MAX_DEPTH] = NULL;
    CHECK(profile_get_values(profile, names, &returned) == 0);
    CHECK(returned[0] != NULL && strcmp(returned[0], "bounded") == 0);
    CHECK(returned[1] == NULL);
    profile_free_list(returned);
    profile_release(profile);
    puts("PASS maximum relation count, depth and name length remain readable");
}

static void
missing_relations_and_mutation_use_official_read_only_results(void)
{
    profile_t profile = realm_profile("READONLY.EXAMPLE", 16), empty = NULL;
    const char *names[] = { "missing", "relation", NULL };
    const char *realm_names[] = { "libdefaults", "default_realm", NULL };
    char **values = NULL;
    char *fallback = NULL;

    CHECK(profile_get_values(profile, names, &values) == PROF_NO_RELATION);
    CHECK(values == NULL);
    CHECK(profile_get_string(profile, "missing", "relation", NULL,
                             "fallback", &fallback) == 0);
    CHECK(strcmp(fallback, "fallback") == 0);
    profile_release_string(fallback);
    CHECK(profile_update_relation(profile, realm_names, "READONLY.EXAMPLE",
                                  "changed") == PROF_UNSUPPORTED);
    expect_realm(profile, "READONLY.EXAMPLE");
    profile_release(profile);
    CHECK(hdfs_profile_create(NULL, 0, &empty) == 0);
    CHECK(profile_get_values(empty, names, &values) == PROF_NO_RELATION);
    profile_release(empty);
    puts("PASS missing relations and mutation use official read-only results");
}

static void *
read_profile(void *data)
{
    const struct reader *reader = data;
    krb5_context context = NULL;
    char *realm = NULL;
    size_t i;

    CHECK(krb5_init_context_profile(reader->profile, 0, &context) == 0);
    for (i = 0; i < 200; i++) {
        expect_realm(reader->profile, reader->expected);
        CHECK(krb5_get_default_realm(context, &realm) == 0);
        CHECK(strcmp(realm, reader->expected) == 0);
        krb5_free_default_realm(context, realm);
    }
    krb5_free_context(context);
    return NULL;
}

static void
independent_profiles_are_distinct_during_concurrent_reads(void)
{
    profile_t first = realm_profile("FIRST.EXAMPLE", 13);
    profile_t second = realm_profile("SECOND.EXAMPLE", 14);
    const struct reader readers[] = {
        { first, "FIRST.EXAMPLE" }, { second, "SECOND.EXAMPLE" },
        { first, "FIRST.EXAMPLE" }, { second, "SECOND.EXAMPLE" }
    };
    pthread_t threads[4];
    size_t i;

    for (i = 0; i < 4; i++)
        CHECK(pthread_create(&threads[i], NULL, read_profile,
                             (void *)&readers[i]) == 0);
    for (i = 0; i < 4; i++)
        CHECK(pthread_join(threads[i], NULL) == 0);
    profile_release(first);
    expect_realm(second, "SECOND.EXAMPLE");
    profile_release(second);
    puts("PASS independent profiles remain distinct during concurrent reads");
}

static void
ordered_multiple_values_and_empty_values_are_preserved(void)
{
    const struct hdfs_profile_bytes path[] = {
        BYTES("realms"), BYTES("FIRST.EXAMPLE"), BYTES("kdc")
    };
    const struct hdfs_profile_bytes values[] = {
        BYTES("kdc-a.example"), BYTES("kdc-b.example"), BYTES("")
    };
    const struct hdfs_profile_relation relation = { path, 3, values, 3 };
    const char *names[] = { "realms", "FIRST.EXAMPLE", "kdc", NULL };
    profile_t profile = NULL;
    char **all = NULL, *first = NULL;

    CHECK(hdfs_profile_create(&relation, 1, &profile) == 0);
    CHECK(profile_get_values(profile, names, &all) == 0);
    CHECK(all != NULL && all[0] != NULL && all[1] != NULL && all[2] != NULL);
    CHECK(strcmp(all[0], "kdc-a.example") == 0);
    CHECK(strcmp(all[1], "kdc-b.example") == 0);
    CHECK(strcmp(all[2], "") == 0);
    CHECK(all[3] == NULL);
    profile_free_list(all);
    CHECK(profile_get_string(profile, "realms", "FIRST.EXAMPLE", "kdc", NULL,
                             &first) == 0);
    CHECK(first != NULL && strcmp(first, "kdc-a.example") == 0);
    profile_release(profile);
    CHECK(strcmp(first, "kdc-a.example") == 0);
    profile_release_string(first);
    puts("PASS ordered multiple values and empty values are preserved");
}

static void
duplicate_values_are_refused(void)
{
    const struct hdfs_profile_bytes path[] = { BYTES("section"), BYTES("key") };
    const struct hdfs_profile_bytes values[] = { BYTES("same"), BYTES("same") };
    const struct hdfs_profile_relation relation = { path, 2, values, 2 };
    profile_t profile = NULL;

    CHECK(hdfs_profile_create(&relation, 1, &profile) == EEXIST);
    CHECK(profile == NULL);
    puts("PASS duplicate values are refused");
}

static void
duplicate_relation_paths_are_refused(void)
{
    const struct hdfs_profile_bytes path[] = { BYTES("section"), BYTES("key") };
    const struct hdfs_profile_bytes first[] = { BYTES("first") };
    const struct hdfs_profile_bytes second[] = { BYTES("second") };
    const struct hdfs_profile_relation relations[] = {
        { path, 2, first, 1 }, { path, 2, second, 1 }
    };
    profile_t profile = NULL;

    CHECK(hdfs_profile_create(relations, 2, &profile) == EEXIST);
    CHECK(profile == NULL);
    puts("PASS duplicate relation paths are refused");
}

static void
public_consumers_read_the_frozen_relations(void)
{
    const struct hdfs_profile_bytes path[] = {
        BYTES("libdefaults"), BYTES("default_realm")
    };
    const struct hdfs_profile_bytes values[] = { BYTES("FIRST.EXAMPLE") };
    const struct hdfs_profile_relation relations[] = {
        { path, 2, values, 1 }
    };
    const char *names[] = { "libdefaults", "default_realm", NULL };
    profile_t profile = NULL;
    char **all = NULL, *first = NULL;

    CHECK(hdfs_profile_create(relations, 1, &profile) == 0);
    CHECK(profile_get_values(profile, names, &all) == 0);
    CHECK(all != NULL && all[0] != NULL && all[1] == NULL);
    CHECK(strcmp(all[0], "FIRST.EXAMPLE") == 0);
    profile_free_list(all);
    CHECK(profile_get_string(profile, "libdefaults", "default_realm", NULL,
                             NULL, &first) == 0);
    CHECK(first != NULL && strcmp(first, "FIRST.EXAMPLE") == 0);
    profile_release_string(first);
    profile_release(profile);
    puts("PASS public consumers read the frozen relations");
}

int
main(void)
{
    public_consumers_read_the_frozen_relations();
    ordered_multiple_values_and_empty_values_are_preserved();
    duplicate_relation_paths_are_refused();
    duplicate_values_are_refused();
    caller_input_and_returned_values_cannot_mutate_the_snapshot();
    official_copies_and_contexts_outlive_the_original();
    independent_profiles_are_distinct_during_concurrent_reads();
    malformed_and_oversized_inputs_are_refused();
    exact_total_byte_limit_is_accepted_and_next_byte_is_refused();
    maximum_relation_count_depth_and_name_length_are_readable();
    missing_relations_and_mutation_use_official_read_only_results();
    return 0;
}
