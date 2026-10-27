/* Existing public resolve control: actual collision behavior misses fresh-only policy. */
#include "immutable_profile.h"
#include <errno.h>
#include <krb5.h>
#include <stdio.h>

#define BYTES(s) { (s), sizeof(s) - 1 }
int main(void)
{
    const struct hdfs_profile_bytes path[] = { BYTES("libdefaults"), BYTES("default_realm") };
    const struct hdfs_profile_bytes realm = BYTES("PRISENA.FACTORY.INVALID");
    const struct hdfs_profile_relation relation = { path, 2, &realm, 1 };
    profile_t profile = NULL;
    krb5_context context = NULL;
    krb5_keytab first = NULL, second = NULL;
    krb5_error_code collision;
    int result = 2;
    if (hdfs_profile_create(&relation, 1, &profile) != 0 ||
        krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &context) != 0)
        goto done;
    if (krb5_kt_resolve(context, "MEMORY:prisena-public-resolve-control", &first) != 0)
        goto done;
    collision = krb5_kt_resolve(context, "MEMORY:prisena-public-resolve-control", &second);
    if (collision == EEXIST && second == NULL) {
        result = 0;
    } else if (collision == 0 && second != NULL) {
        puts("RED existing named resolve acquires another reference instead of refusing collision");
        result = 1;
    }
done:
    /* Both references must close even when native handle values are equal. */
    if (second != NULL && krb5_kt_close(context, second) != 0)
        result = 2;
    if (first != NULL && krb5_kt_close(context, first) != 0)
        result = 2;
    krb5_free_context(context);
    profile_release(profile);
    return result;
}
