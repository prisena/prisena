/* Finite non-acquiring owner over the exact controlled MIT factory. */
#include "owner.h"
#include "immutable_profile.h"
#include <prisena_kt_memory.h>
#include <errno.h>
#include <krb5.h>
#include <stdlib.h>
#include <string.h>

struct hko_owner {
    krb5_context context;
    krb5_principal client;
    krb5_keytab keytab;
    krb5_kt_cursor cursor;
    krb5_keytab_entry pending_entry;
    int entry_live, cursor_live, terminal, indeterminate;
    int32_t cleanup_error;
};
struct framed_name {
    unsigned char bytes[HKO_MAX_CANONICAL_BYTES];
    struct hko_bytes realm, components[HKO_MAX_COMPONENTS];
    size_t component_count;
};

static void clear_status(struct hko_status *status)
{
    memset(status, 0, sizeof(*status));
    status->entry = HKO_NO_ENTRY;
}
static void error_at(struct hko_status *status, enum hko_error error,
                     uint32_t entry, int32_t native)
{
    status->error = error;
    status->entry = entry;
    status->native_code = native;
}
static int bounded_span(struct hko_bytes span, size_t maximum)
{ return span.data != NULL && span.len > 0 && span.len <= maximum; }

static int utf8_text(struct hko_bytes span, int ascii_only)
{
    size_t i = 0, remaining;
    uint32_t value, minimum;
    unsigned char first;
    while (i < span.len) {
        first = span.data[i++];
        if (first < 0x80) {
            value = first;
        } else {
            if (ascii_only)
                return 0;
            if (first >= 0xc2 && first <= 0xdf) { remaining = 1; value = first & 31; minimum = 0x80; }
            else if (first >= 0xe0 && first <= 0xef) { remaining = 2; value = first & 15; minimum = 0x800; }
            else if (first >= 0xf0 && first <= 0xf4) { remaining = 3; value = first & 7; minimum = 0x10000; }
            else return 0;
            if (remaining > span.len - i)
                return 0;
            while (remaining-- != 0) {
                if ((span.data[i] & 0xc0) != 0x80)
                    return 0;
                value = (value << 6) | (span.data[i++] & 63);
            }
            if (value < minimum || value > 0x10ffff || (value >= 0xd800 && value <= 0xdfff))
                return 0;
        }
        /* Rust char::is_control's C0/C1 code-point set, including NUL. */
        if (value <= 0x1f || (value >= 0x7f && value <= 0x9f))
            return 0;
    }
    return 1;
}

/* Framing/decoded bounds only. MIT parse/unparse remains authoritative. */
static int frame_name(struct hko_bytes input, struct framed_name *out)
{
    size_t used = 0, start = 0, components = 0, quoted = 0;
    int in_realm = 0;
    unsigned char byte;
    memset(out, 0, sizeof(*out));
    for (size_t i = 0; i < input.len; ++i) {
        byte = input.data[i];
        if (byte == '\\') {
            if (++i == input.len)
                return 0;
            byte = input.data[i];
            if (byte == 'n' || byte == 't' || byte == 'b' || byte == '0')
                return 0;
        } else if (byte == '/' || byte == '@') {
            if (in_realm || used == start || components == HKO_MAX_COMPONENTS)
                return 0;
            out->components[components++] = (struct hko_bytes){ out->bytes + start, used - start };
            start = used;
            if (byte == '@')
                in_realm = 1;
            else if (components == HKO_MAX_COMPONENTS)
                return 0;
            continue;
        }
        if (used == sizeof(out->bytes) || used - start == HKO_MAX_FIELD_BYTES)
            return 0;
        out->bytes[used++] = byte;
    }
    if (!in_realm || used == start)
        return 0;
    out->realm = (struct hko_bytes){ out->bytes + start, used - start };
    out->component_count = components;
    if (!utf8_text(out->realm, 0))
        return 0;
    for (size_t i = 0; i <= components; ++i) {
        struct hko_bytes field = i == components ? out->realm : out->components[i];
        if (!utf8_text(field, 0))
            return 0;
        for (size_t j = 0; j < field.len; ++j) {
            byte = field.data[j];
            quoted += byte == '/' || byte == '@' || byte == '\\' ? 2 : 1;
        }
    }
    /* n-1 component separators and one realm separator. */
    return components != 0 && quoted + components <= HKO_MAX_CANONICAL_BYTES;
}

