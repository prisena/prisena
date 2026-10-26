#!/bin/bash
set -euo pipefail
probe_classpath=$(/opt/hadoop/bin/hdfs classpath --glob)
java -Xms16m -Xmx128m \
  --add-opens java.security.sasl/com.sun.security.sasl.digest=ALL-UNNAMED \
  -cp "/prior-classes:$probe_classpath" ProvidersProbe handshake NTLM auth \
  > /owned-output/control-ntlm-auth-only.jsonl
sha256sum /prior-classes/ProvidersProbe.class > /owned-output/control-class-sha256.txt
