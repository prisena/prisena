/* Synthetic public MEMORY keytab owner tests. No acquisition or authentication. */
#include "owner.h"
#include "immutable_profile.h"
#include <prisena_kt_memory.h>
#include <dlfcn.h>
#include <errno.h>
#include <krb5.h>
#include <mach-o/dyld.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

#define SPAN(s) { (const unsigned char *)(s), sizeof(s) - 1 }
#define REQUIRE(expr) do { if (!(expr)) { \
    fprintf(stderr, "non-acquiring owner consumer failed at line %d\n", __LINE__); \
    goto done; } } while (0)
static const unsigned char public_zero_key[32] = { 0 };

static struct hko_entry_view public_entry(void)
{
    const struct hko_entry_view entry = {
        .principal = { .realm = SPAN("R"), .components = { SPAN("u") },
                       .component_count = 1, .name_type_bits = 1 },
        .key = { public_zero_key, sizeof(public_zero_key) },
        .effective_kvno = 7, .timestamp_bits = 0, .enctype_mit = 20
    };
    return entry;
}
static struct hko_input public_input(const struct hko_entry_view *entries, size_t count)
{
    const struct hko_input input = { HKO_MAX_RAW_BYTES, entries, count, SPAN("u@R"), SPAN("R") };
    return input;
}
static int zero_confirmation(const struct hko_confirmation *value)
{
    const unsigned char *bytes = (const unsigned char *)value;
    for (size_t i = 0; i < sizeof(*value); ++i)
        if (bytes[i] != 0)
            return 0;
    return 1;
}
static int expect_ready(const struct hko_input *input, const char *canonical,
                         uint32_t ordinal, uint32_t kvno)
{
    struct hko_confirmation confirmation;
    struct hko_status status;
    hko_owner *owner = NULL;
    int result = 1;
    REQUIRE(hko_owner_create(input, &owner, &confirmation, &status) == HKO_READY);
    REQUIRE(owner != NULL && status.error == HKO_OK && status.entry == HKO_NO_ENTRY);
    REQUIRE(strcmp(confirmation.canonical_client, canonical) == 0);
    REQUIRE(confirmation.selected_entry == ordinal && confirmation.kvno == kvno &&
            confirmation.client_type == 1 && confirmation.enctype == 20 && confirmation.key_bytes == 32);
    REQUIRE(hko_owner_retire(&owner, &status) == 0 && owner == NULL && status.error == HKO_OK);
    REQUIRE(hko_owner_retire(&owner, &status) == 0 && owner == NULL);
    result = 0;
done:
    if (owner != NULL && hko_owner_retire(&owner, &status) != 0)
        result = 1;
    return result;
}
static int expect_rejected(const struct hko_input *input, enum hko_error expected)
{
    struct hko_confirmation confirmation;
    struct hko_status status;
    hko_owner *owner = NULL;
    int result = 1;
    memset(&confirmation, 0xa5, sizeof(confirmation));
    REQUIRE(hko_owner_create(input, &owner, &confirmation, &status) == HKO_REJECTED);
    REQUIRE(owner == NULL && status.error == expected && zero_confirmation(&confirmation));
    result = 0;
done:
    if (owner != NULL && hko_owner_retire(&owner, &status) != 0)
        result = 1;
    return result;
}
static int basic(void)
{
    struct hko_entry_view entry = public_entry();
    struct hko_input input = public_input(&entry, 1);
    int result = 1;
    input.original_raw_bytes = 59;
    REQUIRE(expect_ready(&input, "u@R", 0, 7) == 0);
    puts("PASS one explicit public entry returns native confirmation and retires");
    result = 0;
done:
    return result;
}
static int selection(void)
{
    struct hko_entry_view entries[3] = { public_entry(), public_entry(), public_entry() };
    struct hko_input input = public_input(entries, 3);
    int result = 1;
    entries[0].principal.components[0] = (struct hko_bytes)SPAN("other");
    entries[0].key.len = 1; /* Unused other-principal type20 does not acquire authority. */
    entries[1].enctype_mit = 18;
    entries[1].key.len = 1;
    entries[2].principal.name_type_bits = UINT32_MAX;
    REQUIRE(expect_ready(&input, "u@R", 2, 7) == 0);
    entries[2].key.len = 31;
    REQUIRE(expect_rejected(&input, HKO_BAD_SELECTED_KEY) == 0);
    entries[2].key.len = 32;
    entries[2].effective_kvno = 0;
    REQUIRE(expect_rejected(&input, HKO_BAD_KEY_VERSION) == 0);
    entries[2].effective_kvno = UINT32_C(0x80000107);
    entries[2].timestamp_bits = UINT32_C(0x80000000);
    REQUIRE(expect_ready(&input, "u@R", 2, UINT32_C(0x80000107)) == 0);
    entries[0] = public_entry();
    REQUIRE(expect_rejected(&input, HKO_AMBIGUOUS_KEY) == 0);
    entries[2] = public_entry(); /* Identical keys/versions still ambiguous. */
    entries[2].principal.name_type_bits = 3;
    REQUIRE(expect_rejected(&input, HKO_AMBIGUOUS_KEY) == 0);
    entries[2].key.len = 33;
    REQUIRE(expect_rejected(&input, HKO_BAD_SELECTED_KEY) == 0);
    input.entry_count = 1;
    entries[0].enctype_mit = 18;
    REQUIRE(expect_rejected(&input, HKO_NO_SELECTED_KEY) == 0);
    input.entry_count = 0;
    input.entries = NULL;
    REQUIRE(expect_rejected(&input, HKO_NO_SELECTED_KEY) == 0);
    puts("PASS only one exact selected20 key is imported and ambiguous or malformed used roles refuse");
    result = 0;
done:
    return result;
}
static int canonical_identity(void)
{
    struct hko_entry_view entry = public_entry();
    struct hko_input input = public_input(&entry, 1);
    int result = 1;
    entry.principal.components[0] = (struct hko_bytes)SPAN("u/v");
    entry.principal.name_type_bits = 3;
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u\\/v@R");
    REQUIRE(expect_ready(&input, "u\\/v@R", 0, 7) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u/v@R");
    REQUIRE(expect_rejected(&input, HKO_NO_SELECTED_KEY) == 0);
    entry.principal.components[0] = (struct hko_bytes)SPAN("u@v\\z");
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u\\@v\\\\z@R");
    REQUIRE(expect_ready(&input, "u\\@v\\\\z@R", 0, 7) == 0);
    entry = public_entry();
    input.explicit_canonical_client = (struct hko_bytes)SPAN("\\u@R");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u\\n@R");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u@r");
    REQUIRE(expect_rejected(&input, HKO_WRONG_REALM) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u@R");
    input.configured_realm = (struct hko_bytes)SPAN("OTHER");
    REQUIRE(expect_rejected(&input, HKO_WRONG_REALM) == 0);
    puts("PASS canonical escaping structured identity and configured realm remain exact");
    result = 0;
done:
    return result;
}
static int text_and_client_kind(void)
{
    struct hko_entry_view entry = public_entry();
    struct hko_input input = public_input(&entry, 1);
    int result = 1;
    entry.principal.components[0] = (struct hko_bytes)SPAN("\xc3\xa9");
    input.explicit_canonical_client = (struct hko_bytes)SPAN("\xc3\xa9@R");
    REQUIRE(expect_ready(&input, "\xc3\xa9@R", 0, 7) == 0);
    entry.principal.components[0] = (struct hko_bytes)SPAN("e\xcc\x81");
    REQUIRE(expect_rejected(&input, HKO_NO_SELECTED_KEY) == 0);
    entry = public_entry();
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u@R");
    entry.principal.components[0] = (struct hko_bytes)SPAN("\xc2\x80");
    REQUIRE(expect_rejected(&input, HKO_BAD_TEXT) == 0);
    entry.principal.components[0] = (struct hko_bytes)SPAN("\xc0\x80");
    REQUIRE(expect_rejected(&input, HKO_BAD_TEXT) == 0);
    entry = public_entry();
    input.configured_realm = (struct hko_bytes)SPAN("\xc3\xa9");
    REQUIRE(expect_rejected(&input, HKO_BAD_TEXT) == 0);
    input.configured_realm = (struct hko_bytes)SPAN("R");
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u\\0@R");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("u\\");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("krbtgt/R@R");
    REQUIRE(expect_rejected(&input, HKO_UNSUPPORTED_CLIENT) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("WELLKNOWN/ANONYMOUS@R");
    REQUIRE(expect_rejected(&input, HKO_UNSUPPORTED_CLIENT) == 0);
    puts("PASS UTF8 controls and inferred special client kinds refuse without normalization");
    result = 0;
done:
    return result;
}

static int descriptor_bounds(void)
{
    struct hko_entry_view entries[64];
    struct hko_input input;
    unsigned char unused_key[1024] = { 0 };
    int result = 1;
    REQUIRE(expect_rejected(NULL, HKO_BAD_INPUT) == 0);
    for (size_t i = 0; i < 64; ++i) {
        entries[i] = public_entry();
        entries[i].principal.components[0] = (struct hko_bytes)SPAN("unused");
    }
    entries[63] = public_entry();
    input = public_input(entries, 64);
    REQUIRE(expect_ready(&input, "u@R", 63, 7) == 0);
    input.entry_count = 65;
    input.entries = NULL;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input = public_input(&entries[63], 1);
    REQUIRE(expect_ready(&input, "u@R", 0, 7) == 0); /* Declared45KiB exact; zero-fill is caller/parser scope. */
    input.original_raw_bytes = 46081;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input.original_raw_bytes = 1;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input.original_raw_bytes = 33; /* Realm1+component1+key32 cannot fit declared source. */
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input = public_input(entries, 2);
    entries[1] = public_entry();
    entries[0].key = (struct hko_bytes){ unused_key, sizeof(unused_key) };
    REQUIRE(expect_ready(&input, "u@R", 1, 7) == 0);
    entries[0].key.len = 1025;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    entries[0] = public_entry();
    input = public_input(entries, 1);
    entries[0].principal.component_count = 9;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    entries[0].principal.component_count = 0;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    entries[0] = public_entry();
    entries[0].key.data = NULL;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    entries[0] = public_entry();
    entries[0].principal.components[0].len = SIZE_MAX;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input.explicit_canonical_client = (struct hko_bytes){ NULL, SIZE_MAX };
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    puts("PASS raw count key aggregate and descriptor limits reject before span content");
    result = 0;
done:
    return result;
}

static int field_and_canonical_bounds(void)
{
    struct hko_entry_view entry = public_entry();
    struct hko_input input = public_input(&entry, 1);
    unsigned char field[256], realm[256], canonical[1026], components[4][255];
    const unsigned char letters[] = "abcdefgh";
    size_t used = 0;
    int result = 1;
    memset(field, 'u', sizeof(field));
    entry.principal.components[0] = (struct hko_bytes){ field, 255 };
    memcpy(canonical, field, 255);
    memcpy(canonical + 255, "@R", 2);
    input.explicit_canonical_client = (struct hko_bytes){ canonical, 257 };
    canonical[257] = 0;
    REQUIRE(expect_ready(&input, (const char *)canonical, 0, 7) == 0);
    entry.principal.components[0].len = 256;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    entry = public_entry();
    memset(realm, 'R', sizeof(realm));
    entry.principal.realm = (struct hko_bytes){ realm, 255 };
    input.configured_realm = (struct hko_bytes){ realm, 255 };
    canonical[0] = 'u'; canonical[1] = '@';
    memcpy(canonical + 2, realm, 255); canonical[257] = 0;
    input.explicit_canonical_client = (struct hko_bytes){ canonical, 257 };
    REQUIRE(expect_ready(&input, (const char *)canonical, 0, 7) == 0);
    input.configured_realm.len = 256;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    input.configured_realm = (struct hko_bytes)SPAN("R");
    entry = public_entry();
    entry.principal.component_count = 8;
    for (size_t i = 0; i < 8; ++i)
        entry.principal.components[i] = (struct hko_bytes){ letters + i, 1 };
    input.explicit_canonical_client = (struct hko_bytes)SPAN("a/b/c/d/e/f/g/h@R");
    REQUIRE(expect_ready(&input, "a/b/c/d/e/f/g/h@R", 0, 7) == 0);
    input.explicit_canonical_client = (struct hko_bytes)SPAN("a/b/c/d/e/f/g/h/i@R");
    REQUIRE(expect_rejected(&input, HKO_BAD_CANONICAL) == 0);
    entry = public_entry();
    entry.principal.component_count = 4;
    for (size_t i = 0; i < 4; ++i) {
        size_t length = i == 3 ? 254 : 255;
        memset(components[i], (int)('a' + i), sizeof(components[i]));
        entry.principal.components[i] = (struct hko_bytes){ components[i], length };
        if (i != 0)
            canonical[used++] = '/';
        memcpy(canonical + used, components[i], length); used += length;
    }
    memcpy(canonical + used, "@R", 2); used += 2; canonical[used] = 0;
    REQUIRE(used == 1024); /* Independently worked lengths:255+255+255+254+3+2. */
    input.explicit_canonical_client = (struct hko_bytes){ canonical, 1024 };
    REQUIRE(expect_ready(&input, (const char *)canonical, 0, 7) == 0);
    canonical[1024] = 'x'; canonical[1025] = 0;
    input.explicit_canonical_client.len = 1025;
    REQUIRE(expect_rejected(&input, HKO_BAD_BOUNDS) == 0);
    puts("PASS exact255 fields eight components and1024 canonical bytes admit with plus-one refusal");
    result = 0;
done:
    return result;
}

static int close_factory(krb5_context context, krb5_keytab *table)
{
    krb5_error_code code;
    if (*table == NULL)
        return 0;
    code = krb5_kt_close(context, *table);
    if (code == 0)
        *table = NULL;
    return code;
}
static int capacity_composition(void)
{
    const struct hdfs_profile_bytes path[] = { { "libdefaults", 11 }, { "default_realm", 13 } };
    const struct hdfs_profile_bytes realm = { "R", 1 };
    const struct hdfs_profile_relation relation = { path, 2, &realm, 1 };
    struct prisena_kt_memory_id id = { { 0xe1 } };
    struct hko_entry_view entries[2] = { public_entry(), public_entry() };
    struct hko_input input = public_input(entries, 1);
    struct hko_confirmation safe;
    struct hko_status status;
    profile_t profile = NULL;
    krb5_context context = NULL;
    krb5_keytab tables[64] = { NULL }, probe = NULL;
    hko_owner *owner = NULL;
    int result = 1;
    REQUIRE(hdfs_profile_create(&relation, 1, &profile) == 0);
    REQUIRE(krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &context) == 0);
    profile_release(profile); profile = NULL;
    for (size_t i = 0; i < 63; ++i) {
        id.bytes[31] = (unsigned char)i;
        REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &tables[i]) == 0);
    }
    REQUIRE(hko_owner_create(&input, &owner, &safe, &status) == HKO_READY);
    id.bytes[31] = 64;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &probe) == E2BIG && probe == NULL);
    REQUIRE(hko_owner_retire(&owner, NULL) == EINVAL && owner != NULL);
    REQUIRE(hko_owner_retire(&owner, &status) == 0 && owner == NULL);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &probe) == 0);
    REQUIRE(close_factory(context, &probe) == 0);
    input.entry_count = 2;
    REQUIRE(expect_rejected(&input, HKO_AMBIGUOUS_KEY) == 0);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &probe) == 0);
    REQUIRE(close_factory(context, &probe) == 0);
    id.bytes[31] = 63;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &tables[63]) == 0);
    input.entry_count = 1;
    memset(&safe, 0xa5, sizeof(safe));
    REQUIRE(hko_owner_create(&input, &owner, &safe, &status) == HKO_NATIVE_ERROR);
    REQUIRE(owner == NULL && status.error == HKO_NATIVE_FAILURE && status.native_code == E2BIG &&
            status.cleanup_code == 0 && zero_confirmation(&safe));
    REQUIRE(close_factory(context, &tables[63]) == 0);
    REQUIRE(hko_owner_create(&input, &owner, &safe, &status) == HKO_READY);
    REQUIRE(hko_owner_retire(&owner, &status) == 0 && owner == NULL);
    result = 0;
