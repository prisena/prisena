#!/bin/bash
set -euo pipefail
umask 077
mode="${PROOF_DN_MODE:?explicit stock-gss or patched mode required}"
case "$mode" in stock-gss|patched) ;; *) echo "invalid proof mode" >&2; exit 2 ;; esac
if [ ! -f /proof/bootstrapped ]; then
  python3 /scaffold/bootstrap.py
fi
[ "$(cat /proof/control/realm)" = PRISENA.GSS.PROOF ] || exit 2
python3 - "$mode" <<'PY'
import sys,pathlib,xml.etree.ElementTree as E
p=pathlib.Path('/proof/config/hdfs-site.xml')
t=E.parse(p); root=t.getroot()
properties={
 'prisena.proof.dn.gss.enabled':'true' if sys.argv[1]=='patched' else 'false',
 'prisena.proof.dn.gss.acceptor.principal':'dn/localhost@PRISENA.GSS.PROOF',
 'prisena.proof.dn.gss.allowed.clients':'hadoop@PRISENA.GSS.PROOF,reader@PRISENA.GSS.PROOF,denied@PRISENA.GSS.PROOF,shortreader@PRISENA.GSS.PROOF',
}
for key,value in properties.items():
    found=next((e for e in root.findall('property') if e.findtext('name')==key),None)
    if found is None:
        found=E.SubElement(root,'property'); E.SubElement(found,'name').text=key
        E.SubElement(found,'value')
    found.find('value').text=value
t.write(p,encoding='unicode',xml_declaration=True)
pathlib.Path('/proof/control/mode').write_text(sys.argv[1]+'\n')
PY
export KRB5_CONFIG=/proof/config/krb5.conf
export KRB5_KDC_PROFILE=/proof/config/kdc.conf
export HADOOP_CONF_DIR=/proof/config
export HADOOP_LOG_DIR=/proof/logs
export HADOOP_PID_DIR=/proof/pids
export HADOOP_HEAPSIZE_MAX=256
export HADOOP_OPTS="-XX:ActiveProcessorCount=1 -Djava.net.preferIPv4Stack=true -Djava.security.krb5.conf=/proof/config/krb5.conf -Djavax.security.auth.useSubjectCredsOnly=true -Dsun.security.krb5.disableReferrals=true"
unset KRB5CCNAME HADOOP_CLASSPATH HADOOP_USER_CLASSPATH_FIRST HADOOP_SASL_MECHANISM
krb5kdc -n -P /proof/pids/kdc.pid >> /proof/logs/kdc.log 2>&1 &
kdc_pid=$!
if [ ! -f /proof/namenode/current/VERSION ]; then
  runuser -u hadoop -- /opt/hadoop/bin/hdfs namenode -format -force -nonInteractive > /proof/logs/format.log 2>&1
fi
runuser -u hadoop -- /opt/hadoop/bin/hdfs namenode >> /proof/logs/namenode.log 2>&1 &
nn_pid=$!
if [ "$mode" = patched ]; then
  [ -f /proof-patch/prisena-hdfs-gss-patch.jar ] || { echo "approved patch JAR missing" >&2; exit 2; }
  runuser -u hadoop -- env HADOOP_CLASSPATH=/proof-patch/prisena-hdfs-gss-patch.jar HADOOP_USER_CLASSPATH_FIRST=true /opt/hadoop/bin/hdfs datanode >> /proof/logs/datanode.log 2>&1 &
else
  runuser -u hadoop -- env HADOOP_SASL_MECHANISM=GSSAPI /opt/hadoop/bin/hdfs datanode >> /proof/logs/datanode.log 2>&1 &
fi
dn_pid=$!
printf '%s\n' "$kdc_pid" > /proof/pids/kdc-launcher.pid
printf '%s\n' "$nn_pid" > /proof/pids/nn-launcher.pid
printf '%s\n' "$dn_pid" > /proof/pids/dn-launcher.pid
trap 'kill "$nn_pid" "$dn_pid" "$kdc_pid" 2>/dev/null || true; wait || true' TERM INT EXIT
wait -n "$kdc_pid" "$nn_pid" "$dn_pid"
