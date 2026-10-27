#ifndef PRISENA_KT_MEMORY_H
#define PRISENA_KT_MEMORY_H

#include <krb5.h>

#define PRISENA_KT_MEMORY_ID_BYTES 32u
#define PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT 64u
#define PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT 128u

struct prisena_kt_memory_id {
    unsigned char bytes[PRISENA_KT_MEMORY_ID_BYTES];
};

/* Native-only controlled interface. Not installed as an application ABI.
 * The initialized explicit context, readable ID and writable output are
 * trusted caller storage, stable and nonoverlapping during the call.
 * No concurrent final close/use of a returned handle is supported.
 * Fresh success owns one real reference. EEXIST/E2BIG publishes no reference.
 * The 64-table limit applies to this factory, not generic MIT keytab users.
 */
krb5_error_code KRB5_CALLCONV
prisena_kt_memory_create_exclusive(krb5_context context,
                                  const struct prisena_kt_memory_id *private_id,
                                  krb5_keytab *out);

#endif
