#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 2 || "$1" != /* || "$2" != /* ]]; then
  echo 'usage: run.sh ABSOLUTE_OWNED_OUTPUT_DIRECTORY ABSOLUTE_READONLY_DEPENDENCY_DIRECTORY' >&2
  exit 64
fi
probe_output=$1
probe_deps=$2
probe_source=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p -- "$probe_output/classes"
probe_hadoop_classpath=$(/opt/hadoop/bin/hdfs classpath --glob)
probe_classpath="$probe_deps/*:$probe_hadoop_classpath"
javac -Xlint:all -Werror -encoding UTF-8 -cp "$probe_classpath" \
  -d "$probe_output/classes" "$probe_source/ElytronScramProbe.java"
probe_java=(java -Xms16m -Xmx128m -cp "$probe_output/classes:$probe_classpath" ElytronScramProbe)
for probe_handler in plain-password credential-adapter; do
  for probe_scenario in positive wrong-password wrong-authn wrong-authz; do
    "${probe_java[@]}" "$probe_handler" "$probe_scenario" auth \
      > "$probe_output/$probe_handler-$probe_scenario-auth.jsonl"
  done
  "${probe_java[@]}" "$probe_handler" positive auth-conf \
    > "$probe_output/$probe_handler-positive-auth-conf.jsonl"
done
"${probe_java[@]}" hadoop-original-grouping-only positive auth \
  > "$probe_output/hadoop-original-grouping-only-positive-auth.jsonl"
sha256sum "$probe_source/ElytronScramProbe.java" "$probe_output/classes/ElytronScramProbe.class" \
  > "$probe_output/probe-sha256.txt"
java -version > "$probe_output/java-version.txt" 2>&1
printf '%s\n' 'Synthetic Elytron SCRAM probe finished; no TLS, HDFS or Kerberos connection attempted.'
