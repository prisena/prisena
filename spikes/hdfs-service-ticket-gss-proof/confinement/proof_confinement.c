#include "proof_confinement.h"
#include <crt_externs.h>
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

extern int sandbox_init(const char *,uint64_t,char **);
extern void sandbox_free_error(char *);

static int failure(char *out,size_t capacity,const char *stage) {
    if (out && capacity) (void)snprintf(out,capacity,"%s:errno=%d",stage,errno);
    return -1;
}
int proof_validate_empty_environment(char *error,size_t capacity) {
    char **environment=*_NSGetEnviron();
    if (environment && *environment) { errno=EINVAL; return failure(error,capacity,"nonempty-environment"); }
    char cwd[PATH_MAX];
    if (!getcwd(cwd,sizeof(cwd)) || strcmp(cwd,"/")) { errno=EINVAL; return failure(error,capacity,"working-directory"); }
    return 0;
}
static int canonical_directory(const char *input,int private,char *out,size_t capacity) {
    char path[PATH_MAX]; struct stat st;
    if (!input || input[0]!='/' || !realpath(input,path) || strcmp(input,path) ||
        stat(path,&st) || !S_ISDIR(st.st_mode) || st.st_uid!=geteuid() ||
        (private && (st.st_mode & 077))) { errno=EINVAL; return -1; }
    size_t at=0;
    for (const unsigned char *p=(const unsigned char *)path;*p;p++) {
        if (*p<32 || *p==127 || at+3>=capacity) { errno=EINVAL; return -1; }
        if (*p=='\\' || *p=='"') out[at++]='\\';
        out[at++]=(char)*p;
    }
    out[at]=0; return 0;
}
int proof_render_profile(const char *worker_scope,const char *mit_prefix,
    const char *bridge_dir,char *output,size_t capacity) {
    char worker[PATH_MAX*2],mit[PATH_MAX*2],bridge[PATH_MAX*2],lib[PATH_MAX];
    if (!mit_prefix || snprintf(lib,sizeof(lib),"%s/lib",mit_prefix)>=(int)sizeof(lib) ||
        canonical_directory(worker_scope,1,worker,sizeof(worker)) ||
        canonical_directory(lib,0,mit,sizeof(mit)) ||
        canonical_directory(bridge_dir,0,bridge,sizeof(bridge))) return -1;
    int length=snprintf(output,capacity,
        "(version 1)\n"
        "(deny default)\n"
        "(import \"system.sb\")\n"
        "(allow signal (target self))\n"
        "(allow sysctl-read)\n"
        "(allow file-read* file-write* (subpath \"%s\"))\n"
        "(allow file-read* file-map-executable (subpath \"%s\"))\n"
        "(allow file-read* file-map-executable (subpath \"%s\"))\n"
        "(allow file-read* (literal \"/private/etc/hosts\"))\n"
        "(allow network-outbound (literal \"/private/var/run/mDNSResponder\"))\n"
        "(allow network-outbound (remote tcp \"localhost:19100\"))\n"
        "(allow network-outbound (remote tcp \"localhost:19966\"))\n",
        worker,mit,bridge);
    if (length<0 || (size_t)length>=capacity) { errno=ENOSPC; return -1; }
    return length;
}
int proof_enter_sandbox(const char *worker_scope,const char *mit_prefix,
    const char *bridge_dir,char *error,size_t capacity) {
    if (proof_validate_empty_environment(error,capacity)) return -1;
    char profile[PATH_MAX*6+2048];
    if (proof_render_profile(worker_scope,mit_prefix,bridge_dir,profile,sizeof(profile))<0)
        return failure(error,capacity,"profile-input");
    char *detail=NULL;
    if (sandbox_init(profile,0,&detail)) {
        if (error && capacity) (void)snprintf(error,capacity,"sandbox-init:%s",detail ? detail : "no-detail");
        if (detail) sandbox_free_error(detail);
        return -1;
    }
    return 0;
}
