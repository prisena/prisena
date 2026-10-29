# ProFTPD 1.3.9c with mod_tls (Alpine 3.24 packages) for the WP11a-0 harness.
FROM alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a
RUN apk add --no-cache proftpd=1.3.9c-r0 proftpd-mod_tls=1.3.9c-r0 \
 && adduser -D -H -h /srv/ftp -s /bin/sh -u 1000 spike \
 && mkdir -p /run/proftpd /var/log/proftpd
COPY spike.conf /etc/proftpd/spike.conf
COPY entrypoint.sh /entrypoint.sh
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
