/* Compiled inside the controlled MIT GSS library, never against system GSS. */
#include "gssapiP_krb5.h"
#include "scoped_gss.h"
#include <pthread.h>

struct pg_slot {
    gss_name_t name;
    gss_cred_id_t credential;
};
struct pg_connection {
    gss_ctx_id_t context;
    uint32_t generation;
    uint32_t service;
    int live;
    int stepped;
};
struct pg_owner {
    pthread_mutex_t lock;
    unsigned char identity[16];
    profile_t profile;
    krb5_context context;
    struct pg_slot services[PG_MAX_SERVICES];
    size_t service_count;
    struct pg_connection channels[PG_MAX_CHANNELS];
};

static void set_status(struct pg_status *s, OM_uint32 major, OM_uint32 minor)
{ if (s != NULL) { s->major = major; s->minor = minor;
                   s->cleanup_major = 0; s->cleanup_minor = 0; } }
static int native_error(struct pg_status *s, krb5_error_code code)
{ set_status(s, GSS_S_FAILURE, (OM_uint32)code); return code == ENOMEM ? ENOMEM : EIO; }

/* Reject malformed UTF-8, embedded NUL and non-shortest/invalid scalar values. */
static int valid_text(struct pg_bytes b)
{
    size_t i = 0, n;
    uint32_t c, min;
    unsigned char first;
    if (b.data == NULL || b.len == 0 || b.len > PG_MAX_PRINCIPAL)
        return 0;
    while (i < b.len) {
        first = b.data[i++];
        if (first == 0)
            return 0;
        if (first < 0x80)
            continue;
        if (first >= 0xc2 && first <= 0xdf) { n = 1; c = first & 31; min = 0x80; }
        else if (first >= 0xe0 && first <= 0xef) { n = 2; c = first & 15; min = 0x800; }
        else if (first >= 0xf0 && first <= 0xf4) { n = 3; c = first & 7; min = 0x10000; }
        else return 0;
        if (n > b.len - i)
            return 0;
        while (n-- != 0) {
            if ((b.data[i] & 0xc0) != 0x80)
                return 0;
            c = (c << 6) | (b.data[i++] & 63);
        }
        if (c < min || c > 0x10ffff || (c >= 0xd800 && c <= 0xdfff))
            return 0;
    }
    return 1;
}

static krb5_error_code parse_exact(krb5_context context, struct pg_bytes bytes,
                                   krb5_principal *out)
{
    char text[PG_MAX_PRINCIPAL + 1], *canonical = NULL;
    krb5_error_code code;
    *out = NULL;
    if (!valid_text(bytes))
        return EINVAL;
    memcpy(text, bytes.data, bytes.len);
    text[bytes.len] = 0;
    code = krb5_parse_name_flags(context, text,
                               KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, out);
    if (code != 0)
        return code;
    code = krb5_unparse_name(context, *out, &canonical);
    if (code == 0 && (strlen(canonical) != bytes.len ||
                      memcmp(canonical, bytes.data, bytes.len) != 0))
        code = EINVAL;
    if (code == 0 && (krb5_princ_size(context, *out) == 0 ||
                     krb5_princ_realm(context, *out)->length == 0))
        code = EINVAL;
    if (code == 0 && krb5_princ_component(context, *out, 0)->length == 6 &&
        memcmp(krb5_princ_component(context, *out, 0)->data, "krbtgt", 6) == 0)
        code = EACCES;
    krb5_free_unparsed_name(context, canonical);
    if (code != 0) {
        krb5_free_principal(context, *out);
        *out = NULL;
    }
    return code;
}

static krb5_error_code new_context(pg_owner *o, krb5_context *out)
{ return krb5_init_context_profile(o->profile, KRB5_INIT_CONTEXT_SECURE, out); }

/* Transfer a construction context only after the mutex/name is complete. */
static krb5_error_code owned_name(pg_owner *o, krb5_principal principal,
                                  gss_name_t *out)
{
    krb5_context context = NULL;
    krb5_gss_name_t name = NULL;
    krb5_error_code code = new_context(o, &context);
    *out = GSS_C_NO_NAME;
    if (code == 0)
        code = kg_init_name(context, principal, NULL, NULL, NULL, 0, &name);
    if (code != 0) {
        krb5_free_context(context);
        return code;
    }
    name->hdfs_owner = o;
    name->hdfs_release_context = context;
    *out = (gss_name_t)name;
    return 0;
}

