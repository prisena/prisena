#include "scoped_gss.h"
#include <assert.h>
#include <errno.h>
#include <gssapi/gssapi.h>
#include <gssapi/gssapi_ext.h>
#include <krb5.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
/* Exact-source MIT 1.22.2 fixture/observation functions, not product exports. */
extern krb5_error_code encode_krb5_ticket(const krb5_ticket *, krb5_data **);
extern krb5_error_code decode_krb5_ap_req(const krb5_data *, krb5_ap_req **);
extern krb5_error_code decode_krb5_authenticator(const krb5_data *, krb5_authenticator **);
extern void krb5_free_ap_req(krb5_context, krb5_ap_req *);

struct fixture {
    krb5_context context;
    krb5_principal service_principal;
    krb5_data *encoded;
    unsigned char key[32];
    struct pg_service service;
    struct pg_frozen frozen;
    char realm[24];
    struct hdfs_profile_bytes path[2];
    struct hdfs_profile_bytes values[1];
    struct hdfs_profile_relation relation;
};
static struct pg_bytes bytes(const char *s)
{ struct pg_bytes b = {(const unsigned char *)s, strlen(s)}; return b; }
static void fixture_init(struct fixture *f, const char *client, const char *server,
                          const char *realm, unsigned char seed)
{
    krb5_ticket ticket;
    unsigned char ciphertext[40] = {0};
    profile_t profile = NULL;
    size_t i;
    memset(f, 0, sizeof(*f));
    assert(strlen(realm) < sizeof(f->realm));
    strcpy(f->realm, realm);
    f->path[0].data = "libdefaults"; f->path[0].len = 11;
    f->path[1].data = "default_realm"; f->path[1].len = 13;
    f->values[0].data = f->realm; f->values[0].len = strlen(f->realm);
    f->relation.path = f->path; f->relation.depth = 2;
    f->relation.values = f->values; f->relation.value_count = 1;
    assert(hdfs_profile_create(&f->relation, 1, &profile) == 0);
    assert(krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &f->context) == 0);
    profile_release(profile);
    assert(krb5_parse_name_flags(f->context, server,
                KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, &f->service_principal) == 0);
    memset(&ticket, 0, sizeof(ticket));
    ticket.magic = KV5M_TICKET;
    ticket.server = f->service_principal;
    ticket.enc_part.enctype = 20;
    ticket.enc_part.kvno = 1;
    ticket.enc_part.ciphertext.data = (char *)ciphertext;
    ticket.enc_part.ciphertext.length = sizeof(ciphertext);
    assert(encode_krb5_ticket(&ticket, &f->encoded) == 0);
    for (i = 0; i < sizeof(f->key); ++i)
        f->key[i] = (unsigned char)(seed + i);
    f->service.principal = bytes(server);
    f->service.ticket.data = (const unsigned char *)f->encoded->data;
    f->service.ticket.len = f->encoded->length;
    f->service.session_key.data = f->key;
    f->service.session_key.len = sizeof(f->key);
    f->service.start_time = (int32_t)time(NULL) - 1;
    f->service.end_time = f->service.start_time + 600;
    f->frozen.relations = &f->relation;
    f->frozen.relation_count = 1;
    f->frozen.client = bytes(client);
    f->frozen.services = &f->service;
    f->frozen.service_count = 1;
}
static void fixture_clear(struct fixture *f)
{
    krb5_free_data(f->context, f->encoded);
    krb5_free_principal(f->context, f->service_principal);
    krb5_free_context(f->context);
}
static pg_owner *create(struct fixture *f)
{
    pg_owner *o = NULL;
    struct pg_status status;
    assert(pg_owner_create(&f->frozen, &o, &status) == 0 && o != NULL);
    assert(status.major == 0 && status.cleanup_major == 0);
    return o;
}
/* Independently decode the actual emitted ticket and decrypt its actual
 * Authenticator with the known fixture key. No acceptor or AP-REP is involved. */
