/* Public fictional MEMORY data only. No acquisition/authentication/network. */
#include <prisena_kt_memory.h>
#include "immutable_profile.h"
#include <dlfcn.h>
#include <errno.h>
#include <mach-o/dyld.h>
#include <stdint.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

#define BYTES(s) { (s), sizeof(s) - 1 }
#define REQUIRE(expr) do { if (!(expr)) { \
    fprintf(stderr, "MEMORY factory consumer failed at line %d\n", __LINE__); \
    goto done; } } while (0)

static int close_table(krb5_context context, krb5_keytab *table)
{
    krb5_error_code code;
    if (*table == NULL)
        return 0;
    code = krb5_kt_close(context, *table);
    if (code == 0)
        *table = NULL;
    return code;
}

static int basic(krb5_context context)
{
    const struct prisena_kt_memory_id id = { { 1 } };
    krb5_keytab table = NULL;
    int result = 1;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &table) == 0);
    REQUIRE(table != NULL && strcmp(krb5_kt_get_type(context, table), "MEMORY") == 0);
    REQUIRE(krb5_kt_have_content(context, table) == KRB5_KT_NOTFOUND);
    REQUIRE(close_table(context, &table) == 0);
    puts("PASS fresh factory creates one empty MEMORY table and closes its reference");
    result = 0;
done:
    if (close_table(context, &table) != 0)
        result = 1;
    return result;
}

static int collision_and_arguments(krb5_context context)
{
    const struct prisena_kt_memory_id id = { { 2 } };
    krb5_keytab first = NULL, rejected = NULL;
    int result = 1;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, NULL) == EINVAL);
    REQUIRE(prisena_kt_memory_create_exclusive(context, NULL, &rejected) == EINVAL);
    REQUIRE(rejected == NULL);
    REQUIRE(prisena_kt_memory_create_exclusive(NULL, &id, &rejected) == EINVAL);
    REQUIRE(rejected == NULL);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &first) == 0);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &rejected) == EEXIST);
    REQUIRE(rejected == NULL);
    REQUIRE(krb5_kt_have_content(context, first) == KRB5_KT_NOTFOUND);
    result = 0;
done:
    if (close_table(context, &rejected) != 0)
        result = 1;
    if (close_table(context, &first) != 0)
        result = 1;
    if (result == 0)
        puts("PASS observed collisions and null arguments publish no reference");
    return result;
}

static int full_id(krb5_context context)
{
    struct prisena_kt_memory_id id = { { 3 } };
    krb5_keytab first = NULL, last_byte = NULL;
    char first_name[PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT];
    char other_name[PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT];
    int result = 1;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &first) == 0);
    id.bytes[31] = 1;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &last_byte) == 0);
    REQUIRE(krb5_kt_get_name(context, first, first_name, sizeof(first_name)) == 0);
    REQUIRE(krb5_kt_get_name(context, last_byte, other_name, sizeof(other_name)) == 0);
    REQUIRE(strcmp(first_name, other_name) != 0);
    REQUIRE(strlen(first_name) + 1 <= PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT);
    REQUIRE(strlen(other_name) + 1 <= PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT);
    result = 0;
done:
    if (close_table(context, &last_byte) != 0)
        result = 1;
    if (close_table(context, &first) != 0)
        result = 1;
    if (result == 0)
        puts("PASS all 32 identifier bytes distinguish bounded private names");
    return result;
}

static int known_public_entry(const krb5_keytab_entry *entry)
{
    if (entry->principal == NULL || entry->principal->type != KRB5_NT_PRINCIPAL ||
        entry->principal->length != 1 || entry->principal->realm.length != 1 ||
        entry->principal->realm.data == NULL || entry->principal->realm.data[0] != 'R' ||
        entry->principal->data == NULL || entry->principal->data[0].length != 1 ||
        entry->principal->data[0].data == NULL || entry->principal->data[0].data[0] != 'u' ||
        entry->timestamp != 0 || entry->vno != 7 || entry->key.enctype != 20 ||
        entry->key.length != 32 || entry->key.contents == NULL)
        return 0;
    for (size_t i = 0; i < 32; ++i)
        if (entry->key.contents[i] != 0)
            return 0;
    return 1;
}

