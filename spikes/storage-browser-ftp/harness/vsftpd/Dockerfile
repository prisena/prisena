# vsftpd 3.0.5 (Alpine 3.24 package) for the WP11a-0 harness. Built and run
# only by ../run.py; its ports are published on 127.0.0.1 only.
FROM alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a
RUN apk add --no-cache vsftpd=3.0.5-r3 linux-pam \
 && adduser -D -H -h /srv/ftp -s /bin/sh -u 1000 spike \
 && mkdir -p /etc/pam.d /var/run/vsftpd/empty
COPY pam-vsftpd /etc/pam.d/vsftpd
COPY explicit.conf implicit.conf plain.conf /etc/vsftpd/
COPY entrypoint.sh /entrypoint.sh
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