done:
    if (owner != NULL && hko_owner_retire(&owner, &status) != 0)
        result = 1;
    if (close_factory(context, &probe) != 0)
        result = 1;
    for (size_t i = 0; i < 64; ++i)
        if (close_factory(context, &tables[i]) != 0)
            result = 1;
    krb5_free_context(context);
    profile_release(profile);
    if (result == 0)
        puts("PASS real factory capacity observes owner lifetime rejection unwind and pressure refusal");
    return result;
}

static int input_lifetime(void)
{
    unsigned char *realm = NULL, *component = NULL, *key = NULL, *canonical = NULL;
    struct hko_entry_view entry = public_entry();
    struct hko_input input = public_input(&entry, 1);
    struct hko_confirmation safe;
    struct hko_status status;
    hko_owner *owner = NULL;
    int result = 1;
    realm = malloc(1); component = malloc(1); key = calloc(32, 1); canonical = malloc(3);
    REQUIRE(realm != NULL && component != NULL && key != NULL && canonical != NULL);
    realm[0] = 'R'; component[0] = 'u'; memcpy(canonical, "u@R", 3);
    entry.principal.realm = (struct hko_bytes){ realm, 1 };
    entry.principal.components[0] = (struct hko_bytes){ component, 1 };
    entry.key = (struct hko_bytes){ key, 32 };
    input.configured_realm = (struct hko_bytes){ realm, 1 };
    input.explicit_canonical_client = (struct hko_bytes){ canonical, 3 };
    REQUIRE(hko_owner_create(&input, &owner, &safe, &status) == HKO_READY);
    memset(realm, 'X', 1); memset(component, 'X', 1); memset(key, 0xa5, 32); memset(canonical, 'X', 3);
    free(realm); realm = NULL; free(component); component = NULL;
    free(key); key = NULL; free(canonical); canonical = NULL;
    REQUIRE(strcmp(safe.canonical_client, "u@R") == 0);
    REQUIRE(hko_owner_retire(&owner, &status) == 0 && owner == NULL);
    result = 0;
done:
    if (owner != NULL && hko_owner_retire(&owner, &status) != 0)
        result = 1;
    free(realm); free(component); free(key); free(canonical);
    if (result == 0)
        puts("PASS caller source mutation and release leaves safe snapshot and ordinary retirement usable");
    return result;
}

