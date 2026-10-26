#include "bridge.h"
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <gssapi/gssapi.h>
#include <gssapi/gssapi_ext.h>
#include <gssapi/gssapi_krb5.h>
#include <krb5.h>
#include <profile.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { ST_PROFILE = 1, ST_KEYTAB = 2, ST_INITIAL = 3, ST_SERVICE = 4,
       ST_WIRE = 5, ST_IMPORT = 6, ST_GSS = 7 };
typedef struct { const uint8_t *p; size_t n; } cursor;
struct bridge_worker {
    krb5_context context;
    krb5_ccache cache[2];
    gss_cred_id_t credential[2];
    int64_t expiry[2];
    int32_t enctype[2];
    int explicit_profile;
    int inventory_checked;
};
static const uint8_t magic[8] = {'P','S','G','S','S','0','1',0};

static int fail(bridge_error *e, int stage, int code, int64_t detail) {
    if (e) { e->stage = stage; e->code = code; e->detail = detail; }
    return code;
}
static void zap(void *data, size_t length) {
    volatile uint8_t *p = data;
    while (length--) *p++ = 0;
}
void bridge_bundle_free(uint8_t *data, size_t length) {
    if (data) { zap(data, length); free(data); }
}
static int take(cursor *c, size_t n, const uint8_t **p) {
    if (n > c->n) return 0;
    if (p) *p = c->p;
    c->p += n; c->n -= n; return 1;
}
static int u8(cursor *c, uint8_t *v) {
    const uint8_t *p; if (!take(c, 1, &p)) return 0; *v = p[0]; return 1;
}
static int u16(cursor *c, uint16_t *v) {
    const uint8_t *p; if (!take(c, 2, &p)) return 0;
    *v = (uint16_t)(((uint16_t)p[0] << 8) | p[1]); return 1;
}
static int u32(cursor *c, uint32_t *v) {
    const uint8_t *p; if (!take(c, 4, &p)) return 0;
    *v = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) |
         ((uint32_t)p[2] << 8) | p[3]; return 1;
}
static void put32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24); p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8); p[3] = (uint8_t)v;
}
static int counted32(cursor *c, size_t max, int nonempty) {
    uint32_t n; return u32(c, &n) && n <= max && (!nonempty || n) && take(c,n,NULL);
}
static int wire_principal(cursor *c) {
    uint32_t type, n;
    if (!u32(c,&type) || !u32(c,&n) || n == 0 || n > 8 ||
        !counted32(c,255,1)) return 0;
    for (uint32_t i=0; i<n; i++) if (!counted32(c,255,1)) return 0;
    return 1;
}
/* Exact official krb5_marshal_credentials v4 field shape, before unmarshal. */
static int wire_credential(const uint8_t *data, size_t length) {
    cursor c={data,length}; uint16_t enctype, type; uint32_t n; uint8_t skey;
    if (length == 0 || length > BRIDGE_MAX_CREDENTIAL || !wire_principal(&c) ||
        !wire_principal(&c) || !u16(&c,&enctype) ||
        (enctype != 19 && enctype != 20) || !counted32(&c,32,1) ||
        !take(&c,16,NULL) || !u8(&c,&skey) || skey || !take(&c,4,NULL) ||
        !u32(&c,&n) || n>8) return 0;
    for (uint32_t i=0;i<n;i++) if (!u16(&c,&type)||!counted32(&c,256,0)) return 0;
    if (!u32(&c,&n)||n>8) return 0;
    for (uint32_t i=0;i<n;i++) if (!u16(&c,&type)||!counted32(&c,4096,0)) return 0;
    if (!counted32(&c,BRIDGE_MAX_CREDENTIAL,1) || !u32(&c,&n) || n) return 0;
    return c.n == 0;
}
static int read_regular(const char *path, size_t max, int secret,
                        uint8_t **out, size_t *length) {
    *out=NULL; *length=0;
    if (!path || strlen(path)>4096 || path[0]!='/') return BRIDGE_INPUT;
    int fd=open(path,O_RDONLY|O_CLOEXEC|O_NOFOLLOW);
    if (fd<0) return BRIDGE_IO;
    struct stat st;
    if (fstat(fd,&st) || !S_ISREG(st.st_mode) || st.st_uid!=geteuid() ||
        st.st_size<=0 || (uint64_t)st.st_size>max ||
        (secret && (st.st_mode & 077))) { close(fd); return BRIDGE_INPUT; }
    size_t n=(size_t)st.st_size;
    uint8_t *data=malloc(n+1);
    if (!data) { close(fd); return BRIDGE_LIMIT; }
    size_t at=0;
    while (at<n) {
        ssize_t got=read(fd,data+at,n-at);
        if (got<0 && errno==EINTR) continue;
        if (got<=0) { close(fd); bridge_bundle_free(data,n+1); return BRIDGE_IO; }
        at+=(size_t)got;
    }
    uint8_t extra; ssize_t tail=read(fd,&extra,1); close(fd);
    if (tail!=0) { bridge_bundle_free(data,n+1); return BRIDGE_INPUT; }
    data[n]=0; *out=data; *length=n; return 0;
}
static int explicit_context(const char *path, profile_t *profile,
                             krb5_context *context, bridge_error *e) {
    uint8_t *text=NULL; size_t length=0;
    int result=read_regular(path,8192,0,&text,&length);
    if (result) return fail(e,ST_PROFILE,result,0);
    if (memchr(text,0,length)) { bridge_bundle_free(text,length+1); return fail(e,ST_PROFILE,BRIDGE_INPUT,1); }
    /* Fixture-only explicit file: reject profile include/module directives. */
    char *line=(char *)text;
    while (line && *line) {
        while (*line==' ' || *line=='\t') line++;
        if (!strncmp(line,"include",7) || !strncmp(line,"module",6)) {
            bridge_bundle_free(text,length+1); return fail(e,ST_PROFILE,BRIDGE_INPUT,2);
        }
        line=strchr(line,'\n'); if (line) line++;
    }
    bridge_bundle_free(text,length+1);
    const char *files[]={path,NULL};
    long pcode=profile_init(files,profile);
    if (pcode) return fail(e,ST_PROFILE,BRIDGE_MIT,pcode);
    krb5_error_code code=krb5_init_context_profile(*profile,KRB5_INIT_CONTEXT_SECURE,context);
    if (code) { profile_release(*profile); *profile=NULL; return fail(e,ST_PROFILE,BRIDGE_MIT,code); }
    return 0;
}
static int parse_exact(krb5_context c, const char *name, krb5_principal *out) {
    if (!name || strlen(name)==0 || strlen(name)>1024) return BRIDGE_INPUT;
    return krb5_parse_name_flags(c,name,KRB5_PRINCIPAL_PARSE_REQUIRE_REALM,out);
}
static int data16(cursor *c, krb5_data *data, size_t max) {
    uint16_t n; const uint8_t *p;
    if (!u16(c,&n) || n==0 || n>max || !take(c,n,&p)) return 0;
    *data=(krb5_data){.magic=KV5M_DATA,.length=n,.data=(char *)p}; return 1;
}
/* Bounded keytab v2 framing; all key operations remain official MIT APIs. */
static int import_keytab(krb5_context context, const char *path,
    krb5_principal wanted, krb5_keytab *out, bridge_error *e) {
    uint8_t *raw=NULL; size_t length=0; int result=read_regular(path,65536,1,&raw,&length);
    if (result) return fail(e,ST_KEYTAB,result,0);
    cursor c={raw,length}; uint16_t version; size_t entries=0, selected=0;
    krb5_error_code code=0;
    if (!u16(&c,&version) || version!=0x0502) { result=BRIDGE_INPUT; goto done; }
    char name[80];
    static _Atomic unsigned long sequence;
    unsigned long instance=atomic_fetch_add(&sequence,1)+1;
    (void)snprintf(name,sizeof(name),"MEMORY:prisena-proof-kt-%ld-%lu",(long)getpid(),instance);
    code=krb5_kt_resolve(context,name,out);
    if (code) { result=BRIDGE_MIT; goto done; }
    while (c.n) {
        uint32_t record_length;
        if (++entries>64 || !u32(&c,&record_length)) { result=BRIDGE_LIMIT; goto done; }
        if (record_length & 0x80000000u) {
            uint32_t hole=(~record_length)+1u;
            if (!take(&c,hole,NULL)) { result=BRIDGE_INPUT; goto done; }
            continue;
        }
        const uint8_t *record;
        if (!record_length || record_length>8192 || !take(&c,record_length,&record)) { result=BRIDGE_INPUT; goto done; }
        cursor r={record,record_length}; krb5_data components[8];
        krb5_principal_data principal={.magic=KV5M_PRINCIPAL,.data=components};
        krb5_keytab_entry entry={0}; uint16_t count,enctype,key_length;
        uint32_t type,timestamp,kvno32=0; uint8_t kvno8; const uint8_t *key;
        if (!u16(&r,&count)||count==0||count>8||!data16(&r,&principal.realm,255)) { result=BRIDGE_INPUT; goto done; }
        principal.length=count;
        for (uint16_t i=0;i<count;i++) if (!data16(&r,&components[i],255)) { result=BRIDGE_INPUT; goto done; }
        if (!u32(&r,&type)||!u32(&r,&timestamp)||!u8(&r,&kvno8)||
            !u16(&r,&enctype)||!u16(&r,&key_length)||key_length>64||
            !take(&r,key_length,&key)) { result=BRIDGE_INPUT; goto done; }
        if (r.n==4) { if (!u32(&r,&kvno32)) { result=BRIDGE_INPUT; goto done; } }
        if (r.n) { result=BRIDGE_INPUT; goto done; }
        principal.type=(krb5_int32)type;
        if (!krb5_principal_compare(context,&principal,wanted)) continue;
        if (!((enctype==19 && key_length==16)||(enctype==20 && key_length==32))) { result=BRIDGE_ENCTYPE; goto done; }
        if (++selected>16) { result=BRIDGE_LIMIT; goto done; }
        entry.principal=&principal; entry.timestamp=(krb5_timestamp)timestamp;
        entry.vno=kvno32 ? kvno32 : kvno8;
        entry.key=(krb5_keyblock){.magic=KV5M_KEYBLOCK,.enctype=enctype,.length=key_length,.contents=(krb5_octet *)key};
        code=krb5_kt_add_entry(context,*out,&entry);
        if (code) { result=BRIDGE_MIT; goto done; }
    }
    if (!selected) result=BRIDGE_PRINCIPAL;
done:
    bridge_bundle_free(raw,length+1);
    if (result && *out) { krb5_kt_close(context,*out); *out=NULL; }
    return result ? fail(e,ST_KEYTAB,result,code) : 0;
}
static int validate_creds(krb5_context context, const krb5_creds *creds,
    krb5_principal client, krb5_principal service, uint32_t min_life,
    bridge_error *e) {
    krb5_timestamp now;
    krb5_error_code code=krb5_timeofday(context,&now);
    if (code) return fail(e,ST_SERVICE,BRIDGE_MIT,code);
    if (!krb5_principal_compare(context,creds->client,client) ||
        !krb5_principal_compare(context,creds->server,service) ||
        creds->server->length<1 ||
        (creds->server->data[0].length==6 && !memcmp(creds->server->data[0].data,"krbtgt",6)))
        return fail(e,ST_SERVICE,BRIDGE_PRINCIPAL,0);
    if (!((creds->keyblock.enctype==19 && creds->keyblock.length==16)||
          (creds->keyblock.enctype==20 && creds->keyblock.length==32)))
        return fail(e,ST_SERVICE,BRIDGE_ENCTYPE,creds->keyblock.enctype);
    if ((int64_t)creds->times.endtime-(int64_t)now<(int64_t)min_life ||
        (creds->times.starttime && creds->times.starttime>now))
        return fail(e,ST_SERVICE,BRIDGE_EXPIRY,creds->times.endtime);
    if (creds->is_skey || creds->second_ticket.length ||
        (creds->ticket_flags & (TKT_FLG_FORWARDABLE|TKT_FLG_FORWARDED|TKT_FLG_PROXY|TKT_FLG_PROXIABLE)))
        return fail(e,ST_SERVICE,BRIDGE_INPUT,3);
    return 0;
}
static int check_cache(krb5_context context,krb5_ccache cache,
    krb5_principal client,krb5_principal service,uint32_t min_life,bridge_error *e) {
    const char *type=krb5_cc_get_type(context,cache);
    if (!type || strcmp(type,"MEMORY")) return fail(e,ST_IMPORT,BRIDGE_INPUT,4);
    krb5_cc_cursor cursor; krb5_creds observed={0};
    krb5_error_code code=krb5_cc_start_seq_get(context,cache,&cursor);
    if (code) return fail(e,ST_IMPORT,BRIDGE_MIT,code);
    int result=0; size_t count=0;
    while ((code=krb5_cc_next_cred(context,cache,&cursor,&observed))==0) {
        if (++count!=1) result=fail(e,ST_IMPORT,BRIDGE_INPUT,5);
        if (!result) result=validate_creds(context,&observed,client,service,min_life,e);
        krb5_free_cred_contents(context,&observed);
        memset(&observed,0,sizeof(observed));
        if (result) break;
    }
    krb5_error_code end=krb5_cc_end_seq_get(context,cache,&cursor);
    if (!result && (code!=KRB5_CC_END || end)) result=fail(e,ST_IMPORT,BRIDGE_MIT,end ? end : code);
    if (!result && count!=1) result=fail(e,ST_IMPORT,BRIDGE_INPUT,6);
    return result;
}