static enum hko_error preflight(const struct hko_input *input,
                                struct framed_name *framed, uint32_t *entry)
{
    size_t aggregate = 0;
    *entry = HKO_NO_ENTRY;
    if (input == NULL)
        return HKO_BAD_INPUT;
    if (input->original_raw_bytes < 2 || input->original_raw_bytes > HKO_MAX_RAW_BYTES ||
        input->entry_count > HKO_MAX_ENTRIES ||
        (input->entry_count != 0 && input->entries == NULL) ||
        !bounded_span(input->explicit_canonical_client, HKO_MAX_CANONICAL_BYTES) ||
        !bounded_span(input->configured_realm, HKO_MAX_FIELD_BYTES))
        return HKO_BAD_BOUNDS;
    /* Validate every descriptor before reading ANY input span contents. */
    for (size_t i = 0; i < input->entry_count; ++i) {
        const struct hko_entry_view *item = input->entries + i;
        *entry = (uint32_t)i;
        if (item->principal.component_count == 0 || item->principal.component_count > HKO_MAX_COMPONENTS ||
            !bounded_span(item->principal.realm, HKO_MAX_FIELD_BYTES) ||
            !bounded_span(item->key, HKO_MAX_KEY_BYTES))
            return HKO_BAD_BOUNDS;
        if (item->principal.realm.len > input->original_raw_bytes - aggregate)
            return HKO_BAD_BOUNDS;
        aggregate += item->principal.realm.len;
        if (item->key.len > input->original_raw_bytes - aggregate)
            return HKO_BAD_BOUNDS;
        aggregate += item->key.len;
        for (size_t j = 0; j < item->principal.component_count; ++j) {
            if (!bounded_span(item->principal.components[j], HKO_MAX_FIELD_BYTES) ||
                item->principal.components[j].len > input->original_raw_bytes - aggregate)
                return HKO_BAD_BOUNDS;
            aggregate += item->principal.components[j].len;
        }
    }
    *entry = HKO_NO_ENTRY;
    if (!utf8_text(input->configured_realm, 1) || !utf8_text(input->explicit_canonical_client, 0))
        return HKO_BAD_TEXT;
    for (size_t i = 0; i < input->entry_count; ++i) {
        const struct hko_principal_view *p = &input->entries[i].principal;
        *entry = (uint32_t)i;
        if (!utf8_text(p->realm, 0))
            return HKO_BAD_TEXT;
        for (size_t j = 0; j < p->component_count; ++j)
            if (!utf8_text(p->components[j], 0))
                return HKO_BAD_TEXT;
    }
    *entry = HKO_NO_ENTRY;
    return frame_name(input->explicit_canonical_client, framed) ? HKO_OK : HKO_BAD_CANONICAL;
}

static int same_data(const krb5_data *native, struct hko_bytes span)
{
    return native->data != NULL && native->length == span.len &&
        memcmp(native->data, span.data, span.len) == 0;
}
static int same_view(krb5_const_principal native, const struct hko_principal_view *view)
{
    if (native->data == NULL || native->length != (krb5_int32)view->component_count || !same_data(&native->realm, view->realm))
        return 0;
    for (size_t i = 0; i < view->component_count; ++i)
        if (!same_data(&native->data[i], view->components[i]))
            return 0;
    return 1;
}
static int same_framed(krb5_const_principal native, const struct framed_name *framed)
{
    if (native->data == NULL || native->length != (krb5_int32)framed->component_count || !same_data(&native->realm, framed->realm))
        return 0;
    for (size_t i = 0; i < framed->component_count; ++i)
        if (!same_data(&native->data[i], framed->components[i]))
            return 0;
    return 1;
}

static long fixed_profile(struct hko_bytes realm, profile_t *out)
{
    static const char *const keys[] = { "default_realm", "permitted_enctypes", "default_tkt_enctypes",
        "default_tgs_enctypes", "allow_weak_crypto", "allow_des3", "allow_rc4", "dns_lookup_kdc",
        "dns_lookup_realm", "dns_canonicalize_hostname", "rdns", "canonicalize" };
    static const char type20[] = "aes256-cts-hmac-sha384-192";
    struct hdfs_profile_bytes paths[12][2], values[12];
    struct hdfs_profile_relation relations[12];
    for (size_t i = 0; i < 12; ++i) {
        paths[i][0] = (struct hdfs_profile_bytes){ "libdefaults", 11 };
        paths[i][1] = (struct hdfs_profile_bytes){ keys[i], strlen(keys[i]) };
        values[i] = i == 0 ? (struct hdfs_profile_bytes){ (const char *)realm.data, realm.len } :
            (i <= 3 ? (struct hdfs_profile_bytes){ type20, sizeof(type20) - 1 } :
             (struct hdfs_profile_bytes){ "false", 5 });
        relations[i] = (struct hdfs_profile_relation){ paths[i], 2, &values[i], 1 };
    }
    return hdfs_profile_create(relations, 12, out);
}