static krb5_error_code owned_credential(pg_owner *o, krb5_principal client,
                                        krb5_principal server,
                                        const struct pg_service *supplied,
                                        gss_cred_id_t *out,
                                        struct pg_status *cleanup)
{
    krb5_context context = NULL;
    krb5_gss_cred_id_t cred = NULL;
    krb5_creds material;
    krb5_error_code code;
    OM_uint32 ignored, major;
    krb5_enctype *types;
    *out = GSS_C_NO_CREDENTIAL;
    code = new_context(o, &context);
    if (code != 0)
        return code;
    cred = calloc(1, sizeof(*cred));
    if (cred == NULL) { krb5_free_context(context); return ENOMEM; }
    code = k5_mutex_init(&cred->lock);
    if (code != 0) { free(cred); krb5_free_context(context); return code; }
    cred->hdfs_owner = o;
    cred->hdfs_release_context = context;
    cred->usage = GSS_C_INITIATE;
    cred->destroy_ccache = 1;
    cred->expire = supplied->end_time;
    code = kg_init_name(context, client, NULL, NULL, NULL, 0, &cred->name);
    if (code != 0)
        goto fail;
    types = calloc(2, sizeof(*types));
    if (types == NULL) { code = ENOMEM; goto fail; }
    types[0] = ENCTYPE_AES256_CTS_HMAC_SHA384_192;
    cred->req_enctypes = types;
    code = krb5_cc_new_unique(context, "MEMORY", NULL, &cred->ccache);
    if (code != 0)
        goto fail;
    code = krb5_cc_initialize(context, cred->ccache, client);
    if (code != 0)
        goto fail;
    memset(&material, 0, sizeof(material));
    material.magic = KV5M_CREDS;
    material.client = client;
    material.server = server;
    material.keyblock.enctype = ENCTYPE_AES256_CTS_HMAC_SHA384_192;
    material.keyblock.length = 32;
    material.keyblock.contents = (unsigned char *)supplied->session_key.data;
    material.times.authtime = supplied->start_time;
    material.times.starttime = supplied->start_time;
    material.times.endtime = supplied->end_time;
    material.ticket.data = (char *)supplied->ticket.data;
    material.ticket.length = (unsigned int)supplied->ticket.len;
    code = krb5_cc_store_cred(context, cred->ccache, &material);
    if (code != 0)
        goto fail;
    *out = (gss_cred_id_t)cred;
    return 0;
fail:
    { gss_cred_id_t handle = (gss_cred_id_t)cred;
      major = krb5_gss_release_cred(&ignored, &handle);
      if (major != GSS_S_COMPLETE)
          set_status(cleanup, major, ignored); }
    return code;
}

static void remember(struct pg_status *status, OM_uint32 major, OM_uint32 minor)
{ if (status != NULL && status->major == 0 && major != GSS_S_COMPLETE)
      set_status(status, major, minor); }
static void close_connection(struct pg_connection *c, struct pg_status *status)
{
    OM_uint32 major, minor = 0;
    major = krb5_gss_delete_sec_context(&minor, &c->context, NULL);
    remember(status, major, minor);
    c->live = 0;
    c->stepped = 0;
}
static void owner_cleanup(pg_owner *o, struct pg_status *status)
{
    size_t i;
    OM_uint32 major, minor = 0;
    for (i = 0; i < PG_MAX_CHANNELS; ++i)
        close_connection(&o->channels[i], status);
    for (i = 0; i < o->service_count; ++i) {
        major = krb5_gss_release_cred(&minor, &o->services[i].credential);
        remember(status, major, minor);
        major = krb5_gss_release_name(&minor, &o->services[i].name);
        remember(status, major, minor);
    }
    krb5_free_context(o->context);
    profile_release(o->profile);
}

