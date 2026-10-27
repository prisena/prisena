/* Loading/profile/context ABI smoke only. No credentials, GSS or network calls. */
#include "immutable_profile.h"
#include <dlfcn.h>
#include <krb5.h>
#include <mach-o/dyld.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BYTES(s) { (s), sizeof(s) - 1 }
#define REQUIRE(expr) do { if (!(expr)) { \
    fprintf(stderr, "profile/context smoke failed at line %d\n", __LINE__); \
    goto done; } } while (0)

static int explicit_value(profile_t profile, const char *field, const char *expected)
{
    char *value = NULL;
    long code = profile_get_string(profile, "libdefaults", field, NULL, NULL, &value);
    int equal = code == 0 && value != NULL && strcmp(value, expected) == 0;
    profile_release_string(value);
    return equal;
}

int main(void)
{
    char realm[] = "PRISENA.LOADING.INVALID";
    const struct hdfs_profile_bytes realm_path[] = {
        BYTES("libdefaults"), BYTES("default_realm")
    };
    const struct hdfs_profile_bytes types_path[] = {
        BYTES("libdefaults"), BYTES("permitted_enctypes")
    };
    const struct hdfs_profile_bytes realm_value = { realm, sizeof(realm) - 1 };
    const struct hdfs_profile_bytes types_value = BYTES("aes256-cts-hmac-sha384-192");
    const struct hdfs_profile_relation relations[] = {
        { realm_path, 2, &realm_value, 1 }, { types_path, 2, &types_value, 1 }
    };
    const char *names[] = { "libdefaults", "default_realm", NULL };
    const char *symbols[] = { "krb5_init_context_profile", "krb5_copy_context",
                              "krb5_get_profile", "profile_get_string" };
    profile_t original = NULL, copied = NULL, retained = NULL;
    krb5_context context = NULL, context_copy = NULL;
    size_t index;
    int result = 1;

    REQUIRE(hdfs_profile_create(relations, 2, &original) == 0);
    realm[0] = 'X';
    REQUIRE(explicit_value(original, "default_realm", "PRISENA.LOADING.INVALID"));
    REQUIRE(profile_update_relation(original, names, "PRISENA.LOADING.INVALID",
                                    "ALTERED.INVALID") == PROF_UNSUPPORTED);
    puts("PASS explicit immutable profile survives caller mutation and refuses update");

    REQUIRE(krb5_init_context_profile(original, KRB5_INIT_CONTEXT_SECURE, &context) == 0);
    profile_release(original);
    original = NULL;
    REQUIRE(krb5_copy_context(context, &context_copy) == 0);
    REQUIRE(krb5_get_profile(context_copy, &copied) == 0);
    krb5_free_context(context);
    context = NULL;
    REQUIRE(explicit_value(copied, "default_realm", "PRISENA.LOADING.INVALID"));
    REQUIRE(explicit_value(copied, "permitted_enctypes", "aes256-cts-hmac-sha384-192"));
    profile_release(copied);
    copied = NULL;
    REQUIRE(krb5_get_profile(context_copy, &retained) == 0);
    krb5_free_context(context_copy);
    context_copy = NULL;
    REQUIRE(explicit_value(retained, "default_realm", "PRISENA.LOADING.INVALID"));
    profile_release(retained);
    retained = NULL;
    puts("PASS copied MIT context and profile outlive original owners and release");

    for (index = 0; index < sizeof(symbols) / sizeof(symbols[0]); ++index) {
        Dl_info info;
        void *symbol = dlsym(RTLD_DEFAULT, symbols[index]);
        REQUIRE(symbol != NULL && dladdr(symbol, &info) != 0 && info.dli_fname != NULL);
        printf("SYMBOL\t%s\t%s\n", symbols[index], info.dli_fname);
    }
    for (uint32_t image = 0; image < _dyld_image_count(); ++image) {
        const char *name = _dyld_get_image_name(image);
        REQUIRE(name != NULL);
        printf("IMAGE\t%s\n", name);
    }
    puts("PASS runtime image and public MIT symbol metadata emitted");
    result = 0;
done:
    profile_release(retained);
    profile_release(copied);
    profile_release(original);
    krb5_free_context(context_copy);
    krb5_free_context(context);
    return result;
}
