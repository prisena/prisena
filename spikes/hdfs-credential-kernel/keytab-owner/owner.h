#ifndef PRISENA_HOST_KEYTAB_OWNER_H
#define PRISENA_HOST_KEYTAB_OWNER_H

#include <stddef.h>
#include <stdint.h>

#define HKO_MAX_RAW_BYTES 46080u
#define HKO_MAX_ENTRIES 64u
#define HKO_MAX_COMPONENTS 8u
#define HKO_MAX_FIELD_BYTES 255u
#define HKO_MAX_KEY_BYTES 1024u
#define HKO_MAX_CANONICAL_BYTES 1024u
#define HKO_NO_ENTRY UINT32_MAX

struct hko_bytes { const unsigned char *data; size_t len; };
struct hko_principal_view {
    struct hko_bytes realm, components[HKO_MAX_COMPONENTS];
    uint32_t component_count, name_type_bits;
};
struct hko_entry_view {
    struct hko_principal_view principal;
    struct hko_bytes key;
    uint32_t effective_kvno, timestamp_bits;
    int32_t enctype_mit;
};
struct hko_input {
    size_t original_raw_bytes;
    const struct hko_entry_view *entries;
    size_t entry_count;
    struct hko_bytes explicit_canonical_client, configured_realm;
};
struct hko_confirmation {
    char canonical_client[HKO_MAX_CANONICAL_BYTES + 1];
    uint32_t selected_entry, kvno, client_type, enctype, key_bytes;
};
enum hko_result { HKO_READY, HKO_REJECTED, HKO_NATIVE_ERROR, HKO_CLEANUP_REQUIRED };
enum hko_error {
    HKO_OK, HKO_BAD_INPUT, HKO_BAD_BOUNDS, HKO_BAD_TEXT, HKO_BAD_CANONICAL,
    HKO_WRONG_REALM, HKO_UNSUPPORTED_CLIENT, HKO_NO_SELECTED_KEY,
    HKO_BAD_SELECTED_KEY, HKO_BAD_KEY_VERSION, HKO_AMBIGUOUS_KEY,
    HKO_NATIVE_FAILURE, HKO_IMPORTED_MISMATCH, HKO_RETIRE_FAILED
};
struct hko_status {
    enum hko_error error;
    uint32_t entry;
    int32_t native_code, cleanup_code;
};
typedef struct hko_owner hko_owner;

/* Trusted native spans/descriptors are readable, stable during the synchronous
 * call, and nonoverlapping with writable outputs. No I/O/provenance is supplied
 * by these descriptors: the separate adapter must hold strict-parser proof.
 * No concurrent use/retire, stale pointer or reentrant callback is supported.
 * READY returns one owner and safe cursor-derived metadata. Ordinary errors
 * return null/zero confirmation after known cleanup. CLEANUP_REQUIRED returns
 * only a terminal caller-owned cleanup obligation; it grants no use authority.
 */
enum hko_result hko_owner_create(const struct hko_input *, hko_owner **out,
                                 struct hko_confirmation *, struct hko_status *);
/* NULL is idempotent success. Success consumes/nulls the owner. An unexpected
 * native close failure preserves a terminal local obligation; no retry/fallback,
 * background quarantine, erasure or native-account-zero promise follows. */
int hko_owner_retire(hko_owner **inout, struct hko_status *);

#endif
