#!/bin/sh
set -eu
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
OUT=${1:?usage: build.sh ABSOLUTE_OWNED_OUTPUT_DIRECTORY COMPILE_COHORT_JSON}
COHORT=${2:?explicit pinned-container compile cohort required}
case "$OUT" in /*) ;; *) echo "absolute output directory required" >&2; exit 64 ;; esac
python3 "$HERE/verify_source.py"
mkdir -p "$OUT"
if [ -e "$OUT/classes" ] || [ -e "$OUT/prisena-hdfs-gss-patch.jar" ]; then
  echo "fresh output required; remove only your prior owned build or choose another directory" >&2
  exit 64
fi
mkdir "$OUT/classes"
cp "$HERE/source-inventory.json" "$OUT/source-inventory.json"
cp "$HERE/hadoop-3.5.0-gss.patch" "$OUT/source.patch"
cp -R "$HERE/src" "$OUT/checked-source"
cp "$HERE/tests/HandshakeFrameBounds.java" "$OUT/HandshakeFrameBounds.java"
CP=$(/opt/hadoop/bin/hdfs classpath --glob)
printf '%s\n' "$CP" > "$OUT/classpath.txt"
python3 "$HERE/build_inputs.py" "$OUT" "$COHORT"
/opt/java/openjdk/bin/java -version 2> "$OUT/java-version.txt"
/opt/java/openjdk/bin/javac --release 17 -encoding UTF-8 -g:source,lines -Xlint:all -Werror \
  -cp "$CP" -d "$OUT/classes" \
  "$OUT/checked-source/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslParticipant.java" \
  "$OUT/checked-source/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java"
/opt/java/openjdk/bin/jar --create --file "$OUT/prisena-hdfs-gss-patch.jar" \
  --date=2026-10-26T00:00:00Z -C "$OUT/classes" .
mkdir "$OUT/test-classes"
/opt/java/openjdk/bin/javac --release 17 -encoding UTF-8 -g:source,lines -Xlint:all -Werror \
  -cp "$OUT/classes:$CP" -d "$OUT/test-classes" "$OUT/HandshakeFrameBounds.java"
/opt/java/openjdk/bin/java -cp "$OUT/test-classes:$OUT/classes:$CP" HandshakeFrameBounds \
  > "$OUT/frame-bounds-test.txt"
python3 "$HERE/verify_source.py"
python3 "$HERE/record_build.py" "$OUT"