static int retirement_error(hko_owner *owner, struct hko_status *status, int32_t code)
{
    owner->terminal = owner->indeterminate = 1;
    owner->cleanup_error = code;
    error_at(status, HKO_RETIRE_FAILED, HKO_NO_ENTRY, 0);
    status->cleanup_code = code;
    return code;
}
static int release_entry(hko_owner *owner, struct hko_status *status)
{
    krb5_error_code code;
    if (!owner->entry_live)
        return 0;
    code = krb5_free_keytab_entry_contents(owner->context, &owner->pending_entry);
    if (code != 0)
        return retirement_error(owner, status, code);
    memset(&owner->pending_entry, 0, sizeof(owner->pending_entry));
    owner->entry_live = 0;
    return 0;
}
static int end_cursor(hko_owner *owner, struct hko_status *status)
{
    krb5_error_code code;
    if (!owner->cursor_live)
        return 0;
    code = krb5_kt_end_seq_get(owner->context, owner->keytab, &owner->cursor);
    if (code != 0)
        return retirement_error(owner, status, code);
    owner->cursor_live = 0;
    owner->cursor = NULL;
    return 0;
}
int hko_owner_retire(hko_owner **inout, struct hko_status *status)
{
    hko_owner *owner;
    krb5_error_code code;
    if (status == NULL)
        return EINVAL;
    clear_status(status);
    if (inout == NULL) {
        error_at(status, HKO_BAD_INPUT, HKO_NO_ENTRY, EINVAL);
        return EINVAL;
    }
    owner = *inout;
    if (owner == NULL)
        return 0;
    owner->terminal = 1;
    if (owner->indeterminate)
        return retirement_error(owner, status, owner->cleanup_error);
    if (release_entry(owner, status) != 0 || end_cursor(owner, status) != 0)
        return owner->cleanup_error;
    if (owner->keytab != NULL) {
        code = krb5_kt_close(owner->context, owner->keytab);
        if (code != 0)
            return retirement_error(owner, status, code);
        owner->keytab = NULL;
    }
    krb5_free_principal(owner->context, owner->client);
    owner->client = NULL;
    krb5_free_context(owner->context);
    owner->context = NULL;
    free(owner);
    *inout = NULL;
    return 0;
}

static int confirmation(hko_owner *owner, const struct hko_entry_view *selected,
                         uint32_t ordinal, struct hko_bytes canonical,
                         struct hko_confirmation *out, struct hko_status *status)
{
    struct hko_confirmation result;
    char *observed = NULL;
    krb5_error_code code;
    uint32_t timestamp_bits;
    int ok = 0;
    memset(&result, 0, sizeof(result));
    if (strcmp(krb5_kt_get_type(owner->context, owner->keytab), "MEMORY") != 0) {
        error_at(status, HKO_IMPORTED_MISMATCH, ordinal, 0);
        goto done;
    }
    code = krb5_kt_start_seq_get(owner->context, owner->keytab, &owner->cursor);
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, ordinal, code); goto done; }
    owner->cursor_live = 1;
    memset(&owner->pending_entry, 0, sizeof(owner->pending_entry));
    owner->entry_live = 1;
    code = krb5_kt_next_entry(owner->context, owner->keytab, &owner->pending_entry, &owner->cursor);
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, ordinal, code); goto done; }
    memcpy(&timestamp_bits, &owner->pending_entry.timestamp, sizeof(timestamp_bits));
    if (owner->pending_entry.magic != KV5M_KEYTAB_ENTRY || owner->pending_entry.key.magic != KV5M_KEYBLOCK ||
        owner->pending_entry.principal == NULL || owner->pending_entry.principal->type != KRB5_NT_PRINCIPAL ||
        !same_view(owner->pending_entry.principal, &selected->principal) ||
        owner->pending_entry.vno != selected->effective_kvno || timestamp_bits != selected->timestamp_bits ||
        owner->pending_entry.key.enctype != ENCTYPE_AES256_CTS_HMAC_SHA384_192 ||
        owner->pending_entry.key.length != 32 || owner->pending_entry.key.contents == NULL) {
        error_at(status, HKO_IMPORTED_MISMATCH, ordinal, 0);
        goto done;
    }
    code = krb5_unparse_name(owner->context, owner->pending_entry.principal, &observed);
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, ordinal, code); goto done; }
    if (strnlen(observed, HKO_MAX_CANONICAL_BYTES + 1) != canonical.len ||
        memcmp(observed, canonical.data, canonical.len) != 0) {
        error_at(status, HKO_IMPORTED_MISMATCH, ordinal, 0);
        goto done;
    }
    memcpy(result.canonical_client, observed, canonical.len);
    result.selected_entry = ordinal;
    result.kvno = owner->pending_entry.vno;
    result.client_type = (uint32_t)owner->pending_entry.principal->type;
    result.enctype = (uint32_t)owner->pending_entry.key.enctype;
    result.key_bytes = owner->pending_entry.key.length;
    if (release_entry(owner, status) != 0)
        goto done;
    owner->entry_live = 1; /* The next call may partially materialize on ANY error. */
    code = krb5_kt_next_entry(owner->context, owner->keytab, &owner->pending_entry, &owner->cursor);
    if (code != KRB5_KT_END) {
        error_at(status, code == 0 ? HKO_IMPORTED_MISMATCH : HKO_NATIVE_FAILURE, ordinal, code);
        goto done;
    }
    if (release_entry(owner, status) != 0 || end_cursor(owner, status) != 0)
        goto done;
    *out = result;
    ok = 1;