int pg_owner_create(const struct pg_frozen *f, pg_owner **out,
                     struct pg_status *status)
{
    pg_owner *o;
    krb5_error_code code;
    krb5_principal client = NULL, server = NULL;
    krb5_ticket *ticket = NULL;
    krb5_timestamp now;
    krb5_data encoded;
    size_t i, j;
    long profile_code;
    struct pg_status cleanup = {0, 0, 0, 0};
    int result;
    set_status(status, 0, 0);
    if (out == NULL)
        return EINVAL;
    *out = NULL;
    if (f == NULL || f->services == NULL || f->service_count == 0 ||
        f->service_count > PG_MAX_SERVICES || !valid_text(f->client))
        return EINVAL;
    for (i = 0; i < f->service_count; ++i) {
        const struct pg_service *s = &f->services[i];
        if (!valid_text(s->principal) || s->ticket.data == NULL ||
            s->ticket.len == 0 || s->ticket.len > PG_MAX_TICKET ||
            s->session_key.data == NULL || s->session_key.len != 32 ||
            s->start_time >= s->end_time)
            return EINVAL;
        for (j = 0; j < i; ++j)
            if (s->principal.len == f->services[j].principal.len &&
                memcmp(s->principal.data, f->services[j].principal.data,
                       s->principal.len) == 0)
                return EEXIST;
    }
    o = calloc(1, sizeof(*o));
    if (o == NULL)
        return ENOMEM;
    code = pthread_mutex_init(&o->lock, NULL);
    if (code != 0) { free(o); return code; }
    profile_code = hdfs_profile_create(f->relations, f->relation_count, &o->profile);
    if (profile_code != 0) { code = (krb5_error_code)profile_code; goto fail; }
    code = new_context(o, &o->context);
    if (code != 0)
        goto fail;
    encoded.data = (char *)o->identity;
    encoded.length = sizeof(o->identity);
    code = krb5_c_random_make_octets(o->context, &encoded);
    if (code != 0)
        goto fail;
    code = parse_exact(o->context, f->client, &client);
    if (code != 0)
        goto fail;
    code = krb5_timeofday(o->context, &now);
    if (code != 0)
        goto fail;
    for (i = 0; i < f->service_count; ++i) {
        const struct pg_service *s = &f->services[i];
        if (s->start_time > now || s->end_time <= now) {
            code = KRB5KRB_AP_ERR_TKT_EXPIRED;
            goto fail;
        }
        code = parse_exact(o->context, s->principal, &server);
        if (code != 0)
            goto fail;
        encoded.data = (char *)s->ticket.data;
        encoded.length = (unsigned int)s->ticket.len;
        code = krb5_decode_ticket(&encoded, &ticket);
        if (code != 0)
            goto fail;
        if (!krb5_principal_compare(o->context, server, ticket->server) ||
            ticket->enc_part.enctype != ENCTYPE_AES256_CTS_HMAC_SHA384_192) {
            code = EACCES;
            goto fail;
        }
        krb5_free_ticket(o->context, ticket);
        ticket = NULL;
        o->service_count = i + 1; /* Include partial slots in cleanup. */
        code = owned_name(o, server, &o->services[i].name);
        if (code == 0)
            code = owned_credential(o, client, server, s,
                                    &o->services[i].credential, &cleanup);
        if (code != 0)
            goto fail;
        krb5_free_principal(o->context, server);
        server = NULL;
    }
    krb5_free_principal(o->context, client);
    *out = o;
    return 0;
fail:
    krb5_free_ticket(o->context, ticket);
    krb5_free_principal(o->context, server);
    krb5_free_principal(o->context, client);
    owner_cleanup(o, &cleanup);
    (void)pthread_mutex_destroy(&o->lock);
    free(o);
    result = native_error(status, code);
    if (status != NULL) {
        status->cleanup_major = cleanup.major;
        status->cleanup_minor = cleanup.minor;
    }
    return result;
}

static struct pg_connection *find_channel(pg_owner *o, struct pg_channel h)
{
    struct pg_connection *c;
    if (memcmp(o->identity, h.owner, sizeof(h.owner)) != 0 ||
        h.slot >= PG_MAX_CHANNELS)
        return NULL;
    c = &o->channels[h.slot];
    return c->live && c->generation == h.generation ? c : NULL;
}

int pg_channel_open(pg_owner *o, uint32_t service, struct pg_channel *out)
{
    size_t i;
    int result = EMFILE;
    if (o == NULL || out == NULL)
        return EINVAL;
    memset(out, 0, sizeof(*out));
    (void)pthread_mutex_lock(&o->lock);
    if (service >= o->service_count) { result = EACCES; goto done; }
    for (i = 0; i < PG_MAX_CHANNELS; ++i) {
        struct pg_connection *c = &o->channels[i];
        if (c->live || c->generation == UINT32_MAX)
            continue;
        c->generation++;
        c->service = service;
        c->live = 1;
        memcpy(out->owner, o->identity, sizeof(out->owner));
        out->slot = (uint32_t)i;
        out->generation = c->generation;
        result = 0;
        break;
    }
done:
    (void)pthread_mutex_unlock(&o->lock);
    return result;
}

