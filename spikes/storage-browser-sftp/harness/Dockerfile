# Disposable OpenSSH SFTP fixture for the storage-browser SFTP library spike.
# Index digest recorded on 2026-10-29 from `docker pull alpine:3.24`.
FROM alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a

# Exact Alpine 3.24 packages: OpenSSH 10.3p1 (sshd + the external sftp-server),
# Python only for fixture generation, probes and the hostile test server, and
# `tc` only for the WP10a slow-network (netem) cancellation scenario.
RUN apk add --no-cache \
        openssh-server=10.3_p1-r1 \
        openssh-sftp-server=10.3_p1-r1 \
        openssh-keygen=10.3_p1-r1 \
        python3=3.14.10-r1 \
        iproute2-tc=7.0.0-r0

COPY sshd_config sshd_config_weak sshd_config_rsa sshd_config_rekey entrypoint.sh rotate_host_keys.sh \
     fixtures.py probe.py evil_sftp.py /opt/harness/

ENTRYPOINT ["/bin/sh", "/opt/harness/entrypoint.sh"]
