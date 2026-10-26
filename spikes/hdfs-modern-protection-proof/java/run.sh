#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || "$1" != /* ]]; then
  echo 'usage: run.sh ABSOLUTE_OWNED_OUTPUT_DIRECTORY' >&2
  exit 64
fi
probe_output=$1
probe_source=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p -- "$probe_output/classes"
probe_classpath=$(/opt/hadoop/bin/hdfs classpath --glob)
javac -Xlint:all -Werror -encoding UTF-8 -cp "$probe_classpath" \
  -d "$probe_output/classes" "$probe_source/ProvidersProbe.java"

probe_java=(java -Xms16m -Xmx128m \
  --add-opens java.security.sasl/com.sun.security.sasl.digest=ALL-UNNAMED \
  -cp "$probe_output/classes:$probe_classpath" ProvidersProbe)
"${probe_java[@]}" providers > "$probe_output/providers.jsonl"
python3 - "$probe_output/providers.jsonl" > "$probe_output/mechanisms.txt" <<'PY'
import json, re, sys
record = json.load(open(sys.argv[1], encoding='utf-8'))
mechanisms = {'DIGEST-MD5', 'CRAM-MD5', 'NTLM', 'PLAIN', 'EXTERNAL', 'GSSAPI',
              'SCRAM-SHA-256', 'SCRAM-SHA-256-PLUS', 'SCRAM-SHA-512',
              'SCRAM-SHA-512-PLUS', 'DIGEST-SHA-256', 'DIGEST-SHA-512'}
for key in ('clientFactories', 'serverFactories'):
    for factory in record[key]:
        mechanisms.update(factory['mechanisms'])
for mechanism in sorted(mechanisms):
    if not re.fullmatch(r'[A-Za-z0-9_-]{1,64}', mechanism):
        raise ValueError('unexpected mechanism spelling')
    print(mechanism)
PY
while IFS= read -r probe_mechanism; do
  "${probe_java[@]}" handshake "$probe_mechanism" auth-conf \
    > "$probe_output/handshake-$probe_mechanism.jsonl"
done < "$probe_output/mechanisms.txt"
"${probe_java[@]}" handshake DIGEST-MD5 auth-conf 3des \
  > "$probe_output/control-digest-3des.jsonl"
"${probe_java[@]}" handshake CRAM-MD5 auth \
  > "$probe_output/control-cram-auth-only.jsonl"
for probe_mechanism in DIGEST-MD5 SCRAM-SHA-256 SCRAM-SHA-256-PLUS DIGEST-SHA-256; do
  HADOOP_SASL_MECHANISM="$probe_mechanism" "${probe_java[@]}" \
    hadoop-factory "$probe_mechanism" > "$probe_output/hadoop-factory-$probe_mechanism.jsonl"
done
sha256sum "$probe_source/ProvidersProbe.java" "$probe_output/classes/ProvidersProbe.class" \
  > "$probe_output/probe-sha256.txt"
java -version > "$probe_output/java-version.txt" 2>&1
printf '%s\n' 'Synthetic provider probes finished; no HDFS or Kerberos connection attempted.'