int bridge_host_acquire(const char *profile_path,const char *keytab_path,
    const char *client_name,const char *nn,const char *dn,uint32_t min_life,
    uint8_t **bundle,size_t *bundle_len,bridge_error *e) {
    if (!bundle||!bundle_len||min_life<30||min_life>240) return fail(e,ST_INITIAL,BRIDGE_INPUT,0);
    *bundle=NULL; *bundle_len=0;
    profile_t profile=NULL; krb5_context context=NULL; krb5_principal client=NULL,services[2]={NULL,NULL};
    krb5_keytab keytab=NULL; krb5_ccache tgt_cache=NULL;
    krb5_get_init_creds_opt *options=NULL; krb5_creds tgt={0},*service_creds=NULL;
    krb5_data *encoded[2]={NULL,NULL}; krb5_error_code code=0; int result=0;
    if ((result=explicit_context(profile_path,&profile,&context,e))) goto done;
    if ((code=parse_exact(context,client_name,&client)) ||
        (code=parse_exact(context,nn,&services[0])) || (code=parse_exact(context,dn,&services[1]))) { result=fail(e,ST_INITIAL,BRIDGE_PRINCIPAL,code); goto done; }
    if ((result=import_keytab(context,keytab_path,client,&keytab,e))) goto done;
    code=krb5_get_init_creds_opt_alloc(context,&options);
    if (code) { result=fail(e,ST_INITIAL,BRIDGE_MIT,code); goto done; }
    krb5_enctype enctypes[]={20,19};
    krb5_get_init_creds_opt_set_etype_list(options,enctypes,2);
    krb5_get_init_creds_opt_set_tkt_life(options,300);
    krb5_get_init_creds_opt_set_forwardable(options,0);
    krb5_get_init_creds_opt_set_proxiable(options,0);
    krb5_get_init_creds_opt_set_renew_life(options,0);
    code=krb5_get_init_creds_keytab(context,&tgt,client,keytab,0,NULL,options);
    if (code) { result=fail(e,ST_INITIAL,BRIDGE_MIT,code); goto done; }
    code=krb5_cc_new_unique(context,"MEMORY",NULL,&tgt_cache);
    if (!code) code=krb5_cc_initialize(context,tgt_cache,client);
    if (!code) code=krb5_cc_store_cred(context,tgt_cache,&tgt);
    if (code) { result=fail(e,ST_INITIAL,BRIDGE_MIT,code); goto done; }
    for (size_t i=0;i<2;i++) {
        krb5_creds request={.client=client,.server=services[i]};
        code=krb5_get_credentials(context,0,tgt_cache,&request,&service_creds);
        if (code) { result=fail(e,ST_SERVICE,BRIDGE_MIT,code); goto done; }
        if ((result=validate_creds(context,service_creds,client,services[i],min_life,e))) goto done;
        code=krb5_marshal_credentials(context,service_creds,&encoded[i]);
        krb5_free_creds(context,service_creds); service_creds=NULL;
        if (code) { result=fail(e,ST_WIRE,BRIDGE_MIT,code); goto done; }
        if (!wire_credential((const uint8_t *)encoded[i]->data,encoded[i]->length)) { result=fail(e,ST_WIRE,BRIDGE_LIMIT,0); goto done; }
    }
    *bundle_len=16u+encoded[0]->length+encoded[1]->length;
    if (*bundle_len>BRIDGE_MAX_BUNDLE) { result=fail(e,ST_WIRE,BRIDGE_LIMIT,0); goto done; }
    *bundle=malloc(*bundle_len);
    if (!*bundle) { result=fail(e,ST_WIRE,BRIDGE_LIMIT,0); goto done; }
    memcpy(*bundle,magic,8); size_t at=8;
    for (size_t i=0;i<2;i++) {
        put32(*bundle+at,encoded[i]->length); at+=4;
        memcpy(*bundle+at,encoded[i]->data,encoded[i]->length); at+=encoded[i]->length;
    }
done:
    if (result) { bridge_bundle_free(*bundle,*bundle_len); *bundle=NULL; *bundle_len=0; }
    for (size_t i=0;i<2;i++) { if (encoded[i]) { zap(encoded[i]->data,encoded[i]->length); krb5_free_data(context,encoded[i]); } if (services[i]) krb5_free_principal(context,services[i]); }
    if (service_creds) krb5_free_creds(context,service_creds);
    krb5_free_cred_contents(context,&tgt);
    if (options) krb5_get_init_creds_opt_free(context,options);
    if (tgt_cache) krb5_cc_destroy(context,tgt_cache);
    if (keytab) krb5_kt_close(context,keytab);
    if (client) krb5_free_principal(context,client);
    if (context) krb5_free_context(context);
    if (profile) profile_release(profile);
    return result;
}