static void verify_ap_req(struct fixture *f, struct pg_output out,
                           const char *client_name, const unsigned char key[32])
{
    const unsigned char oid_bytes[] = {0x2a,0x86,0x48,0x86,0xf7,0x12,0x01,0x02,0x02};
    gss_OID_desc oid = {sizeof(oid_bytes), (void *)oid_bytes};
    gss_buffer_desc input = {out.len, out.data}, decoded = GSS_C_EMPTY_BUFFER;
    krb5_data encoded, plain;
    krb5_ap_req *request = NULL;
    krb5_authenticator *auth = NULL;
    krb5_principal expected = NULL;
    krb5_keyblock session;
    OM_uint32 minor;
    assert(gss_decapsulate_token(&input, &oid, &decoded) == GSS_S_COMPLETE);
    assert(decoded.length > 2 && ((unsigned char *)decoded.value)[0] == 1 &&
           ((unsigned char *)decoded.value)[1] == 0);
    encoded.data = (char *)decoded.value + 2;
    encoded.length = (unsigned int)(decoded.length - 2);
    assert(decode_krb5_ap_req(&encoded, &request) == 0);
    assert(krb5_principal_compare(f->context, request->ticket->server,
                                  f->service_principal));
    assert(request->authenticator.enctype == 20);
    memset(&session, 0, sizeof(session));
    session.enctype = 20; session.length = 32; session.contents = (unsigned char *)key;
    plain.data = malloc(request->authenticator.ciphertext.length);
    assert(plain.data != NULL);
    plain.length = request->authenticator.ciphertext.length;
    assert(krb5_c_decrypt(f->context, &session, KRB5_KEYUSAGE_AP_REQ_AUTH, NULL,
                         &request->authenticator, &plain) == 0);
    assert(decode_krb5_authenticator(&plain, &auth) == 0);
    assert(krb5_parse_name_flags(f->context, client_name,
                KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, &expected) == 0);
    assert(krb5_principal_compare(f->context, auth->client, expected));
    assert(auth->subkey != NULL && auth->subkey->enctype == 20 &&
           auth->subkey->length == 32);
    krb5_free_principal(f->context, expected);
    krb5_free_authenticator(f->context, auth);
    free(plain.data);
    krb5_free_ap_req(f->context, request);
    assert(gss_release_buffer(&minor, &decoded) == GSS_S_COMPLETE);
}
struct step_args {
    pg_owner *owner;
    struct pg_channel channel;
    unsigned char bytes[PG_OUTPUT_CAPACITY];
    struct pg_output output;
    struct pg_status status;
    int result;
};
static void *step_on_thread(void *arg)
{
    struct step_args *a = arg;
    a->output.data = a->bytes; a->output.capacity = sizeof(a->bytes);
    a->result = pg_channel_first_step(a->owner, a->channel, &a->output, &a->status);
    return NULL;
}
struct close_args { pg_owner *owner; int result; struct pg_status status; };
static void *close_on_thread(void *arg)
{
    struct close_args *a = arg;
    a->result = pg_owner_close(&a->owner, &a->status);
    return NULL;
}
int main(void)
{
    struct fixture a, b;
    pg_owner *one = NULL, *two = NULL, *rejected = NULL, *expired = NULL;
    pg_owner *two_services = NULL;
    struct pg_status status;
    struct pg_channel first, second, stale, quota[PG_MAX_CHANNELS], extra;
    unsigned char buffer[PG_OUTPUT_CAPACITY], key_a[32], key_b[32];
    struct pg_output out = {buffer, sizeof(buffer), 0};
    struct pg_service partial[2];
    struct pg_frozen bad;
    struct close_args close_args;
    struct step_args parallel[2];
    pthread_t threads[2];
    pthread_t thread;
    size_t i;
    assert(pg_owner_create(NULL, &rejected, &status) == EINVAL && rejected == NULL);
    puts("PASS invalid constructor input leaves no owner");
    fixture_init(&a, "alice@SCOPE.ONE", "nn/one@SCOPE.ONE", "SCOPE.ONE", 1);
    fixture_init(&b, "bob@SCOPE.TWO", "dn/two@SCOPE.TWO", "SCOPE.TWO", 55);
    one = create(&a); two = create(&b);
    memcpy(key_a, a.key, sizeof(key_a)); memcpy(key_b, b.key, sizeof(key_b));
    partial[0] = a.service; partial[1] = b.service;
    bad = a.frozen; bad.services = partial; bad.service_count = 2;
    assert(pg_owner_create(&bad, &two_services, &status) == 0);
    assert(pg_channel_open(two_services, 1, &first) == 0);
    assert(pg_channel_first_step(two_services, first, &out, &status) == 0);
    verify_ap_req(&b, out, "alice@SCOPE.ONE", key_b);
    assert(pg_owner_close(&two_services, &status) == 0);
    puts("PASS independent profiles/identities and exact frozen second-service slot");
    memset(a.key, 0, sizeof(a.key)); memset(b.key, 0, sizeof(b.key));
    memset(a.realm, 'x', strlen(a.realm)); memset(b.realm, 'y', strlen(b.realm));
    krb5_free_data(a.context, a.encoded); a.encoded = NULL;
    krb5_free_data(b.context, b.encoded); b.encoded = NULL;
    assert(pg_channel_open(one, 0, &first) == 0);
    assert(pg_channel_open(two, 0, &second) == 0);
    assert(pg_channel_first_step(two, first, &out, &status) == EACCES && out.len == 0);
    puts("PASS mixed-owner channel is refused");
    out.capacity--;
    assert(pg_channel_first_step(one, first, &out, &status) == EINVAL && out.len == 0);
    out.capacity++;
    assert(pg_channel_first_step(one, first, &out, &status) == 0);
    assert(status.major == GSS_S_CONTINUE_NEEDED && status.minor == 0);
    verify_ap_req(&a, out, "alice@SCOPE.ONE", key_a);
    assert(pg_channel_first_step(one, first, &out, &status) == EALREADY && out.len == 0);
    assert(pg_channel_first_step(two, second, &out, &status) == 0);
    assert(status.major == GSS_S_CONTINUE_NEEDED && status.minor == 0);
    verify_ap_req(&b, out, "bob@SCOPE.TWO", key_b);
    puts("PASS native AP-REQ has exact client/service and AES-SHA2 subkey after input mutation/free");
    stale = first;
    assert(pg_channel_close(one, &first, &status) == 0);
    assert(pg_channel_close(one, &stale, &status) == EACCES);
    assert(pg_channel_open(one, 0, &first) == 0);
    assert(pg_channel_first_step(one, stale, &out, &status) == EACCES);
    assert(pg_channel_close(one, &first, NULL) == 0);
    assert(pg_channel_open(one, 1, &extra) == EACCES);
    for (i = 0; i < PG_MAX_CHANNELS; ++i)
        assert(pg_channel_open(one, 0, &quota[i]) == 0);
    assert(pg_channel_open(one, 0, &extra) == EMFILE);
    for (i = 0; i < PG_MAX_CHANNELS; ++i)
        assert(pg_channel_close(one, &quota[i], &status) == 0);
    puts("PASS finite service/channel quota and stale generation refusal");
    assert(pg_channel_close(two, &second, &status) == 0);
    memset(parallel, 0, sizeof(parallel));
    parallel[0].owner = one; parallel[1].owner = two;
    assert(pg_channel_open(one, 0, &parallel[0].channel) == 0);
    assert(pg_channel_open(two, 0, &parallel[1].channel) == 0);
    assert(pthread_create(&threads[0], NULL, step_on_thread, &parallel[0]) == 0);
    assert(pthread_create(&threads[1], NULL, step_on_thread, &parallel[1]) == 0);
    assert(pthread_join(threads[0], NULL) == 0);
    assert(pthread_join(threads[1], NULL) == 0);
    assert(parallel[0].result == 0 && parallel[1].result == 0);
    verify_ap_req(&a, parallel[0].output, "alice@SCOPE.ONE", key_a);
    verify_ap_req(&b, parallel[1].output, "bob@SCOPE.TWO", key_b);
    assert(pg_channel_close(one, &parallel[0].channel, &status) == 0);
    second = parallel[1].channel;
    puts("PASS distinct owners concurrently produce their own native authenticators");
    /* Fresh fixtures for failure admission; the live second owner is unaffected. */
    fixture_clear(&a);
    fixture_init(&a, "alice@SCOPE.ONE", "nn/one@SCOPE.ONE", "SCOPE.ONE", 1);
    bad = a.frozen; bad.client = bytes("unqualified");
    assert(pg_owner_create(&bad, &rejected, &status) != 0 && rejected == NULL);
    partial[0] = a.service; partial[1] = a.service;
    partial[1].principal = bytes("dn/different@SCOPE.ONE");
    bad = a.frozen; bad.services = partial; bad.service_count = 2;
    assert(pg_owner_create(&bad, &rejected, &status) != 0 && rejected == NULL);
    assert(status.cleanup_major == 0 && status.cleanup_minor == 0);
    a.service.session_key.len = 31;
    assert(pg_owner_create(&a.frozen, &rejected, &status) == EINVAL && rejected == NULL);
    a.service.session_key.len = 32;
    a.service.end_time = (int32_t)time(NULL) - 1;
    a.service.start_time = a.service.end_time - 60;
    assert(pg_owner_create(&a.frozen, &rejected, &status) != 0 && rejected == NULL);
    a.service.start_time = (int32_t)time(NULL) - 1;
    a.service.end_time = (int32_t)time(NULL) + 2;
    expired = create(&a);
    assert(pg_channel_open(expired, 0, &first) == 0);
    while ((int32_t)time(NULL) < a.service.end_time) {
        struct timespec delay = {0, 10000000L};
        assert(nanosleep(&delay, NULL) == 0);
    }
    assert((int32_t)time(NULL) == a.service.end_time);
    assert(pg_channel_first_step(expired, first, &out, &status) == EIO);
    assert(out.len == 0 && status.major != 0);
    assert(pg_channel_close(expired, &first, &status) == EACCES);
    assert(pg_owner_close(&expired, &status) == 0);
    puts("PASS actual frozen end-time second refuses and retires the channel");
    assert(pg_channel_close(two, &second, &status) == 0);
    assert(pg_channel_open(two, 0, &second) == 0);
    assert(pg_channel_first_step(two, second, &out, &status) == 0);
    verify_ap_req(&b, out, "bob@SCOPE.TWO", key_b);
    puts("PASS partial construction/expired/wrong-key-length refusal leaves other owner usable");
    assert(pg_owner_close(&one, &status) == 0 && one == NULL);
    assert(pg_owner_close(&one, NULL) == 0);
    close_args.owner = two; two = NULL; close_args.result = -1;
    assert(pthread_create(&thread, NULL, close_on_thread, &close_args) == 0);
    assert(pthread_join(thread, NULL) == 0);
    assert(close_args.result == 0 && close_args.owner == NULL);
    puts("PASS public close destroys partial GSS context on a different sequential thread");
    fixture_clear(&a); fixture_clear(&b);
    return 0;
}