done:
    krb5_free_unparsed_name(owner->context, observed);
    return ok;
}

enum hko_result hko_owner_create(const struct hko_input *input, hko_owner **out,
                                 struct hko_confirmation *safe, struct hko_status *status)
{
    struct framed_name framed;
    struct hko_confirmation prepared;
    struct hko_status cleanup;
    struct prisena_kt_memory_id id;
    krb5_data random_bytes;
    krb5_keytab_entry borrowed;
    hko_owner *owner = NULL;
    profile_t profile = NULL;
    char text[HKO_MAX_CANONICAL_BYTES + 1], *canonical = NULL;
    size_t selected = SIZE_MAX, keybytes, keylength;
    uint32_t bad_entry;
    enum hko_error preflight_error;
    enum hko_result result = HKO_NATIVE_ERROR;
    krb5_error_code code;
    long profile_code;
    _Static_assert(sizeof(krb5_timestamp) == sizeof(uint32_t), "timestamp bits require32-bit native type");
    if (out != NULL)
        *out = NULL;
    if (safe != NULL)
        memset(safe, 0, sizeof(*safe));
    if (status == NULL)
        return HKO_REJECTED;
    clear_status(status);
    if (out == NULL || safe == NULL) {
        error_at(status, HKO_BAD_INPUT, HKO_NO_ENTRY, EINVAL);
        return HKO_REJECTED;
    }
    preflight_error = preflight(input, &framed, &bad_entry);
    if (preflight_error != HKO_OK) {
        error_at(status, preflight_error, bad_entry, 0);
        return HKO_REJECTED;
    }
    owner = calloc(1, sizeof(*owner));
    if (owner == NULL) { error_at(status, HKO_NATIVE_FAILURE, HKO_NO_ENTRY, ENOMEM); return HKO_NATIVE_ERROR; }
    profile_code = fixed_profile(input->configured_realm, &profile);
    if (profile_code != 0) { error_at(status, HKO_NATIVE_FAILURE, HKO_NO_ENTRY, (int32_t)profile_code); goto done; }
    code = krb5_init_context_profile(profile, KRB5_INIT_CONTEXT_SECURE, &owner->context);
    profile_release(profile);
    profile = NULL;
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, HKO_NO_ENTRY, code); goto done; }
    memcpy(text, input->explicit_canonical_client.data, input->explicit_canonical_client.len);
    text[input->explicit_canonical_client.len] = '\0';
    code = krb5_parse_name_flags(owner->context, text, KRB5_PRINCIPAL_PARSE_REQUIRE_REALM, &owner->client);
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, HKO_NO_ENTRY, code); goto done; }
    result = HKO_REJECTED;
    if (!same_framed(owner->client, &framed)) { error_at(status, HKO_BAD_CANONICAL, HKO_NO_ENTRY, 0); goto done; }
    if (!same_data(&owner->client->realm, input->configured_realm)) { error_at(status, HKO_WRONG_REALM, HKO_NO_ENTRY, 0); goto done; }
    if (owner->client->type != KRB5_NT_PRINCIPAL) { error_at(status, HKO_UNSUPPORTED_CLIENT, HKO_NO_ENTRY, 0); goto done; }
    code = krb5_unparse_name(owner->context, owner->client, &canonical);
    if (code != 0) { result = HKO_NATIVE_ERROR; error_at(status, HKO_NATIVE_FAILURE, HKO_NO_ENTRY, code); goto done; }
    if (strnlen(canonical, HKO_MAX_CANONICAL_BYTES + 1) != input->explicit_canonical_client.len ||
        memcmp(canonical, input->explicit_canonical_client.data, input->explicit_canonical_client.len) != 0) {
        error_at(status, HKO_BAD_CANONICAL, HKO_NO_ENTRY, 0); goto done;
    }
    for (size_t i = 0; i < input->entry_count; ++i) {
        const struct hko_entry_view *entry = input->entries + i;
        if (!same_view(owner->client, &entry->principal) || entry->enctype_mit != ENCTYPE_AES256_CTS_HMAC_SHA384_192)
            continue;
        if (entry->key.len != 32) { error_at(status, HKO_BAD_SELECTED_KEY, (uint32_t)i, 0); goto done; }
        if (entry->effective_kvno == 0) { error_at(status, HKO_BAD_KEY_VERSION, (uint32_t)i, 0); goto done; }
        if (selected != SIZE_MAX) { error_at(status, HKO_AMBIGUOUS_KEY, (uint32_t)i, 0); goto done; }
        selected = i;
    }
    if (selected == SIZE_MAX) { error_at(status, HKO_NO_SELECTED_KEY, HKO_NO_ENTRY, 0); goto done; }
    result = HKO_NATIVE_ERROR;
    code = krb5_c_keylengths(owner->context, ENCTYPE_AES256_CTS_HMAC_SHA384_192, &keybytes, &keylength);
    if (code != 0 || keybytes != 32 || keylength != 32) { error_at(status, HKO_NATIVE_FAILURE, (uint32_t)selected, code); goto done; }
    memset(&random_bytes, 0, sizeof(random_bytes));
    random_bytes.data = (char *)id.bytes;
    random_bytes.length = sizeof(id.bytes);
    for (size_t attempt = 0; attempt < 3; ++attempt) {
        code = krb5_c_random_make_octets(owner->context, &random_bytes);
        if (code != 0)
            break;
        code = prisena_kt_memory_create_exclusive(owner->context, &id, &owner->keytab);
        if (code != EEXIST)
            break;
    }
    memset(&id, 0, sizeof(id)); /* Locator hygiene only; no complete erasure claim. */
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, (uint32_t)selected, code); goto done; }
    memset(&borrowed, 0, sizeof(borrowed));
    borrowed.magic = KV5M_KEYTAB_ENTRY;
    borrowed.principal = owner->client;
    memcpy(&borrowed.timestamp, &input->entries[selected].timestamp_bits, sizeof(borrowed.timestamp));
    borrowed.vno = input->entries[selected].effective_kvno;
    borrowed.key.magic = KV5M_KEYBLOCK;
    borrowed.key.enctype = ENCTYPE_AES256_CTS_HMAC_SHA384_192;
    borrowed.key.length = 32;
    borrowed.key.contents = (krb5_octet *)input->entries[selected].key.data;
    code = krb5_kt_add_entry(owner->context, owner->keytab, &borrowed);
    memset(&borrowed, 0, sizeof(borrowed)); /* It borrowed spans; never free its contents. */
    if (code != 0) { error_at(status, HKO_NATIVE_FAILURE, (uint32_t)selected, code); goto done; }
    if (!confirmation(owner, &input->entries[selected], (uint32_t)selected,
                       input->explicit_canonical_client, &prepared, status))
        goto done;
    krb5_free_unparsed_name(owner->context, canonical);
    canonical = NULL;
    *safe = prepared;
    *out = owner;
    owner = NULL;
    clear_status(status);
    result = HKO_READY;
done:
    krb5_free_unparsed_name(owner == NULL ? NULL : owner->context, canonical);
    profile_release(profile);
    if (owner != NULL && hko_owner_retire(&owner, &cleanup) != 0) {
        status->cleanup_code = cleanup.cleanup_code;
        *out = owner;
        memset(safe, 0, sizeof(*safe));
        result = HKO_CLEANUP_REQUIRED;
    }
    return result;
}
