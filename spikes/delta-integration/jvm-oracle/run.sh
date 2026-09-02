#!/usr/bin/env bash
set -euo pipefail

oracle_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "$(java -XshowSettings:properties -version 2>&1 | awk -F'= ' '/java.specification.version/ { print $2; exit }')" != "17" ]]; then
  echo "delta-jvm-independent-oracle requires Java 17" >&2
  exit 2
fi

case "${1:---offline}" in
  --resolve)
    exec mvn -B -ntp -f "${oracle_dir}/pom.xml" dependency:go-offline
    ;;
  --offline)
    exec mvn -o -B -ntp -f "${oracle_dir}/pom.xml" test
    ;;
  *)
    echo "usage: $0 [--resolve|--offline]" >&2
    exit 2
    ;;
esac
