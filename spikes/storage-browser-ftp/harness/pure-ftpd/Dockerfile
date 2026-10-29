# Pure-FTPd 1.0.54 built from the upstream release for the WP11a-0 harness.
# Alpine's own package is configured --with-minimal, which removes MLSD/MLST
# (observed: "500 Unknown command"), so the same release is rebuilt with its
# default feature set. The tarball is checked against the SHA-512 in Alpine's
# 3.24 APKBUILD. Explicit FTPS only: Pure-FTPd has no implicit-TLS listener.
FROM alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a AS build
RUN apk add --no-cache build-base openssl-dev libsodium-dev
WORKDIR /src
RUN wget -q https://download.pureftpd.org/pub/pure-ftpd/releases/pure-ftpd-1.0.54.tar.gz \
 && echo "f4a6d3020ff36fd0ee4c419e8b5927d27f56dbe164d49809b586a97fe6184e0b181eb465bdf509623c443ca3a9ed2fff32bea281b23511f52d55a68d33fbbb9d  pure-ftpd-1.0.54.tar.gz" | sha512sum -c - \
 && tar xzf pure-ftpd-1.0.54.tar.gz \
 && cd pure-ftpd-1.0.54 \
 && ./configure --prefix=/usr --with-tls --with-puredb >/dev/null \
 && make -j4 >/dev/null \
 && install -m 0755 src/pure-ftpd /usr/sbin/pure-ftpd

FROM alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a
RUN apk add --no-cache libssl3 libsodium \
 && adduser -D -H -h /srv/ftp -s /bin/sh -u 1000 spike
COPY --from=build /usr/sbin/pure-ftpd /usr/sbin/pure-ftpd
COPY entrypoint.sh /entrypoint.sh
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
