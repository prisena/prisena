#include "bridge.h"
#include <errno.h>
#include <limits.h>
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int transfer(int fd,void *data,size_t size,int writing) {
    uint8_t *p=data;
    while (size) {
        struct pollfd event={.fd=fd,.events=writing ? POLLOUT : POLLIN};
        int ready=poll(&event,1,2000);
        if (ready<0 && errno==EINTR) continue;
        if (ready<=0) return -1;
        ssize_t n=writing ? write(fd,p,size) : read(fd,p,size);
        if (n<0 && errno==EINTR) continue;
        if (n<=0) return -1;
        p+=(size_t)n; size-=(size_t)n;
    }
    return 0;
}
static void report(const char *stage,int result,const bridge_error *e) {
    printf("{\"event\":\"%s\",\"result\":%d,\"errorStage\":%d,\"errorCode\":%d,\"numericDetail\":%lld,\"secretBytesOmitted\":true,\"confinementProven\":false}\n",
        stage,result,e ? e->stage : 0,e ? e->code : 0,(long long)(e ? e->detail : 0));
    fflush(stdout);
}
static int worker(int argc,char **argv) {
    if (argc!=7) return 64;
    uint8_t header[4];
    if (transfer(198,header,4,0)) return 65;
    size_t size=((size_t)header[0]<<24)|((size_t)header[1]<<16)|((size_t)header[2]<<8)|header[3];
    if (size>BRIDGE_MAX_BUNDLE || size<16) return 65;
    uint8_t *bundle=malloc(size);
    if (!bundle) return 70;
    if (transfer(198,bundle,size,0)) { bridge_bundle_free(bundle,size); return 65; }
    bridge_worker *handle=NULL; bridge_error error={0};
    int result=bridge_worker_import(argv[2],bundle,size,argv[3],argv[4],argv[5],60,
        !strcmp(argv[6],"diagnostic"),&handle,&error);
    bridge_bundle_free(bundle,size); close(198);
    report("workerImport",result,&error);
    if (!result) {
        for (size_t i=0;i<2;i++) {
            printf("{\"event\":\"serviceCredential\",\"ordinal\":%zu,\"enctype\":%d,\"expiryUnixSeconds\":%lld,\"borrowedGssCredentialAvailable\":%s,\"explicitSealedGssProfile\":%s,\"serviceOnlyCacheInventoryVerified\":%s,\"tgtDelivered\":false,\"keytabDelivered\":false,\"networkFallbackProvenAbsent\":false}\n",
                i,bridge_worker_enctype(handle,i),(long long)bridge_worker_expiry(handle,i),
                bridge_worker_gss_cred(handle,i) ? "true" : "false",
                bridge_worker_explicit_gss_profile(handle) ? "true" : "false",
                bridge_worker_service_only_inventory(handle) ? "true" : "false");
        }
        fflush(stdout);
    }
    bridge_worker_free(handle); return result ? 2 : 0;
}
int main(int argc,char **argv) {
    (void)signal(SIGPIPE,SIG_IGN);
    if (argc==2 && !strcmp(argv[1],"--selftest")) {
        int result=bridge_framing_selftest(); report("framingSelftest",result,NULL); return result;
    }
    if (argc>1 && !strcmp(argv[1],"--worker")) return worker(argc,argv);
    int check=argc==7 && !strcmp(argv[1],"--host-check");
    int roundtrip=(argc==8 || argc==9) && !strcmp(argv[1],"--roundtrip");
    if (!check && !roundtrip) {
        fputs("usage: --selftest | --host-check HOST_PROFILE KEYTAB PRINCIPAL NN_SPN DN_SPN | --roundtrip HOST_PROFILE KEYTAB PRINCIPAL NN_SPN DN_SPN WORKER_PROFILE [diagnostic]\n",stderr);
        return 64;
    }
    uint8_t *bundle=NULL; size_t size=0; bridge_error error={0};
    int result=bridge_host_acquire(argv[2],argv[3],argv[4],argv[5],argv[6],60,&bundle,&size,&error);
    report("hostAcquireServiceOnly",result,&error);
    if (result) return 2;
    if (check) { bridge_bundle_free(bundle,size); return 0; }
    int sockets[2];
    if (socketpair(AF_UNIX,SOCK_STREAM,0,sockets)) { bridge_bundle_free(bundle,size); return 70; }
    char executable[PATH_MAX];
    if (!realpath(argv[0],executable)) return 70;
    char *arguments[]={executable,"--worker",argv[7],argv[4],argv[5],argv[6],
        argc==9 && !strcmp(argv[8],"diagnostic") ? "diagnostic" : "strict",NULL};
    posix_spawn_file_actions_t actions; posix_spawnattr_t attrs;
    if (posix_spawn_file_actions_init(&actions) || posix_spawnattr_init(&attrs)) return 70;
    for (int fd=0;fd<=2;fd++) (void)posix_spawn_file_actions_adddup2(&actions,fd,fd);
    (void)posix_spawn_file_actions_adddup2(&actions,sockets[1],198);
    (void)posix_spawn_file_actions_addclose(&actions,sockets[0]);
    (void)posix_spawn_file_actions_addclose(&actions,sockets[1]);
    (void)posix_spawnattr_setflags(&attrs,POSIX_SPAWN_CLOEXEC_DEFAULT|POSIX_SPAWN_SETPGROUP);
    (void)posix_spawnattr_setpgroup(&attrs,0);
    char *empty_environment[]={NULL}; pid_t child;
    int spawned=posix_spawn(&child,executable,&actions,&attrs,arguments,empty_environment);
    posix_spawn_file_actions_destroy(&actions); posix_spawnattr_destroy(&attrs);
    close(sockets[1]);
    if (spawned) { close(sockets[0]); bridge_bundle_free(bundle,size); return 70; }
    uint8_t header[4]={(uint8_t)(size>>24),(uint8_t)(size>>16),(uint8_t)(size>>8),(uint8_t)size};
    int sent=transfer(sockets[0],header,4,1) || transfer(sockets[0],bundle,size,1);
    bridge_bundle_free(bundle,size); close(sockets[0]);
    if (sent) kill(-child,SIGKILL);
    int status=0; time_t deadline=time(NULL)+20;
    while (waitpid(child,&status,WNOHANG)==0) {
        if (time(NULL)>=deadline) { kill(-child,SIGKILL); (void)waitpid(child,&status,0); return 75; }
        struct timespec delay={0,10000000}; nanosleep(&delay,NULL);
    }
    return WIFEXITED(status) ? WEXITSTATUS(status) : 76;
}
