#ifndef PRISENA_SCOPED_GSS_H
#define PRISENA_SCOPED_GSS_H
#include <stddef.h>
#include <stdint.h>
#include "immutable_profile.h"

#define PG_MAX_SERVICES 2u
#define PG_MAX_CHANNELS 4u
#define PG_MAX_PRINCIPAL 1024u
#define PG_MAX_TICKET 65536u
#define PG_OUTPUT_CAPACITY 65536u

typedef struct pg_owner pg_owner;
struct pg_bytes { const unsigned char *data; size_t len; };
struct pg_service {
    struct pg_bytes principal;
    struct pg_bytes ticket;
    struct pg_bytes session_key; /* Exactly 32 bytes; enctype 20 only. */
    int32_t start_time;
    int32_t end_time;
};
struct pg_frozen {
    const struct hdfs_profile_relation *relations;
    size_t relation_count;
    struct pg_bytes client;
    const struct pg_service *services;
    size_t service_count;
};
struct pg_channel { unsigned char owner[16]; uint32_t slot; uint32_t generation; };
struct pg_status {
    uint32_t major; uint32_t minor;
    uint32_t cleanup_major; uint32_t cleanup_minor;
};
struct pg_output { unsigned char *data; size_t capacity; size_t len; };
/* Caller readable input storage is stable during create and may be freed after
 * return. Owner pointers have one exclusive close lease. Quiesce callers before
 * close; arbitrary stale C pointers and concurrent owner destruction are excluded.
 * Operations on a live owner serialize internally; distinct owners may coexist.
 * Exact realm-qualified principal names only; no cache/keytab/profile paths.
 * errno-style return codes; bounded numeric GSS status, no formatted error text.
 * This slice emits FIRST AP-REQ only. It never establishes or claims privacy. */
int pg_owner_create(const struct pg_frozen *, pg_owner **, struct pg_status *);
int pg_channel_open(pg_owner *, uint32_t service_slot, struct pg_channel *);
int pg_channel_first_step(pg_owner *, struct pg_channel, struct pg_output *,
                          struct pg_status *);
int pg_channel_close(pg_owner *, struct pg_channel *, struct pg_status *);
int pg_owner_close(pg_owner **, struct pg_status *);
#endif
