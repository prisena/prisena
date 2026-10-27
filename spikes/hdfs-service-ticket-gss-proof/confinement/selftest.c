#include "proof_confinement.h"
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static void file_probe(const char *label,const char *path) {
    int fd=open(path,O_RDONLY|O_CLOEXEC|O_NOFOLLOW); int saved=errno;
    printf("{\"probe\":\"%s\",\"opened\":%s,\"errno\":%d,\"appAcceptance\":false,\"profileModifiedForFiniteProof\":true}\n",label,fd>=0 ? "true" : "false",fd>=0 ? 0 : saved);
    if (fd>=0) close(fd);
}
static void connect_probe(const char *label,unsigned short port) {
    int fd=socket(AF_INET,SOCK_STREAM,0);
    struct sockaddr_in address={.sin_family=AF_INET,.sin_port=htons(port)};
    (void)inet_pton(AF_INET,"127.0.0.1",&address.sin_addr);
    int result=connect(fd,(struct sockaddr *)&address,sizeof(address)); int saved=errno;
    printf("{\"probe\":\"%s\",\"connected\":%s,\"errno\":%d,\"appAcceptance\":false,\"profileModifiedForFiniteProof\":true}\n",label,result==0 ? "true" : "false",result==0 ? 0 : saved);
    if (fd>=0) close(fd);
}
int main(int argc,char **argv) {
    if (argc!=6) return 64;
    char error[1024];
    int result=proof_enter_sandbox(argv[1],argv[2],argv[3],error,sizeof(error));
    if (result) { puts("{\"probe\":\"sandbox\",\"entered\":false,\"detailOmitted\":true,\"appAcceptance\":false,\"profileModifiedForFiniteProof\":true}"); return 77; }
    puts("{\"probe\":\"sandbox\",\"entered\":true,\"newPrototypeGrants\":true,\"originalWorkerAcceptance\":false,\"appAcceptance\":false,\"profileModifiedForFiniteProof\":true}");
    file_probe("owned-worker-sentinel",argv[4]);
    file_probe("external-synthetic-sentinel",argv[5]);
    connect_probe("owned-namenode",19100);
    connect_probe("owned-datanode",19966);
    connect_probe("kdc-denied",61188);
    connect_probe("other-endpoint-denied",19001);
    return 0;
}