static int public_copy_and_alias(krb5_context context)
{
    const struct prisena_kt_memory_id id = { { 5 } };
    unsigned char public_zero_key[32] = { 0 };
    krb5_keytab original = NULL, alias = NULL, rejected = NULL, recreated = NULL;
    krb5_principal source = NULL, query = NULL;
    krb5_keytab_entry borrowed, output;
    krb5_kt_cursor cursor = NULL;
    int cursor_live = 0, output_live = 0, result = 1;
    memset(&borrowed, 0, sizeof(borrowed));
    memset(&output, 0, sizeof(output));
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &original) == 0);
    REQUIRE(krb5_parse_name_flags(context, "u@R", KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, &source) == 0);
    borrowed.principal = source;
    borrowed.timestamp = 0;
    borrowed.vno = 7;
    borrowed.key.enctype = 20;
    borrowed.key.length = 32;
    borrowed.key.contents = public_zero_key;
    REQUIRE(krb5_kt_add_entry(context, original, &borrowed) == 0);
    memset(public_zero_key, 0x5a, sizeof(public_zero_key));
    /* add copied both objects; never run an owning destructor on borrowed. */
    memset(&borrowed, 0, sizeof(borrowed));
    krb5_free_principal(context, source);
    source = NULL;
    REQUIRE(krb5_parse_name_flags(context, "u@R", KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, &query) == 0);
    output_live = 1;
    REQUIRE(krb5_kt_get_entry(context, original, query, 7, 20, &output) == 0);
    REQUIRE(known_public_entry(&output));
    REQUIRE(krb5_free_keytab_entry_contents(context, &output) == 0);
    memset(&output, 0, sizeof(output));
    output_live = 0;
    REQUIRE(krb5_kt_start_seq_get(context, original, &cursor) == 0);
    cursor_live = 1;
    output_live = 1;
    REQUIRE(krb5_kt_next_entry(context, original, &output, &cursor) == 0);
    REQUIRE(known_public_entry(&output));
    REQUIRE(krb5_free_keytab_entry_contents(context, &output) == 0);
    memset(&output, 0, sizeof(output));
    output_live = 0;
    REQUIRE(krb5_kt_next_entry(context, original, &output, &cursor) == KRB5_KT_END);
    REQUIRE(krb5_kt_end_seq_get(context, original, &cursor) == 0);
    cursor_live = 0;
    REQUIRE(krb5_kt_dup(context, original, &alias) == 0);
    REQUIRE(close_table(context, &original) == 0);
    REQUIRE(krb5_kt_have_content(context, alias) == 0);
    output_live = 1;
    REQUIRE(krb5_kt_get_entry(context, alias, query, 7, 20, &output) == 0);
    REQUIRE(known_public_entry(&output));
    REQUIRE(krb5_free_keytab_entry_contents(context, &output) == 0);
    memset(&output, 0, sizeof(output));
    output_live = 0;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &rejected) == EEXIST);
    REQUIRE(rejected == NULL);
    REQUIRE(close_table(context, &alias) == 0);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &recreated) == 0);
    REQUIRE(krb5_kt_have_content(context, recreated) == KRB5_KT_NOTFOUND);
    result = 0;
done:
    if (output_live && krb5_free_keytab_entry_contents(context, &output) != 0)
        result = 1;
    memset(&output, 0, sizeof(output));
    if (cursor_live && krb5_kt_end_seq_get(context, original, &cursor) != 0)
        result = 1;
    krb5_free_principal(context, query);
    krb5_free_principal(context, source);
    if (close_table(context, &rejected) != 0)
        result = 1;
    if (close_table(context, &recreated) != 0)
        result = 1;
    if (close_table(context, &alias) != 0)
        result = 1;
    if (close_table(context, &original) != 0)
        result = 1;
    if (result == 0)
        puts("PASS official consumers preserve public copies and true aliases until last close");
    return result;
}

