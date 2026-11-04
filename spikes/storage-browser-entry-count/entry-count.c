#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/attr.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    struct attrlist attributes = {0};
    attributes.bitmapcount = ATTR_BIT_MAP_COUNT;
    attributes.dirattr = ATTR_DIR_ENTRYCOUNT;
    struct { uint32_t length; uint32_t entries; } result = {0};
    int status = getattrlist(argv[1], &attributes, &result, sizeof(result), FSOPT_NOFOLLOW);
    int error = status == 0 ? 0 : errno;
    printf("{\"status\":%d,\"errno\":%d,\"returnedBytes\":%u,\"entries\":%u}\n",
           status, error, result.length, result.entries);
    return error == 0 ? 0 : 1;
}