int pg_channel_first_step(pg_owner *o, struct pg_channel h, struct pg_output *out,
                          struct pg_status *status)
{
    struct pg_connection *c;
    struct pg_slot *s;
    gss_buffer_desc token = GSS_C_EMPTY_BUFFER;
    OM_uint32 major, minor = 0;
    struct pg_status cleanup = {0, 0, 0, 0};
    krb5_timestamp now;
    krb5_error_code time_code;
    int result = 0;
    set_status(status, 0, 0);
    if (out != NULL)
        out->len = 0;
    if (o == NULL || out == NULL || out->data == NULL ||
        out->capacity < PG_OUTPUT_CAPACITY)
        return EINVAL; /* Preflight before native context mutation. */
    (void)pthread_mutex_lock(&o->lock);
    c = find_channel(o, h);
    if (c == NULL) { result = EACCES; goto done; }
    if (c->stepped) { result = EALREADY; goto done; }
    s = &o->services[c->service];
    time_code = krb5_timeofday(o->context, &now);
    if (time_code != 0 || now >= ((krb5_gss_cred_id_t)s->credential)->expire) {
        set_status(status, GSS_S_FAILURE, (OM_uint32)(time_code != 0 ? time_code :
                                                     KRB5KRB_AP_ERR_TKT_EXPIRED));
        close_connection(c, &cleanup);
        if (status != NULL) {
            status->cleanup_major = cleanup.major;
            status->cleanup_minor = cleanup.minor;
        }
        result = EIO;
        goto done;
    }
    major = krb5_gss_init_sec_context(&minor, s->credential, &c->context,
              s->name, (gss_OID)gss_mech_krb5,
              GSS_C_MUTUAL_FLAG | GSS_C_REPLAY_FLAG | GSS_C_SEQUENCE_FLAG |
              GSS_C_CONF_FLAG | GSS_C_INTEG_FLAG,
              0, GSS_C_NO_CHANNEL_BINDINGS, GSS_C_NO_BUFFER, NULL,
              &token, NULL, NULL);
    set_status(status, major, minor);
    if (major != GSS_S_CONTINUE_NEEDED || token.length == 0 ||
        token.length > PG_OUTPUT_CAPACITY) {
        result = token.length > PG_OUTPUT_CAPACITY ? E2BIG : EIO;
        close_connection(c, &cleanup);
        if (status != NULL) {
            status->cleanup_major = cleanup.major;
            status->cleanup_minor = cleanup.minor;
        }
    } else {
        memcpy(out->data, token.value, token.length);
        out->len = token.length;
        c->stepped = 1;
    }
    /* MIT token allocation is internal and not a Job-funded output bound. */
    gssalloc_free(token.value);
done:
    (void)pthread_mutex_unlock(&o->lock);
    return result;
}

int pg_channel_close(pg_owner *o, struct pg_channel *h, struct pg_status *status)
{
    struct pg_connection *c;
    struct pg_status local;
    int result;
    if (status == NULL)
        status = &local;
    set_status(status, 0, 0);
    if (o == NULL || h == NULL)
        return EINVAL;
    (void)pthread_mutex_lock(&o->lock);
    c = find_channel(o, *h);
    if (c == NULL) { result = EACCES; goto done; }
    close_connection(c, status);
    memset(h, 0, sizeof(*h));
    result = status != NULL && status->major != 0 ? EIO : 0;
done:
    (void)pthread_mutex_unlock(&o->lock);
    return result;
}
int pg_owner_close(pg_owner **handle, struct pg_status *status)
{
    pg_owner *o;
    struct pg_status local;
    if (status == NULL)
        status = &local;
    set_status(status, 0, 0);
    if (handle == NULL)
        return EINVAL;
    o = *handle;
    if (o == NULL)
        return 0;
    *handle = NULL;
    /* Caller has quiesced and transferred its exclusive close lease. */
    owner_cleanup(o, status);
    (void)pthread_mutex_destroy(&o->lock);
    free(o);
    return status != NULL && status->major != 0 ? EIO : 0;
}