struct competitor {
    krb5_context context;
    const struct prisena_kt_memory_id *id;
    atomic_uint *ready, *go;
    krb5_error_code code;
    krb5_keytab table;
};

static void *compete(void *opaque)
{
    struct competitor *input = opaque;
    atomic_fetch_add_explicit(input->ready, 1, memory_order_release);
    while (!atomic_load_explicit(input->go, memory_order_acquire))
        sched_yield();
    input->code = prisena_kt_memory_create_exclusive(input->context, input->id, &input->table);
    /* Winner reference deliberately stays live until main joins both threads. */
    return NULL;
}

static int concurrent_same_id(krb5_context context)
{
    const struct prisena_kt_memory_id id = { { 6 } };
    atomic_uint ready = 0, go = 0;
    struct competitor inputs[2] = {
        { context, &id, &ready, &go, 0, NULL }, { context, &id, &ready, &go, 0, NULL }
    };
    pthread_t threads[2];
    size_t created = 0, joined = 0;
    int result = 1;
    for (size_t i = 0; i < 2; ++i) {
        REQUIRE(pthread_create(&threads[i], NULL, compete, &inputs[i]) == 0);
        created++;
    }
    while (atomic_load_explicit(&ready, memory_order_acquire) != 2)
        sched_yield();
    atomic_store_explicit(&go, 1, memory_order_release);
    for (; joined < created; ++joined)
        if (pthread_join(threads[joined], NULL) != 0)
            _Exit(2); /* Cannot claim reap/cleanup after an indeterminate join. */
    REQUIRE((inputs[0].code == 0 && inputs[0].table != NULL &&
             inputs[1].code == EEXIST && inputs[1].table == NULL) ||
            (inputs[1].code == 0 && inputs[1].table != NULL &&
             inputs[0].code == EEXIST && inputs[0].table == NULL));
    result = 0;
done:
    atomic_store_explicit(&go, 1, memory_order_release);
    for (; joined < created; ++joined)
        if (pthread_join(threads[joined], NULL) != 0)
            _Exit(2);
    for (size_t i = 0; i < 2; ++i)
        if (close_table(context, &inputs[i].table) != 0)
            result = 1;
    if (result == 0)
        puts("PASS two real threads produce one fresh winner and one collision before retirement");
    return result;
}

static int foreign_pressure(krb5_context context)
{
    const struct prisena_kt_memory_id id = { { 7 } };
    krb5_keytab foreign[PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT + 1] = { NULL };
    krb5_keytab rejected = NULL;
    char name[256];
    int prefix_bytes, result = 1;
    for (size_t i = 0; i < PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT + 1; ++i) {
        prefix_bytes = snprintf(name, sizeof(name), "MEMORY:prisena-public-foreign-%03zu-", i);
        REQUIRE(prefix_bytes > 0 && (size_t)prefix_bytes + 192 < sizeof(name));
        memset(name + prefix_bytes, 'x', 192);
        name[prefix_bytes + 192] = '\0';
        REQUIRE(krb5_kt_resolve(context, name, &foreign[i]) == 0);
    }
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &rejected) == E2BIG);
    REQUIRE(rejected == NULL);
    result = 0;
done:
    if (close_table(context, &rejected) != 0)
        result = 1;
    for (size_t i = 0; i < PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT + 1; ++i)
        if (close_table(context, &foreign[i]) != 0)
            result = 1;
    if (result == 0)
        puts("PASS factory refuses bounded admission under longer foreign registry pressure");
    return result;
}