void bridge_worker_free(bridge_worker *w) {
    if (!w) return;
    for (size_t i=0;i<2;i++) {
        OM_uint32 minor;
        if (w->credential[i]!=GSS_C_NO_CREDENTIAL) gss_release_cred(&minor,&w->credential[i]);
        if (w->cache[i]) krb5_cc_destroy(w->context,w->cache[i]);
    }
    if (w->context) krb5_free_context(w->context);
    zap(w,sizeof(*w)); free(w);
}
int bridge_worker_import(const char *profile_path,const uint8_t *bundle,size_t length,
    const char *client_name,const char *nn,const char *dn,uint32_t min_life,
    int diagnostic,bridge_worker **out,bridge_error *e) {
    if (!out) return fail(e,ST_IMPORT,BRIDGE_INPUT,0);
    *out=NULL;
    if (!bundle||length<16||length>BRIDGE_MAX_BUNDLE||memcmp(bundle,magic,8)||
        min_life<30||min_life>240) return fail(e,ST_WIRE,BRIDGE_INPUT,0);
    cursor wire={bundle+8,length-8}; const uint8_t *records[2]; uint32_t sizes[2];
    for (size_t i=0;i<2;i++) if (!u32(&wire,&sizes[i])||!take(&wire,sizes[i],&records[i])||
        !wire_credential(records[i],sizes[i])) return fail(e,ST_WIRE,BRIDGE_INPUT,1);
    if (wire.n) return fail(e,ST_WIRE,BRIDGE_INPUT,2);
    bridge_worker *w=calloc(1,sizeof(*w));
    if (!w) return fail(e,ST_IMPORT,BRIDGE_LIMIT,0);
    profile_t profile=NULL; krb5_principal client=NULL,services[2]={NULL,NULL};
    krb5_creds *creds=NULL; krb5_error_code code=0; int result=0;
    if ((result=explicit_context(profile_path,&profile,&w->context,e))) goto done;
    if ((code=parse_exact(w->context,client_name,&client))||
        (code=parse_exact(w->context,nn,&services[0]))||(code=parse_exact(w->context,dn,&services[1]))) { result=fail(e,ST_IMPORT,BRIDGE_PRINCIPAL,code); goto done; }
    for (size_t i=0;i<2;i++) {
        krb5_data data={.magic=KV5M_DATA,.length=sizes[i],.data=(char *)records[i]};
        code=krb5_unmarshal_credentials(w->context,&data,&creds);
        if (code) { result=fail(e,ST_IMPORT,BRIDGE_MIT,code); goto done; }
        if ((result=validate_creds(w->context,creds,client,services[i],min_life,e))) goto done;
        code=krb5_cc_new_unique(w->context,"MEMORY",NULL,&w->cache[i]);
        if (!code) code=krb5_cc_initialize(w->context,w->cache[i],client);
        if (!code) code=krb5_cc_store_cred(w->context,w->cache[i],creds);
        if (code) { result=fail(e,ST_IMPORT,BRIDGE_MIT,code); goto done; }
        w->expiry[i]=creds->times.endtime; w->enctype[i]=creds->keyblock.enctype;
        krb5_free_creds(w->context,creds); creds=NULL;
        if ((result=check_cache(w->context,w->cache[i],client,services[i],min_life,e))) goto done;
    }
    typedef krb5_error_code (*set_profile_fn)(profile_t);
    set_profile_fn set_profile=NULL;
    void *symbol=dlsym(RTLD_DEFAULT,"prisena_gss_set_profile");
    memcpy(&set_profile,&symbol,sizeof(set_profile));
    if (set_profile) {
        code=set_profile(profile);
        if (code) { result=fail(e,ST_GSS,BRIDGE_MIT,code); goto done; }
        w->explicit_profile=1;
    } else if (!diagnostic) { result=fail(e,ST_GSS,BRIDGE_GSS_PROFILE_UNPROVED,0); goto done; }
    for (size_t i=0;i<2;i++) {
        OM_uint32 minor,major=gss_krb5_import_cred(&minor,w->cache[i],NULL,NULL,&w->credential[i]);
        if (GSS_ERROR(major)) { result=fail(e,ST_GSS,BRIDGE_MIT,(int64_t)minor); goto done; }
        krb5_enctype allowed[]={20,19};
        major=gss_krb5_set_allowable_enctypes(&minor,w->credential[i],2,allowed);
        if (GSS_ERROR(major)) { result=fail(e,ST_GSS,BRIDGE_MIT,(int64_t)minor); goto done; }
        if ((result=check_cache(w->context,w->cache[i],client,services[i],min_life,e))) goto done;
    }
    w->inventory_checked=1;
    *out=w; w=NULL;
done:
    if (creds) krb5_free_creds(w ? w->context : (*out)->context,creds);
    krb5_context context=w ? w->context : (*out ? (*out)->context : NULL);
    if (client) krb5_free_principal(context,client);
    for (size_t i=0;i<2;i++) if (services[i]) krb5_free_principal(context,services[i]);
    if (profile) profile_release(profile);
    bridge_worker_free(w); return result;
}
void *bridge_worker_gss_cred(bridge_worker *w,size_t i) { return w && i<2 ? w->credential[i] : NULL; }
int64_t bridge_worker_expiry(const bridge_worker *w,size_t i) { return w && i<2 ? w->expiry[i] : 0; }
int32_t bridge_worker_enctype(const bridge_worker *w,size_t i) { return w && i<2 ? w->enctype[i] : 0; }
int bridge_worker_explicit_gss_profile(const bridge_worker *w) { return w ? w->explicit_profile : 0; }
int bridge_worker_service_only_inventory(const bridge_worker *w) { return w ? w->inventory_checked : 0; }
uintptr_t bridge_gss_init_address(void) { return (uintptr_t)gss_init_sec_context; }
int32_t bridge_gss_context_enctype(void *context,int32_t *enctype) {
    static const uint8_t bytes[]={0x2b,0x06,0x01,0x04,0x01,0x81,0xfd,0x59,0x01,0x86,0x08,0x01};
    if (!context || !enctype) return BRIDGE_INPUT;
    *enctype=0;
    gss_OID_desc oid={.length=sizeof(bytes),.elements=(void *)bytes};
    gss_buffer_set_t result=GSS_C_NO_BUFFER_SET;
    OM_uint32 minor,major=gss_inquire_sec_context_by_oid(&minor,context,&oid,&result);
    int32_t status=BRIDGE_MIT;
    if (!GSS_ERROR(major) && result && result->count==1 && result->elements[0].length==4) {
        cursor value={(const uint8_t *)result->elements[0].value,4}; uint32_t n;
        if (u32(&value,&n) && n>0 && n<=32767) { *enctype=(int32_t)n; status=0; }
    }
    if (result!=GSS_C_NO_BUFFER_SET) gss_release_buffer_set(&minor,&result);
    return status;
}
int bridge_framing_selftest(void) {
    uint8_t bad[32]={0}; cursor c={bad,sizeof(bad)}; uint32_t n;
    if (!u32(&c,&n) || n || wire_credential(bad,sizeof(bad))) return 1;
    memset(bad,0xff,sizeof(bad));
    if (wire_credential(bad,sizeof(bad))) return 2;
    uint8_t encoded[4]; put32(encoded,0x12345678); cursor d={encoded,4};
    if (!u32(&d,&n)||n!=0x12345678||d.n) return 3;
    return 0;
}
