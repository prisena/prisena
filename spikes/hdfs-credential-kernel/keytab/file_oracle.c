/* Positive fictional FILE keytab format oracle only. No authentication or caches. */
#include "immutable_profile.h"
#include <dlfcn.h>
#include <krb5.h>
#include <mach-o/dyld.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define BYTES(s) { (s), sizeof(s) - 1 }
#define REQUIRE(expr) do { if (!(expr)) { \
    fprintf(stderr, "positive FILE format oracle failed at line %d\n", __LINE__); \
    goto done; } } while (0)

struct fixture {
    const char *name;
    size_t bytes;
    size_t entries;
    krb5_kvno kvnos[3];
    krb5_enctype enctypes[3];
};
/* Expectations are fixed independently of the fixture encoder and Rust parser. */
static const struct fixture fixtures[] = {
    { "base", 59, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "kvno32", 63, 1, { 263, 0, 0 }, { 20, 0, 0 } },
    { "zero-kvno-word", 63, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "padding-1", 60, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "padding-3", 62, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "padding-after-word", 66, 1, { 263, 0, 0 }, { 20, 0, 0 } },
    { "hole-before", 66, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "zero-end", 63, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "zero-tail", 71, 1, { 7, 0, 0 }, { 20, 0, 0 } },
    { "mixed-duplicates", 173, 3, { 7, 7, 7 }, { 20, 18, 20 } },
};

static int matches(const krb5_keytab_entry *entry, krb5_kvno kvno,
                   krb5_enctype enctype)
{
    if (entry->principal == NULL || entry->principal->length != 1 ||
        entry->principal->type != 1 || entry->principal->realm.length != 1 ||
        entry->principal->realm.data == NULL || entry->principal->realm.data[0] != 'R' ||
        entry->principal->data == NULL || entry->principal->data[0].length != 1 ||
        entry->principal->data[0].data == NULL || entry->principal->data[0].data[0] != 'u' ||
        entry->timestamp != 0 || entry->vno != kvno || entry->key.enctype != enctype ||
        entry->key.length != 32 || entry->key.contents == NULL)
        return 0;
    for (size_t i = 0; i < 32; ++i) {
        if (entry->key.contents[i] != 0)
            return 0;
    }
    return 1;
}

int main(int argc, char **argv)
{
    const struct hdfs_profile_bytes realm_path[] = {
        BYTES("libdefaults"), BYTES("default_realm")
    };
    const struct hdfs_profile_bytes kdc_path[] = {
        BYTES("libdefaults"), BYTES("dns_lookup_kdc")
    };
    const struct hdfs_profile_bytes lookup_path[] = {
        BYTES("libdefaults"), BYTES("dns_lookup_realm")
    };
    const struct hdfs_profile_bytes realm = BYTES("R");
    const struct hdfs_profile_bytes disabled = BYTES("false");
    const struct hdfs_profile_relation relations[] = {
        { realm_path, 2, &realm, 1 },
        { kdc_path, 2, &disabled, 1 },
        { lookup_path, 2, &disabled, 1 }
    };
    const char *symbols[] = {
        "krb5_init_context_profile", "profile_get_string", "profile_init_vtable",
        "profile_release", "krb5_kt_resolve", "krb5_kt_get_type",
        "krb5_kt_start_seq_get", "krb5_kt_next_entry", "krb5_kt_end_seq_get",
        "krb5_kt_close", "krb5_free_keytab_entry_contents", "krb5_free_context"
    };
    profile_t profile = NULL;
    krb5_context context = NULL;
    krb5_keytab keytab = NULL;
    krb5_kt_cursor cursor;
    krb5_keytab_entry entry;
    struct stat metadata;
    int cursor_live = 0, entry_live = 0, result = 1;
    char path[4096], explicit_name[4101];

    REQUIRE(argc == 2);
    REQUIRE(lstat(argv[1], &metadata) == 0 && S_ISDIR(metadata.st_mode) &&
            metadata.st_uid == getuid() && (metadata.st_mode & 0777) == 0700);
    REQUIRE(hdfs_profile_create(relations, 3, &profile) == 0);
    REQUIRE(krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &context) == 0);
    profile_release(profile);
    profile = NULL;
    puts("PASS explicit immutable profile context");

    for (size_t i = 0; i < sizeof(fixtures) / sizeof(fixtures[0]); ++i) {
        const struct fixture *fixture = &fixtures[i];
        int count = snprintf(path, sizeof(path), "%s/%s.keytab", argv[1], fixture->name);
        REQUIRE(count > 0 && (size_t)count < sizeof(path));
        REQUIRE(lstat(path, &metadata) == 0 && S_ISREG(metadata.st_mode) &&
                metadata.st_uid == getuid() && metadata.st_nlink == 1 &&
                (metadata.st_mode & 0777) == 0600 && metadata.st_size == (off_t)fixture->bytes);
        count = snprintf(explicit_name, sizeof(explicit_name), "FILE:%s", path);
        REQUIRE(count > 0 && (size_t)count < sizeof(explicit_name));
        REQUIRE(krb5_kt_resolve(context, explicit_name, &keytab) == 0);
        REQUIRE(strcmp(krb5_kt_get_type(context, keytab), "FILE") == 0);
        REQUIRE(krb5_kt_start_seq_get(context, keytab, &cursor) == 0);
        cursor_live = 1;
        for (size_t j = 0; j < fixture->entries; ++j) {
            memset(&entry, 0, sizeof(entry));
            REQUIRE(krb5_kt_next_entry(context, keytab, &entry, &cursor) == 0);
            entry_live = 1;
            REQUIRE(matches(&entry, fixture->kvnos[j], fixture->enctypes[j]));
            REQUIRE(krb5_free_keytab_entry_contents(context, &entry) == 0);
            entry_live = 0;
        }
        memset(&entry, 0, sizeof(entry));
        krb5_error_code end = krb5_kt_next_entry(context, keytab, &entry, &cursor);
        entry_live = end == 0;
        REQUIRE(end == KRB5_KT_END);
        REQUIRE(krb5_kt_end_seq_get(context, keytab, &cursor) == 0);
        cursor_live = 0;
        REQUIRE(krb5_kt_close(context, keytab) == 0);
        keytab = NULL;
        printf("PASS %s\n", fixture->name);
    }
    for (size_t i = 0; i < sizeof(symbols) / sizeof(symbols[0]); ++i) {
        Dl_info info;
        void *symbol = dlsym(RTLD_DEFAULT, symbols[i]);
        REQUIRE(symbol != NULL && dladdr(symbol, &info) != 0 && info.dli_fname != NULL);
        printf("SYMBOL\t%s\t%s\n", symbols[i], info.dli_fname);
    }
    for (uint32_t i = 0; i < _dyld_image_count(); ++i) {
        const char *image = _dyld_get_image_name(i);
        REQUIRE(image != NULL);
        printf("IMAGE\t%s\n", image);
    }
    puts("PASS runtime image and FILE symbol metadata emitted");
    result = 0;
done:
    if (entry_live)
        (void)krb5_free_keytab_entry_contents(context, &entry);
    if (cursor_live)
        (void)krb5_kt_end_seq_get(context, keytab, &cursor);
    if (keytab != NULL)
        (void)krb5_kt_close(context, keytab);
    profile_release(profile);
    krb5_free_context(context);
    return result;
}