static int capacity(krb5_context context)
{
    struct prisena_kt_memory_id id = { { 4 } };
    krb5_keytab tables[PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT + 1] = { NULL };
    int result = 1;
    for (size_t i = 0; i < PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT; ++i) {
        id.bytes[31] = (unsigned char)i;
        REQUIRE(prisena_kt_memory_create_exclusive(context, &id, &tables[i]) == 0);
    }
    id.bytes[31] = PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT;
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id,
            &tables[PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT]) == E2BIG);
    REQUIRE(tables[PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT] == NULL);
    REQUIRE(close_table(context, &tables[5]) == 0);
    REQUIRE(prisena_kt_memory_create_exclusive(context, &id,
            &tables[PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT]) == 0);
    result = 0;
done:
    for (size_t i = 0; i < PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT + 1; ++i)
        if (close_table(context, &tables[i]) != 0)
            result = 1;
    if (result == 0)
        puts("PASS factory admits 64 tables refuses the next and reuses released capacity");
    return result;
}

static int emit_runtime(void)
{
    const char *symbols[] = { "prisena_kt_memory_create_exclusive", "krb5_kt_get_type",
        "krb5_kt_add_entry", "krb5_kt_get_entry", "krb5_kt_start_seq_get",
        "krb5_kt_next_entry", "krb5_kt_end_seq_get", "krb5_kt_dup",
        "krb5_kt_have_content", "krb5_kt_close", "krb5_free_keytab_entry_contents",
        "krb5_init_context_profile", "krb5_free_context", "krb5_kt_get_name",
        "krb5_parse_name_flags", "krb5_free_principal", "krb5_kt_resolve" };
    int result = 1;
    uint32_t count = _dyld_image_count();
    REQUIRE(count > 0 && count <= 1024);
    for (size_t i = 0; i < sizeof(symbols) / sizeof(symbols[0]); ++i) {
        Dl_info info;
        void *symbol = dlsym(RTLD_DEFAULT, symbols[i]);
        REQUIRE(symbol != NULL && dladdr(symbol, &info) != 0 && info.dli_fname != NULL);
        printf("SYMBOL\t%s\t%s\n", symbols[i], info.dli_fname);
    }
    for (uint32_t i = 0; i < count; ++i) {
        const char *name = _dyld_get_image_name(i);
        REQUIRE(name != NULL);
        printf("IMAGE\t%s\n", name);
    }
    printf("ABI\tidBytes\t%zu\tidAlignment\t%zu\tcontextBytes\t%zu\tkeytabBytes\t%zu\n",
           sizeof(struct prisena_kt_memory_id), _Alignof(struct prisena_kt_memory_id),
           sizeof(krb5_context), sizeof(krb5_keytab));
    puts("PASS actual controlled factory symbols and runtime images");
    result = 0;
done:
    return result;
}

int main(void)
{
    const struct hdfs_profile_bytes path[] = { BYTES("libdefaults"), BYTES("default_realm") };
    const struct hdfs_profile_bytes realm = BYTES("PRISENA.FACTORY.INVALID");
    const struct hdfs_profile_relation relation = { path, 2, &realm, 1 };
    profile_t profile = NULL;
    krb5_context context = NULL;
    int result = 1;
    REQUIRE(hdfs_profile_create(&relation, 1, &profile) == 0);
    REQUIRE(krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &context) == 0);
    profile_release(profile);
    profile = NULL;
    REQUIRE(emit_runtime() == 0);
    REQUIRE(basic(context) == 0);
    REQUIRE(collision_and_arguments(context) == 0);
    REQUIRE(full_id(context) == 0);
    REQUIRE(public_copy_and_alias(context) == 0);
    REQUIRE(concurrent_same_id(context) == 0);
    REQUIRE(capacity(context) == 0);
    REQUIRE(foreign_pressure(context) == 0);
    result = 0;
done:
    krb5_free_context(context);
    profile_release(profile);
    return result;
}
