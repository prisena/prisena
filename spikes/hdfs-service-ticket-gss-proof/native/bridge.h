#ifndef PRISENA_SERVICE_TICKET_PROOF_BRIDGE_H
#define PRISENA_SERVICE_TICKET_PROOF_BRIDGE_H
#include <stddef.h>
#include <stdint.h>

#define BRIDGE_MAX_BUNDLE 32784u
#define BRIDGE_MAX_CREDENTIAL 16384u
typedef struct bridge_worker bridge_worker;
typedef struct { int32_t stage; int32_t code; int64_t detail; } bridge_error;
enum { BRIDGE_OK = 0, BRIDGE_INPUT = 1, BRIDGE_IO = 2, BRIDGE_MIT = 3,
       BRIDGE_LIMIT = 4, BRIDGE_PRINCIPAL = 5, BRIDGE_EXPIRY = 6,
       BRIDGE_ENCTYPE = 7, BRIDGE_GSS_PROFILE_UNPROVED = 8 };

/* Only two exact service credentials leave this call; never its TGT/keytab. */
int bridge_host_acquire(const char *profile_path, const char *keytab_path,
    const char *client, const char *nn_spn, const char *dn_spn,
    uint32_t min_life_seconds, uint8_t **bundle, size_t *bundle_len,
    bridge_error *error);
void bridge_bundle_free(uint8_t *bundle, size_t bundle_len);

/* Diagnostic=1 permits original MIT's unproved GSS profile boundary explicitly.
 * Strict=0 requires the controlled prototype's sealed-profile/cache-only hook. */
int bridge_worker_import(const char *profile_path, const uint8_t *bundle,
    size_t bundle_len, const char *client, const char *nn_spn, const char *dn_spn,
    uint32_t min_life_seconds, int diagnostic_gss_import,
    bridge_worker **worker, bridge_error *error);
void *bridge_worker_gss_cred(bridge_worker *worker, size_t index);
int64_t bridge_worker_expiry(const bridge_worker *worker, size_t index);
int32_t bridge_worker_enctype(const bridge_worker *worker, size_t index);
int bridge_worker_explicit_gss_profile(const bridge_worker *worker);
int bridge_worker_service_only_inventory(const bridge_worker *worker);
uintptr_t bridge_gss_init_address(void);
int32_t bridge_gss_context_enctype(void *context, int32_t *enctype);
void bridge_worker_free(bridge_worker *worker);
/* Finite framing test only: no files, credential acquisition or GSS calls. */
int bridge_framing_selftest(void);
#endif