static int runtime_metadata(void)
{
    const char *symbols[] = { "hko_owner_create", "hko_owner_retire", "hdfs_profile_create",
        "prisena_kt_memory_create_exclusive", "krb5_init_context_profile", "krb5_parse_name_flags",
        "krb5_unparse_name", "krb5_free_unparsed_name", "krb5_free_principal", "krb5_free_context",
        "krb5_c_keylengths", "krb5_c_random_make_octets", "krb5_kt_get_type", "krb5_kt_add_entry",
        "krb5_kt_start_seq_get", "krb5_kt_next_entry", "krb5_kt_end_seq_get", "krb5_kt_close",
        "krb5_free_keytab_entry_contents", "profile_init_vtable", "profile_release" };
    uint32_t images = _dyld_image_count();
    int result = 1;
    REQUIRE(images > 0 && images <= 1024);
    for (size_t i = 0; i < sizeof(symbols) / sizeof(symbols[0]); ++i) {
        Dl_info info;
        void *symbol = dlsym(RTLD_DEFAULT, symbols[i]);
        REQUIRE(symbol != NULL && dladdr(symbol, &info) != 0 && info.dli_fname != NULL);
        printf("SYMBOL\t%s\t%s\n", symbols[i], info.dli_fname);
    }
    for (uint32_t i = 0; i < images; ++i) {
        const char *path = _dyld_get_image_name(i);
        REQUIRE(path != NULL);
        printf("IMAGE\t%s\n", path);
    }
    printf("ABI\tbytes\t%zu\tprincipal\t%zu\tentry\t%zu\tinput\t%zu\tconfirmation\t%zu\tstatus\t%zu\n",
           sizeof(struct hko_bytes), sizeof(struct hko_principal_view), sizeof(struct hko_entry_view),
           sizeof(struct hko_input), sizeof(struct hko_confirmation), sizeof(struct hko_status));
    puts("PASS actual owner and MIT symbol origins images and public native layouts recorded");
    result = 0;
done:
    return result;
}

int main(void)
{
    if (basic() != 0 || selection() != 0 || canonical_identity() != 0 ||
        text_and_client_kind() != 0 || descriptor_bounds() != 0 || field_and_canonical_bounds() != 0 ||
        capacity_composition() != 0 || input_lifetime() != 0 || runtime_metadata() != 0)
        return 1;
    return 0;
}
