#!/usr/bin/env python3
"""HD-8 HDFS application-acceptance fixture: in-container runtime.

Runs only inside the cached `prisena-hdfs-proof:20261026-k761` image, started by
`acceptance.py` on the macOS host. It owns one fictional realm (PRISENA.TEST),
one MIT KDC, one Hadoop 3.5.0 NameNode and one DataNode (stock for `browse`,
the controlled dual-listener derivative for `read`), all under private tmpfs.

Subcommands (the host runs all but `serve` through `docker exec`):
  serve                      container entrypoint: set up, seed, then idle until SIGTERM
  status                     non-secret service, listener and switch state (JSON)
  keytab NAME                one exportable client keytab as base64 (alice, bob or a rotated copy)
  ctl SWITCH ...             server-side configuration switches for negative cases (T-N4)
  mutate OP ...              namespace transitions for browse acceptance (B-HD8, B-HD10)
  observe OP ...             read-only observation: marks, diffs, atime/audit/RPC/DN/KDC
  selftest                   exercise every switch once inside the container

Nothing here prints key material, keytab bytes, tickets or tokens. Observation
output contains principal names, paths, counts and timestamps only.
"""
import base64
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

REALM = 'PRISENA.TEST'
ENCTYPE = 'aes256-cts-hmac-sha384-192'
LEGACY_ENCTYPE = 'aes256-cts-hmac-sha1-96'
KDC_PORT = 18088
NN_PORT = 18020
GSS_PORT = 19868
DN_XFER, DN_IPC, DN_HTTPS, DN_PROXY, NN_HTTPS = 19866, 19867, 19865, 19869, 19871
PRINCIPALS = {
    'alice': 'alice@' + REALM,
    'bob': 'bob@' + REALM,
    'nn': 'nn/fixture.test@' + REALM,
    'dn': 'dn/fixture.test@' + REALM,
    'http': 'HTTP/fixture.test@' + REALM,
}
CLIENTS = ('alice', 'bob')
ORACLE_SHA = '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
ORACLE_BYTES = 346300

INPUT = Path('/input')
STATE = Path('/state')
CONF = STATE / 'conf'
KDC_DIR = STATE / 'kdc'
KEYTABS = STATE / 'keytabs'
TLS = STATE / 'tls'
LOGS = STATE / 'logs'
RUN = STATE / 'run'
OBS = STATE / 'obs'
SEED = STATE / 'seed'
HOME = STATE / 'home'
NN_DIR = STATE / 'nn'
DN_DIR = STATE / 'dn'
CLASSES = Path('/tmp/acceptance-classes')
CONTROLLED = Path('/tmp/controlled-dn')
JAVA_HOME = Path('/opt/java/openjdk')
JAVA = str(JAVA_HOME / 'bin' / 'java')
JAVAC = str(JAVA_HOME / 'bin' / 'javac')

ROOT = '/acceptance'
ALICE_ROOT = ROOT + '/alice'
BOB_ROOT = ROOT + '/bob'
OBSERVER_DIR = '/acceptance-observer'
SENTINEL = OBSERVER_DIR + '/atime-sentinel.bin'
LARGE_COUNT = 5005
# (name, kind). The NameNode orders children by *signed* UTF-8 bytes
# (DFSUtilClient.compareBytes), so every CJK-initial name sorts before ASCII.
# With dfs.ls.limit=7 the first batch boundary falls on the CJK -> ASCII change
# and the second on `data_数据` -> `data_x`, where signed and unsigned order differ.
MIXED = (
    ('中文', 'dir'), ('仓库', 'file'), ('数据', 'file'), ('日志', 'dir'), ('统计', 'file'),
    ('表格', 'file'), ('订单', 'file'), ('Alpha', 'dir'), ('Beta', 'file'), ('Gamma-数据', 'file'),
    ('Zeta', 'file'), ('data-01', 'dir'), ('data-02', 'file'), ('data_数据', 'file'),
    ('data_x', 'file'), ('data_y', 'dir'), ('orders', 'file'), ('orders-订单', 'file'),
    ('summary', 'file'), ('zz', 'dir'), ('zz-最后', 'file'),
)
TRANSITIONS = {
    'file': ALICE_ROOT + '/transition-file',
    'recreate': ALICE_ROOT + '/transition-recreate',
    'remove': ALICE_ROOT + '/transition-remove',
}
LOCKED = ALICE_ROOT + '/locked'
SYMLINK = ALICE_ROOT + '/link-to-mixed'

WATCHED_LOGS = {
    'audit': LOGS / 'nn-audit.log',
    'rpc': LOGS / 'nn-rpc.log',
    'dn': LOGS / 'dn-xceiver.log',
    'kdc': LOGS / 'kdc.log',
}
MAX_OBSERVED_BYTES = 64 * 1024 * 1024
MAX_EXAMPLES = 20


class FixtureError(Exception):
    pass


def check(condition, code):
    if not condition:
        raise FixtureError(code)


def say(message):
    print(time.strftime('%H:%M:%S') + ' ' + message, flush=True)


def write_private(path, content, mode=0o600):
    data = content.encode('utf-8') if isinstance(content, str) else content
    with open(path, 'xb') as handle:
        handle.write(data)
    os.chmod(path, mode)


def replace_private(path, content, mode=0o600):
    temporary = Path(str(path) + '.new')
    if temporary.exists():
        temporary.unlink()
    write_private(temporary, content, mode)
    os.replace(temporary, path)


def sha256_file(path, limit=None):
    digest = hashlib.sha256()
    total = 0
    with open(path, 'rb') as handle:
        while True:
            chunk = handle.read(1 << 20)
            if not chunk:
                break
            total += len(chunk)
            check(limit is None or total <= limit, 'file-byte-bound')
            digest.update(chunk)
    return digest.hexdigest(), total


def load_json(path):
    with open(path, 'rb') as handle:
        return json.loads(handle.read().decode('utf-8'))


def save_json(path, value):
    replace_private(path, json.dumps(value, ensure_ascii=False, indent=1, sort_keys=True) + '\n')


def profile():
    return load_json(INPUT / 'profile.json')


# --------------------------------------------------------------------------- inputs

def verify_inputs():
    manifest = load_json(INPUT / 'input-manifest.json')
    seen = set()
    for parent, dirs, files in os.walk(INPUT):
        for name in dirs:
            check(not (Path(parent) / name).is_symlink(), 'input-directory-symlink')
        for name in files:
            relative = (Path(parent) / name).relative_to(INPUT).as_posix()
            if relative != 'input-manifest.json':
                seen.add(relative)
    check(seen == set(manifest), 'input-snapshot-file-set-differs')
    for relative, fact in manifest.items():
        path = INPUT / relative
        check(path.is_file() and not path.is_symlink(), 'input-regular-file')
        digest, size = sha256_file(path, 16 << 20)
        check((digest, size) == (fact['sha256'], fact['bytes']), 'input-hash-differs:' + relative)
    return len(manifest)


def verified_classpath():
    pinned = load_json(INPUT / 'hadoop-classpath.json')
    classpath = pinned['classpath']
    check(len(classpath) == len(set(classpath)) == 328, 'pinned-classpath-shape')
    for jar in classpath:
        check(jar.startswith('/opt/hadoop/share/hadoop/') and jar.endswith('.jar'), 'pinned-jar-path')
        digest, _ = sha256_file(jar, 64 << 20)
        check(digest == pinned['jarsSha256'][jar], 'pinned-jar-hash-differs')
    return classpath


def classpath():
    return load_json(INPUT / 'hadoop-classpath.json')['classpath']


# --------------------------------------------------------------------------- configuration

def krb5_conf():
    return f'''[libdefaults]
 default_realm = {REALM}
 dns_lookup_kdc = false
 dns_lookup_realm = false
 dns_canonicalize_hostname = false
 rdns = false
 canonicalize = false
 forwardable = false
 proxiable = false
 default_tkt_enctypes = {ENCTYPE}
 default_tgs_enctypes = {ENCTYPE}
 permitted_enctypes = {ENCTYPE}
 udp_preference_limit = 1
 kdc_timeout = 3000
 max_retries = 1
 default_ccache_name = FILE:{RUN}/unused-default-ccache
[realms]
 {REALM} = {{
  kdc = 127.0.0.1:{KDC_PORT}
 }}
[domain_realm]
 fixture.test = {REALM}
 .fixture.test = {REALM}
'''


def kdc_conf():
    # TCP listens on the container wildcard so the host-published port reaches it;
    # UDP stays on container loopback and is never published.
    return f'''[realms]
 {REALM} = {{
  database_name = {KDC_DIR}/principal
  key_stash_file = {KDC_DIR}/stash
  master_key_type = {ENCTYPE}
  supported_enctypes = {ENCTYPE}:normal
  kdc_listen = 127.0.0.1:{KDC_PORT}
  kdc_tcp_listen = 0.0.0.0:{KDC_PORT}
  max_life = 10h
  max_renewable_life = 0
  iprop_enable = false
 }}
[logging]
 kdc = FILE:{LOGS}/kdc.log
 admin_server = FILE:{LOGS}/kadmin.log
 default = FILE:{LOGS}/kdc.log
'''


def xml(properties):
    root = ET.Element('configuration')
    for name, value in sorted(properties.items()):
        element = ET.SubElement(root, 'property')
        ET.SubElement(element, 'name').text = name
        ET.SubElement(element, 'value').text = str(value)
    return ET.tostring(root, encoding='unicode', xml_declaration=True) + '\n'


def core_site(protection):
    rules = '\n'.join(
        [f'RULE:[2:$1/$2@$0]({re.escape(PRINCIPALS[n])})s/.*/hdfs/' for n in ('nn', 'dn', 'http')]
        + ['DEFAULT'])
    return {
        'fs.defaultFS': f'hdfs://127.0.0.1:{NN_PORT}',
        'fs.permissions.umask-mode': '022',
        'hadoop.security.authentication': 'kerberos',
        'hadoop.security.authorization': 'true',
        'hadoop.rpc.protection': protection,
        'hadoop.security.auth_to_local': rules,
        'hadoop.security.group.mapping': 'org.apache.hadoop.security.NullGroupsMapping',
        'hadoop.http.authentication.type': 'kerberos',
        'hadoop.http.authentication.kerberos.principal': PRINCIPALS['http'],
        'hadoop.http.authentication.kerberos.keytab': str(KEYTABS / 'http.keytab'),
        'hadoop.security.secret-manager.key-generator.algorithm': 'HmacSHA256',
        'hadoop.security.secret-manager.key-length': '256',
        'hadoop.http.max.threads': '32',
        'ipc.server.listen.queue.size': '32',
        'ipc.client.connect.max.retries': '3',
        'hadoop.ssl.server.conf': 'ssl-server.xml',
        'hadoop.ssl.client.conf': 'ssl-client.xml',
        'io.bytes.per.checksum': '512',
    }


def hdfs_site(ls_limit, controlled, stock_published=False):
    properties = {
        'dfs.namenode.rpc-address': f'127.0.0.1:{NN_PORT}',
        'dfs.namenode.rpc-bind-host': '0.0.0.0',
        'dfs.namenode.name.dir': f'file://{NN_DIR}',
        'dfs.namenode.edits.dir': f'file://{NN_DIR}',
        'dfs.namenode.https-address': f'127.0.0.1:{NN_HTTPS}',
        'dfs.namenode.kerberos.principal': PRINCIPALS['nn'],
        'dfs.namenode.keytab.file': str(KEYTABS / 'nn.keytab'),
        'dfs.namenode.kerberos.internal.spnego.principal': PRINCIPALS['http'],
        'dfs.web.authentication.kerberos.principal': PRINCIPALS['http'],
        'dfs.web.authentication.kerberos.keytab': str(KEYTABS / 'http.keytab'),
        'dfs.webhdfs.enabled': 'false',
        'dfs.namenode.safemode.extension': '0',
        'dfs.namenode.safemode.min.datanodes': '0',
        'dfs.namenode.audit.log.async': 'false',
        'dfs.namenode.accesstime.precision': '1',
        'dfs.ls.limit': str(ls_limit),
        'dfs.namenode.fs-limits.min-block-size': '16384',
        'dfs.blocksize': '65536',
        'dfs.replication': '1',
        'dfs.checksum.type': 'CRC32C',
        'dfs.block.access.token.enable': 'true',
        'dfs.data.transfer.protection': 'privacy',
        'dfs.encrypt.data.transfer': 'false',
        'dfs.http.policy': 'HTTPS_ONLY',
        'dfs.datanode.data.dir': f'file://{DN_DIR}',
        'dfs.datanode.data.dir.perm': '700',
        'dfs.datanode.round-robin-volume-choosing-policy.additional-available-space': '67108864',
        'dfs.datanode.kerberos.principal': PRINCIPALS['dn'],
        'dfs.datanode.keytab.file': str(KEYTABS / 'dn.keytab'),
        # Container loopback unless the read profile publishes the stock port for
        # the Reader isolation probe; the NameNode advertises 127.0.0.1 either way.
        'dfs.datanode.address': f'{"0.0.0.0" if stock_published else "127.0.0.1"}:{DN_XFER}',
        'dfs.datanode.ipc.address': f'127.0.0.1:{DN_IPC}',
        'dfs.datanode.https.address': f'127.0.0.1:{DN_HTTPS}',
        'dfs.datanode.http.internal-proxy.port': str(DN_PROXY),
        'dfs.datanode.hostname': 'fixture.test',
        'dfs.client.use.datanode.hostname': 'false',
        'dfs.datanode.max.transfer.threads': '16',
        'dfs.client.socket-timeout': '10000',
        'dfs.datanode.socket.write.timeout': '10000',
        'dfs.datanode.socket.reuse.keepalive': '5000',
        'dfs.domain.socket.path': '',
        'dfs.client.read.shortcircuit': 'false',
        'dfs.client.domain.socket.data.traffic': 'false',
    }
    if controlled:
        # The controlled dual-listener DataNode (ADR-0230): stock transfer stays on
        # container loopback and is what the NameNode advertises; the separate GSS
        # listener binds the container wildcard so the host-published port reaches it.
        properties.update({
            'dfs.datanode.prisena.gss.development.enabled': 'true',
            'dfs.datanode.prisena.gss.bind.ipv4': '0.0.0.0',
            'dfs.datanode.prisena.gss.port': str(GSS_PORT),
            'dfs.datanode.prisena.gss.principal': PRINCIPALS['dn'],
            'dfs.datanode.prisena.gss.handshake.read.timeout.ms': '10000',
        })
    return properties


LOG_LAYOUT = '%d{ISO8601} %p [%t] %c: %m%n'


def log4j(role):
    lines = [
        'log4j.rootLogger=INFO,MAIN',
        'log4j.appender.MAIN=org.apache.log4j.FileAppender',
        f'log4j.appender.MAIN.File={LOGS}/{role}.log',
        'log4j.appender.MAIN.Append=true',
        'log4j.appender.MAIN.layout=org.apache.log4j.PatternLayout',
        f'log4j.appender.MAIN.layout.ConversionPattern={LOG_LAYOUT}',
    ]
    if role == 'nn':
        lines += [
            'log4j.logger.org.apache.hadoop.hdfs.server.namenode.FSNamesystem.audit=INFO,AUDIT',
            'log4j.additivity.org.apache.hadoop.hdfs.server.namenode.FSNamesystem.audit=false',
            'log4j.appender.AUDIT=org.apache.log4j.FileAppender',
            f'log4j.appender.AUDIT.File={LOGS}/nn-audit.log',
            'log4j.appender.AUDIT.Append=true',
            'log4j.appender.AUDIT.layout=org.apache.log4j.PatternLayout',
            'log4j.appender.AUDIT.layout.ConversionPattern=%d{ISO8601} %m%n',
            # RPC method census. org.apache.hadoop.ipc.Server DEBUG names the
            # protocol method and the caller address of every call;
            # ProtobufRpcEngine2 DEBUG is the card's candidate and names the method.
            'log4j.logger.org.apache.hadoop.ipc.Server=DEBUG,RPC',
            'log4j.additivity.org.apache.hadoop.ipc.Server=false',
            'log4j.logger.org.apache.hadoop.ipc.ProtobufRpcEngine2=DEBUG,RPC',
            'log4j.additivity.org.apache.hadoop.ipc.ProtobufRpcEngine2=false',
            'log4j.appender.RPC=org.apache.log4j.FileAppender',
            f'log4j.appender.RPC.File={LOGS}/nn-rpc.log',
            'log4j.appender.RPC.Append=true',
            'log4j.appender.RPC.layout=org.apache.log4j.PatternLayout',
            f'log4j.appender.RPC.layout.ConversionPattern={LOG_LAYOUT}',
            # SASL exchange dumps carry GSS token bytes; keep them out of the file.
            'log4j.appender.RPC.filter.1=org.apache.log4j.varia.StringMatchFilter',
            'log4j.appender.RPC.filter.1.StringToMatch=sasl message',
            'log4j.appender.RPC.filter.1.AcceptOnMatch=false',
        ]
    if role == 'dn':
        # DataXceiver logs through the DataNode logger. Its DEBUG
        # "Number of active connections" lines (one when a connection starts,
        # one with the display name when it ends, the latter on a thread named
        # after the remote address) and the clienttrace op lines are the
        # DataXceiver count; every other DEBUG line is filtered out, and the
        # main DataNode log stays at INFO.
        lines += [
            'log4j.appender.MAIN.Threshold=INFO',
            'log4j.logger.org.apache.hadoop.hdfs.server.datanode.DataNode=DEBUG,XCEIVER',
            # Hadoop 3.5.0 logs READ clienttrace at DEBUG and WRITE at INFO.
            'log4j.logger.org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace=DEBUG',
            'log4j.appender.XCEIVER=org.apache.log4j.FileAppender',
            f'log4j.appender.XCEIVER.File={LOGS}/dn-xceiver.log',
            'log4j.appender.XCEIVER.Append=true',
            'log4j.appender.XCEIVER.layout=org.apache.log4j.PatternLayout',
            f'log4j.appender.XCEIVER.layout.ConversionPattern={LOG_LAYOUT}',
            'log4j.appender.XCEIVER.filter.1=org.apache.log4j.varia.StringMatchFilter',
            'log4j.appender.XCEIVER.filter.1.StringToMatch=Number of active connections',
            'log4j.appender.XCEIVER.filter.1.AcceptOnMatch=true',
            'log4j.appender.XCEIVER.filter.2=org.apache.log4j.varia.StringMatchFilter',
            'log4j.appender.XCEIVER.filter.2.StringToMatch=op: HDFS_',
            'log4j.appender.XCEIVER.filter.2.AcceptOnMatch=true',
            'log4j.appender.XCEIVER.filter.3=org.apache.log4j.varia.StringMatchFilter',
            'log4j.appender.XCEIVER.filter.3.StringToMatch=DataXceiver error processing',
            'log4j.appender.XCEIVER.filter.3.AcceptOnMatch=true',
            'log4j.appender.XCEIVER.filter.4=org.apache.log4j.varia.DenyAllFilter',
        ]
    return '\n'.join(lines) + '\n'


def ssl_files(password):
    store = str(TLS / 'fixture.p12')
    server = {
        'ssl.server.keystore.location': store, 'ssl.server.keystore.password': password,
        'ssl.server.keystore.keypassword': password, 'ssl.server.keystore.type': 'PKCS12',
        'ssl.server.truststore.location': store, 'ssl.server.truststore.password': password,
        'ssl.server.truststore.type': 'PKCS12',
    }
    client = {
        'ssl.client.truststore.location': store, 'ssl.client.truststore.password': password,
        'ssl.client.truststore.type': 'PKCS12',
    }
    return server, client


def switches():
    path = RUN / 'switches.json'
    return load_json(path) if path.exists() else {}


def save_switches(value):
    save_json(RUN / 'switches.json', value)


def write_role_conf(role, protection, ls_limit, controlled):
    directory = CONF / role
    directory.mkdir(mode=0o700, exist_ok=True)
    stock = bool(profile().get('publishStockDataNode'))
    for name, properties in (('core-site.xml', core_site(protection)),
                             ('hdfs-site.xml', hdfs_site(ls_limit, controlled and role == 'dn', stock))):
        replace_private(directory / name, xml(properties))
    password = (TLS / 'password').read_text().strip()
    server, client = ssl_files(password)
    replace_private(directory / 'ssl-server.xml', xml(server))
    replace_private(directory / 'ssl-client.xml', xml(client))


def write_all_conf(state):
    controlled = profile()['profile'] == 'read'
    write_role_conf('nn', state['nnProtection'], state['lsLimit'], controlled)
    # The DataNode and in-container tools always keep privacy: a protection
    # switch is a NameNode-side change only.
    write_role_conf('dn', 'privacy', state['lsLimit'], controlled)
    write_role_conf('client', 'privacy', state['lsLimit'], controlled)


# --------------------------------------------------------------------------- processes

def kerberos_env(ccache=None):
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LANG': 'C.UTF-8', 'LC_ALL': 'C.UTF-8',
           'HOME': str(HOME), 'KRB5_CONFIG': str(CONF / 'krb5.conf'),
           'KRB5_KDC_PROFILE': str(CONF / 'kdc.conf')}
    env['KRB5CCNAME'] = ccache or 'MEMORY:prisena-acceptance'
    return env


def java_env():
    return {'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'LC_ALL': 'C.UTF-8', 'HOME': str(HOME),
            'JAVA_HOME': str(JAVA_HOME)}


def run(args, env, timeout, stdin=None, log=None):
    """Run one bounded child; output goes to a private log, never to the host."""
    target = open(log, 'ab') if log else subprocess.DEVNULL
    try:
        result = subprocess.run(args, env=env, cwd=HOME, input=stdin, stdout=target,
                                stderr=subprocess.STDOUT, timeout=timeout)
    finally:
        if log:
            target.close()
    return result.returncode


def capture(args, env, timeout, log):
    with open(log, 'ab') as errors:
        result = subprocess.run(args, env=env, cwd=HOME, stdout=subprocess.PIPE, stderr=errors,
                                timeout=timeout)
    return result.returncode, result.stdout.decode('utf-8')


def java_args(role, main, heap, cp, extra=()):
    return [JAVA, '-Xshare:off', '-Xms32m', '-Xmx' + heap, '-XX:ActiveProcessorCount=2',
            '-XX:+ExitOnOutOfMemoryError', f'-XX:ErrorFile={LOGS}/hs_err_{role}_%p.log',
            '-Djava.net.preferIPv4Stack=true', '-Djavax.security.auth.useSubjectCredsOnly=true',
            '-Dsun.security.jgss.native=false', '-Dsun.security.krb5.disableReferrals=true',
            f'-Djava.security.krb5.conf={CONF}/krb5.conf', f'-Dhadoop.log.dir={LOGS}',
            f'-Dlog4j.configuration=file:{CONF}/log4j-{role}.properties', '-Dfile.encoding=UTF-8',
            '-Djava.io.tmpdir=/tmp', '--add-modules', 'jdk.security.auth,jdk.security.jgss',
            *extra, '-classpath', ':'.join(cp), main]


def tool(principal_name, command, *arguments, timeout=180):
    principal = PRINCIPALS[principal_name] if principal_name in PRINCIPALS else principal_name
    keytab = KEYTABS / (principal_name + '.keytab')
    cp = [str(CONF / 'client'), str(CLASSES)] + classpath()
    args = java_args('tool', 'prisena.acceptance.AcceptanceTool', '384m', cp) + [
        principal, str(keytab), command, *arguments]
    code, out = capture(args, java_env(), timeout, LOGS / 'tool.err')
    return code, out


def tool_ok(principal_name, command, *arguments, timeout=180):
    code, out = tool(principal_name, command, *arguments, timeout=timeout)
    check(code == 0, f'tool-{command}-exit-{code}')
    return out


def pid_alive(pid):
    try:
        with open(f'/proc/{pid}/stat', 'rb') as handle:
            fields = handle.read().decode('ascii', 'replace').rsplit(')', 1)[1].split()
        return fields[0] != 'Z'
    except FileNotFoundError:
        return False


def reap():
    while True:
        try:
            pid, _ = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return
        if pid == 0:
            return


def service_pid(name):
    path = RUN / (name + '.pid')
    if not path.exists():
        return None
    pid = int(path.read_text().strip())
    return pid if pid_alive(pid) else None


def start_service(name, args, env):
    check(service_pid(name) is None, 'service-already-running:' + name)
    with open(LOGS / (name + '.out'), 'ab') as out:
        process = subprocess.Popen(args, env=env, cwd=HOME, stdin=subprocess.DEVNULL, stdout=out,
                                   stderr=subprocess.STDOUT, start_new_session=True)
    replace_private(RUN / (name + '.pid'), str(process.pid) + '\n')
    return process.pid


def stop_service(name, grace=25):
    pid = service_pid(name)
    if pid is None:
        return 'absent'
    try:
        os.killpg(pid, signal.SIGTERM)
    except ProcessLookupError:
        return 'gone'
    deadline = time.monotonic() + grace
    while time.monotonic() < deadline:
        reap()
        if not pid_alive(pid):
            return 'stopped'
        time.sleep(0.2)
    try:
        os.killpg(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    for _ in range(50):
        reap()
        if not pid_alive(pid):
            return 'killed'
        time.sleep(0.1)
    raise FixtureError('service-did-not-exit:' + name)


def listeners():
    """Listening TCP sockets in the container network namespace."""
    rows = []
    for path, family in (('/proc/net/tcp', 4), ('/proc/net/tcp6', 6)):
        try:
            lines = Path(path).read_text().splitlines()[1:]
        except FileNotFoundError:
            continue
        for line in lines:
            fields = line.split()
            if fields[3] != '0A':
                continue
            address, port = fields[1].split(':')
            if family == 4:
                raw = bytes.fromhex(address)[::-1]
                host = socket.inet_ntop(socket.AF_INET, raw)
            else:
                raw = b''.join(bytes.fromhex(address[i:i + 8])[::-1] for i in range(0, 32, 8))
                host = socket.inet_ntop(socket.AF_INET6, raw)
            rows.append({'address': host, 'port': int(port, 16)})
    return sorted(rows, key=lambda r: (r['port'], r['address']))


def wait_listening(port, timeout, name):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if any(r['port'] == port for r in listeners()):
            return
        reap()
        time.sleep(0.2)
    raise FixtureError(f'{name}-listener-deadline')


def wait_closed(port, timeout, name):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not any(r['port'] == port for r in listeners()):
            return
        time.sleep(0.2)
    raise FixtureError(f'{name}-listener-still-open')


def start_kdc():
    start_service('kdc', ['/usr/sbin/krb5kdc', '-n', '-r', REALM], kerberos_env())
    wait_listening(KDC_PORT, 20, 'kdc')


def nn_classpath():
    return [str(CONF / 'nn'), str(CLASSES)] + classpath()


def start_nn():
    start_service('nn', java_args('nn', 'prisena.acceptance.AcceptanceNameNode', '768m',
                                  nn_classpath()), java_env())
    wait_listening(NN_PORT, 90, 'nn')


def dn_command():
    cp = [str(CONF / 'dn')]
    extra = []
    if profile()['profile'] == 'read':
        cp += [str(CONTROLLED / 'server' / 'dual-listener.jar'),
               str(CONTROLLED / 'server' / 'receiver-only.jar')]
        for module in ('java.security.jgss', 'jdk.security.jgss'):
            extra += ['--patch-module',
                      f'{module}={CONTROLLED}/modules/{module}-prototype.jar']
    return java_args('dn', 'org.apache.hadoop.hdfs.server.datanode.DataNode', '512m',
                     cp + classpath(), extra)


def start_dn():
    start_service('dn', dn_command(), java_env())
    wait_listening(DN_XFER, 90, 'dn')
    if profile()['profile'] == 'read':
        wait_listening(GSS_PORT, 30, 'dn-gss')


# --------------------------------------------------------------------------- kerberos

def kadmin(*arguments, stdin=None):
    code = run(['/usr/sbin/kadmin.local', '-r', REALM, '-p', 'fixture-admin@' + REALM, *arguments],
               kerberos_env(), 30, stdin=stdin, log=LOGS / 'kadmin.out')
    check(code == 0, 'kadmin-' + arguments[0])


def keytab_metadata(path):
    """Principal/kvno/enctype/key length of every keytab entry; never key bytes."""
    data = Path(path).read_bytes()
    check(len(data) >= 2 and data[:2] == b'\x05\x02', 'keytab-version')
    offset, entries = 2, []
    while offset + 4 <= len(data):
        size = int.from_bytes(data[offset:offset + 4], 'big', signed=True)
        offset += 4
        if size <= 0:
            offset += -size
            continue
        record = data[offset:offset + size]
        offset += size
        position = 0

        def take(count):
            nonlocal position
            chunk = record[position:position + count]
            check(len(chunk) == count, 'keytab-entry-bound')
            position += count
            return chunk

        components = int.from_bytes(take(2), 'big')
        realm = take(int.from_bytes(take(2), 'big')).decode('utf-8')
        names = [take(int.from_bytes(take(2), 'big')).decode('utf-8') for _ in range(components)]
        take(4)  # name type
        take(4)  # timestamp
        kvno = take(1)[0]
        enctype = int.from_bytes(take(2), 'big')
        key_length = int.from_bytes(take(2), 'big')
        take(key_length)
        if len(record) - position >= 4:
            kvno = int.from_bytes(take(4), 'big')
        entries.append({'principal': '/'.join(names) + '@' + realm, 'kvno': kvno,
                        'enctype': enctype, 'keyBytes': key_length})
    return entries


def export_keytab(name, target):
    if target.exists():
        target.unlink()
    kadmin('ktadd', '-k', str(target), '-norandkey', PRINCIPALS.get(name, name))
    os.chmod(target, 0o600)
    return keytab_metadata(target)


def principal_kvno(name):
    code, out = capture(['/usr/sbin/kadmin.local', '-r', REALM, '-p', 'fixture-admin@' + REALM,
                         'getprinc', PRINCIPALS[name]], kerberos_env(), 30, LOGS / 'kadmin.out')
    check(code == 0, 'kadmin-getprinc')
    kvnos = [int(m.group(1)) for m in re.finditer(r'Key: vno (\d+), ([\w-]+)', out)]
    enctypes = [m.group(2) for m in re.finditer(r'Key: vno (\d+), ([\w-]+)', out)]
    life = re.search(r'Maximum ticket life: (.+)', out)
    return {'kvno': max(kvnos) if kvnos else None, 'keyEnctypes': enctypes,
            'maximumTicketLife': life.group(1).strip() if life else None}


def setup_kdc():
    master = secrets.token_hex(32).encode('ascii')
    code = run(['/usr/sbin/kdb5_util', '-r', REALM, 'create', '-s'], kerberos_env(), 30,
               stdin=master + b'\n' + master + b'\n', log=LOGS / 'kadmin.out')
    del master
    check(code == 0, 'kdb5-create')
    metadata = {}
    for name, principal in PRINCIPALS.items():
        kadmin('addprinc', '-randkey', '-e', ENCTYPE + ':normal', '+requires_preauth',
               '-allow_forwardable', '-allow_proxiable', principal)
        entries = export_keytab(name, KEYTABS / (name + '.keytab'))
        check(len(entries) == 1 and entries[0]['principal'] == principal and entries[0]['kvno'] == 1
              and entries[0]['enctype'] == 20 and entries[0]['keyBytes'] == 32, 'keytab-shape-' + name)
        metadata[name] = entries[0]
    return metadata


def kdc_baseline():
    target = KDC_DIR / 'baseline.dump'
    for path in (target, Path(str(target) + '.dump_ok')):
        if path.exists():
            path.unlink()
    code = run(['/usr/sbin/kdb5_util', '-r', REALM, 'dump', str(target)], kerberos_env(), 30,
               log=LOGS / 'kadmin.out')
    check(code == 0, 'kdb5-dump')
    os.chmod(target, 0o600)


def kdc_restore():
    stop_service('kdc')
    wait_closed(KDC_PORT, 10, 'kdc')
    code = run(['/usr/sbin/kdb5_util', '-r', REALM, 'load', str(KDC_DIR / 'baseline.dump')],
               kerberos_env(), 30, log=LOGS / 'kadmin.out')
    check(code == 0, 'kdb5-load')
    start_kdc()


def make_tls():
    password = secrets.token_hex(32)
    write_private(TLS / 'password', password + '\n')
    code = run([str(JAVA_HOME / 'bin' / 'keytool'), '-genkeypair', '-alias', 'fixture',
                '-dname', 'CN=fixture.test', '-ext', 'SAN=dns:fixture.test,dns:localhost,ip:127.0.0.1',
                '-keyalg', 'RSA', '-keysize', '2048', '-validity', '7', '-storetype', 'PKCS12',
                '-keystore', str(TLS / 'fixture.p12'), '-storepass:file', str(TLS / 'password'),
                '-keypass:file', str(TLS / 'password'), '-noprompt'], java_env(), 60,
               log=LOGS / 'keytool.out')
    check(code == 0, 'keytool')
    os.chmod(TLS / 'fixture.p12', 0o600)


# --------------------------------------------------------------------------- build

def compile_helpers():
    CLASSES.mkdir(mode=0o700)
    empty = Path('/tmp/empty-sourcepath')
    empty.mkdir(mode=0o700)
    sources = [str(INPUT / 'container' / 'java' / name)
               for name in ('AcceptanceNameNode.java', 'AcceptanceTool.java')]
    code = run([JAVAC, '-J-Xmx384m', '--release', '17', '-encoding', 'UTF-8', '-g:source,lines',
                '-proc:none', '-implicit:none', '-Xlint:all', '-Werror', '-sourcepath', str(empty),
                '-classpath', ':'.join(classpath()), '-d', str(CLASSES), *sources],
               java_env(), 120, log=LOGS / 'javac.out')
    check(code == 0 and (LOGS / 'javac.out').stat().st_size == 0, 'helper-javac')
    return sorted(str(p.relative_to(CLASSES)) for p in CLASSES.rglob('*.class'))


def build_controlled():
    code = run(['/usr/bin/python3', '-I', '-B', str(INPUT / 'container' / 'controlled_dn.py'),
                '--input', str(INPUT / 'controlled-dn'), '--output', str(CONTROLLED)],
               java_env(), 600, log=LOGS / 'controlled-dn-build.out')
    result = load_json(CONTROLLED / 'build.json') if (CONTROLLED / 'build.json').exists() else None
    check(code == 0 and result and result.get('passed') is True, 'controlled-dn-build')
    return result


# --------------------------------------------------------------------------- seed

def signed_key(name):
    return [b - 256 if b > 127 else b for b in name.encode('utf-8')]


def expected_mixed_order():
    return [name for name, _ in sorted(MIXED, key=lambda item: signed_key(item[0]))]


def seed_ops():
    lines = []

    def op(*fields):
        for field in fields:
            check('\t' not in field and '\n' not in field, 'ops-field-shape')
        lines.append('\t'.join(fields))

    def login(name):
        op('login', PRINCIPALS[name], str(KEYTABS / (name + '.keytab')))

    login('nn')
    op('mkdir', ROOT, '0755')
    op('mkdir', ALICE_ROOT, '0700')
    op('chown', ALICE_ROOT, 'alice', 'alice')
    op('mkdir', BOB_ROOT, '0700')
    op('chown', BOB_ROOT, 'bob', 'bob')
    op('mkdir', OBSERVER_DIR, '0700')
    op('put', str(SEED / 'sentinel.bin'), SENTINEL, '0600')
    login('alice')
    op('put', str(INPUT / 'oracle.parquet'), ALICE_ROOT + '/oracle.parquet', '0644')
    op('put', str(INPUT / 'oracle.parquet'), ALICE_ROOT + '/oracle-copy', '0644')
    op('put', str(SEED / 'not-parquet.txt'), ALICE_ROOT + '/not-parquet.txt', '0644')
    op('mkdir', ALICE_ROOT + '/mixed', '0755')
    for name, kind in MIXED:
        if kind == 'dir':
            op('mkdir', ALICE_ROOT + '/mixed/' + name, '0755')
        else:
            op('touch', ALICE_ROOT + '/mixed/' + name, '0644')
    op('mkdir', ALICE_ROOT + '/large', '0755')
    op('bulk-touch', ALICE_ROOT + '/large', 'entry-', '5', str(LARGE_COUNT), '8')
    lines.extend(transition_ops('file-to-dir', include_login=False))
    lines.extend(transition_ops('restore-recreate', include_login=False))
    lines.extend(transition_ops('restore-remove', include_login=False))
    op('mkdir', LOCKED, '0755')
    op('touch', LOCKED + '/hidden.txt', '0644')
    op('chmod', LOCKED, '0000')
    op('symlink', ALICE_ROOT + '/mixed', SYMLINK)
    login('bob')
    op('put', str(INPUT / 'oracle.parquet'), BOB_ROOT + '/oracle.parquet', '0644')
    op('put', str(SEED / 'bob-notes.txt'), BOB_ROOT + '/notes.txt', '0644')
    op('mkdir', BOB_ROOT + '/reports', '0755')
    for month in ('2026-08', '2026-09', '2026-10'):
        op('touch', f'{BOB_ROOT}/reports/{month}.csv', '0644')
    return lines


def transition_ops(operation, include_login=True):
    lines = []
    if include_login:
        lines.append('\t'.join(('login', PRINCIPALS['alice'], str(KEYTABS / 'alice.keytab'))))

    def op(*fields):
        lines.append('\t'.join(fields))

    path = None
    if operation in ('dir-to-file', 'file-to-dir'):
        path = TRANSITIONS['file']
        op('delete', path)
        if operation == 'dir-to-file':
            op('put', str(SEED / 'transition.txt'), path, '0644')
        else:
            op('mkdir', path, '0755')
            op('touch', path + '/part-0', '0644')
            op('touch', path + '/part-1', '0644')
    elif operation in ('recreate', 'restore-recreate'):
        path = TRANSITIONS['recreate']
        op('delete', path)
        op('mkdir', path, '0755')
        op('touch', path + '/part-0', '0644')
        op('touch', path + '/part-1', '0644')
    elif operation == 'remove':
        op('delete', TRANSITIONS['remove'])
    elif operation == 'restore-remove':
        path = TRANSITIONS['remove']
        op('delete', path)
        op('mkdir', path, '0755')
        op('touch', path + '/part-0', '0644')
    else:
        raise FixtureError('unknown-transition')
    return lines


def write_seed_files():
    SEED.mkdir(mode=0o700)
    write_private(SEED / 'sentinel.bin', secrets.token_bytes(4096))
    write_private(SEED / 'not-parquet.txt',
                  'Prisena HD-8 acceptance fixture: plain text, not a Parquet file.\n'
                  '这是一个普通文本文件，不是 Parquet。\n')
    write_private(SEED / 'bob-notes.txt', 'Bob root for PRISENA.TEST acceptance only.\n')
    write_private(SEED / 'transition.txt', 'This path was a directory and is now a file.\n')


def run_ops(lines, name):
    path = RUN / (name + '.ops')
    replace_private(path, '\n'.join(lines) + '\n')
    out = tool_ok('nn', 'ops', str(path), timeout=600)
    return sum(1 for line in out.splitlines() if line.startswith('ok\t'))


def parse_rows(out, prefix):
    rows = {}
    for line in out.splitlines():
        fields = line.split('\t')
        if fields[0] != prefix:
            continue
        if len(fields) == 3 and fields[2] == 'missing':
            rows[fields[1]] = None
            continue
        path, kind, file_id, length, mtime, atime, owner, group, perm, link = fields[1:11]
        rows[path] = {'type': kind, 'fileId': int(file_id), 'length': int(length),
                      'mtime': int(mtime), 'atime': int(atime), 'owner': owner, 'group': group,
                      'perm': perm, 'link': link}
    return rows


def walk(root='/'):
    return parse_rows(tool_ok('nn', 'walk', root, timeout=600), 'walk')


def stat(paths):
    listing = RUN / 'stat.list'
    replace_private(listing, '\n'.join(paths) + '\n')
    return parse_rows(tool_ok('nn', 'stat', str(listing)), 'stat')


def batches(directory):
    result, current = [], None
    for line in tool_ok('nn', 'batches', directory).splitlines():
        fields = line.split('\t')
        if fields[0] == 'batch':
            current = {'size': int(fields[2]), 'remaining': int(fields[3]), 'names': []}
            result.append(current)
        elif fields[0] == 'entry':
            current['names'].append(fields[2])
    return result


def sha_of(path):
    fields = tool_ok('nn', 'sha256', path).strip().split('\t')
    return {'bytes': int(fields[2]), 'sha256': fields[3]}


def advertised_datanodes():
    nodes = []
    for line in tool_ok('nn', 'datanodes').splitlines():
        fields = line.split('\t')
        if fields[0] == 'datanode':
            nodes.append({'ipAddr': fields[1], 'xferPort': int(fields[2]), 'hostName': fields[3],
                          'ipcPort': int(fields[4]), 'infoSecurePort': int(fields[5])})
    return nodes


def block_locations(path):
    blocks = []
    for line in tool_ok('nn', 'locations', path).splitlines():
        fields = line.split('\t')
        if fields[0] == 'block':
            blocks.append({'offset': int(fields[1]), 'bytes': int(fields[2]),
                           'replicas': fields[3].split(',') if fields[3] else []})
    return blocks


def verify_seed(ls_limit):
    tree = walk()
    files = [p for p, r in tree.items() if r and r['type'] == 'file']
    large = [p for p in tree if p.startswith(ALICE_ROOT + '/large/')]
    mixed_listing = batches(ALICE_ROOT + '/mixed')
    mixed_names = [name for batch in mixed_listing for name in batch['names']]
    expected = expected_mixed_order()
    unsigned = sorted(expected, key=lambda n: n.encode('utf-8'))
    oracle = {path: sha_of(path) for path in (ALICE_ROOT + '/oracle.parquet',
                                              ALICE_ROOT + '/oracle-copy', BOB_ROOT + '/oracle.parquet')}
    text_sha = hashlib.sha256((SEED / 'not-parquet.txt').read_bytes()).hexdigest()
    plain = sha_of(ALICE_ROOT + '/not-parquet.txt')
    blocks = block_locations(ALICE_ROOT + '/oracle.parquet')
    nodes = advertised_datanodes()
    summary = {
        'entries': len(tree),
        'regularFiles': len(files),
        'aliceRootChildren': sorted(p.rsplit('/', 1)[1] for p in tree if p.rsplit('/', 1)[0] == ALICE_ROOT),
        'bobRootChildren': sorted(p.rsplit('/', 1)[1] for p in tree if p.rsplit('/', 1)[0] == BOB_ROOT),
        'rootOwners': {ALICE_ROOT: tree[ALICE_ROOT]['owner'] + ':' + tree[ALICE_ROOT]['perm'],
                       BOB_ROOT: tree[BOB_ROOT]['owner'] + ':' + tree[BOB_ROOT]['perm']},
        'largeDirectoryEntries': len(large),
        'mixed': {
            'lsLimit': ls_limit,
            'batchSizes': [b['size'] for b in mixed_listing],
            'remainingAfterBatch': [b['remaining'] for b in mixed_listing],
            'nameNodeOrderEqualsSignedByteOrder': mixed_names == expected,
            'unsignedByteOrderDiffers': unsigned != expected,
            'batchBoundaries': [[b['names'][-1], nxt['names'][0]]
                                for b, nxt in zip(mixed_listing, mixed_listing[1:])],
            'order': mixed_names,
        },
        'oracle': {path: dict(value, matchesOracle=value == {'bytes': ORACLE_BYTES, 'sha256': ORACLE_SHA})
                   for path, value in oracle.items()},
        'oracleBlocks': len(blocks),
        'oracleReplicaEndpoints': sorted({r for b in blocks for r in b['replicas']}),
        'notParquet': dict(plain, matchesSeed=plain['sha256'] == text_sha),
        'symlink': {SYMLINK: tree.get(SYMLINK, {}).get('link') if tree.get(SYMLINK) else None},
        'locked': {LOCKED: tree[LOCKED]['perm'] if tree.get(LOCKED) else None},
        'transitions': {k: tree[v]['type'] if tree.get(v) else None for k, v in TRANSITIONS.items()},
        'advertisedDataNodes': nodes,
    }
    checks = {
        'largeDirectoryOver5001': len(large) == LARGE_COUNT,
        'mixedSignedOrder': summary['mixed']['nameNodeOrderEqualsSignedByteOrder'],
        'mixedBatchesAtLimit': ls_limit != 7 or summary['mixed']['batchSizes'] == [7, 7, 7],
        'oracleCopiesMatch': all(v['matchesOracle'] for v in summary['oracle'].values()),
        'oracleMultiBlock': len(blocks) == 6,
        'notParquetMatches': summary['notParquet']['matchesSeed'],
        'symlinkPresent': summary['symlink'][SYMLINK] == ALICE_ROOT + '/mixed',
        'lockedMode000': summary['locked'][LOCKED] == '0000',
        'transitionsSeeded': summary['transitions'] == {'file': 'dir', 'recreate': 'dir', 'remove': 'dir'},
        'rootsOwned': summary['rootOwners'] == {ALICE_ROOT: 'alice:0700', BOB_ROOT: 'bob:0700'},
        'oneAdvertisedDataNode': len(nodes) == 1 and nodes[0]['ipAddr'] == '127.0.0.1'
                                 and nodes[0]['xferPort'] == DN_XFER,
    }
    summary['checks'] = checks
    summary['passed'] = all(checks.values())
    return summary


# --------------------------------------------------------------------------- serve

STOPPING = False


def on_term(signum, frame):
    global STOPPING
    STOPPING = True


def stop_all():
    results = {}
    for name in ('dn', 'nn', 'kdc'):
        try:
            results[name] = stop_service(name)
        except FixtureError as error:
            results[name] = str(error)
    return results


def serve():
    signal.signal(signal.SIGTERM, on_term)
    signal.signal(signal.SIGINT, on_term)
    os.umask(0o077)
    started = time.monotonic()
    timings = {}
    stage = 'inputs'

    def mark(name):
        timings[name] = round((time.monotonic() - started) * 1000)

    try:
        chosen = profile()
        check(chosen['profile'] in ('browse', 'read'), 'profile')
        for path in (CONF, KDC_DIR, KEYTABS, TLS, LOGS, RUN, OBS, HOME, NN_DIR, DN_DIR):
            path.mkdir(mode=0o700)
        say(f'profile {chosen["profile"]}; verifying input snapshot and pinned Hadoop JARs')
        inputs = verify_inputs()
        verified_classpath()
        mark('inputsAndJarsVerified')
        stage = 'configuration'
        state = {'nnProtection': 'privacy', 'lsLimit': int(chosen.get('lsLimit', 7)), 'kdc': 'running',
                 'principals': {}}
        replace_private(CONF / 'krb5.conf', krb5_conf())
        replace_private(CONF / 'kdc.conf', kdc_conf())
        for role in ('nn', 'dn', 'tool'):
            replace_private(CONF / f'log4j-{role}.properties', log4j(role))
        stage = 'helper-compile'
        say('compiling fixture helpers')
        helper_classes = compile_helpers()
        mark('helpersCompiled')
        build = None
        if chosen['profile'] == 'read':
            stage = 'controlled-dn-build'
            say('building the controlled dual-listener DataNode from spike inputs')
            build = build_controlled()
            mark('controlledDataNodeBuilt')
        stage = 'kdc'
        say('creating KDC database and principals (enctype 20 only)')
        principals = setup_kdc()
        make_tls()
        write_all_conf(state)
        save_switches(state)
        start_kdc()
        mark('kdcStarted')
        stage = 'namenode'
        say('formatting and starting the NameNode')
        code = run(java_args('nn', 'prisena.acceptance.AcceptanceNameNode', '384m', nn_classpath())
                   + ['-format', '-force', '-nonInteractive'], java_env(), 120, log=LOGS / 'nn-format.out')
        check(code == 0, 'nn-format')
        start_nn()
        mark('nameNodeStarted')
        stage = 'datanode'
        say('starting the DataNode')
        start_dn()
        tool_ok('nn', 'wait-ready', '120', timeout=180)
        mark('clusterReady')
        stage = 'seed'
        say('seeding the acceptance namespace')
        write_seed_files()
        operations = run_ops(seed_ops(), 'seed')
        mark('seeded')
        stage = 'verify-seed'
        say('verifying the seed')
        seed = verify_seed(state['lsLimit'])
        check(seed['passed'], 'seed-verification')
        mark('seedVerified')
        stage = 'baseline'
        kdc_baseline()
        mark('ready')
        ready = {
            'schema': 'prisena-hdfs-app-acceptance-ready-v1',
            'profile': chosen['profile'],
            'realm': REALM,
            'inputs': inputs,
            'helperClasses': helper_classes,
            'controlledDataNodeBuild': build,
            'principals': principals,
            'seedOperations': operations,
            'seed': seed,
            'listeners': listeners(),
            'timingsMillis': timings,
            'switches': state,
        }
        save_json(RUN / 'ready.json', ready)
        say('PRISENA_ACCEPTANCE_READY')
    except BaseException as error:  # noqa: BLE001 - every failure is recorded and kept for inspection
        failure = {'stage': stage, 'type': type(error).__name__,
                   'code': error.args[0] if isinstance(error, FixtureError) and error.args else None,
                   'timingsMillis': timings}
        try:
            save_json(RUN / 'failed.json', failure)
        except BaseException:  # noqa: BLE001
            pass
        say(f'PRISENA_ACCEPTANCE_FAILED stage={stage} type={type(error).__name__} code={failure["code"]}')
    while not STOPPING:
        reap()
        time.sleep(0.5)
    say('stopping services: ' + json.dumps(stop_all(), sort_keys=True))
    return 0


# --------------------------------------------------------------------------- status

def status():
    state = switches()
    services = {name: service_pid(name) is not None for name in ('kdc', 'nn', 'dn')}
    result = {'services': services, 'listeners': listeners(), 'switches': state,
              'ready': (RUN / 'ready.json').exists(), 'failed': (RUN / 'failed.json').exists()}
    if (RUN / 'failed.json').exists():
        result['failure'] = load_json(RUN / 'failed.json')
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


def export_keytab_base64(name):
    check(re.fullmatch(r'(alice|bob)(-kvno[0-9]{1,3})?', name) is not None, 'exportable-keytab-name')
    path = KEYTABS / (name + '.keytab')
    check(path.is_file() and not path.is_symlink(), 'keytab-missing')
    entries = keytab_metadata(path)
    check(all(e['principal'] in (PRINCIPALS['alice'], PRINCIPALS['bob']) for e in entries),
          'only-client-keytabs-exportable')
    sys.stdout.write(base64.b64encode(path.read_bytes()).decode('ascii') + '\n')


# --------------------------------------------------------------------------- switches

def with_lock(function):
    def wrapped(*arguments):
        with open(RUN / 'ctl.lock', 'a+') as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            return function(*arguments)
    return wrapped


def restart_nn(state):
    write_all_conf(state)
    stop_service('nn')
    wait_closed(NN_PORT, 30, 'nn')
    start_nn()


@with_lock
def ctl(arguments):
    check(arguments, 'ctl-switch-required')
    state = switches()
    switch, rest = arguments[0], arguments[1:]
    result = {'switch': switch}
    if switch == 'nn-protection':
        check(rest and rest[0] in ('privacy', 'integrity', 'authentication'), 'nn-protection-value')
        state['nnProtection'] = rest[0]
        restart_nn(state)
        if rest[0] == 'privacy':
            tool_ok('nn', 'wait-ready', '120', timeout=180)
        result['nnProtection'] = rest[0]
    elif switch == 'ls-limit':
        check(rest and rest[0].isdigit() and 1 <= int(rest[0]) <= 10000, 'ls-limit-value')
        state['lsLimit'] = int(rest[0])
        restart_nn(state)
        if state['nnProtection'] == 'privacy':
            tool_ok('nn', 'wait-ready', '120', timeout=180)
        result['lsLimit'] = state['lsLimit']
    elif switch == 'kdc':
        check(rest and rest[0] in ('stop', 'start', 'restart'), 'kdc-value')
        if rest[0] in ('stop', 'restart'):
            stop_service('kdc')
            wait_closed(KDC_PORT, 10, 'kdc')
            state['kdc'] = 'stopped'
        if rest[0] in ('start', 'restart'):
            start_kdc()
            state['kdc'] = 'running'
        result['kdc'] = state['kdc']
    elif switch == 'kdc-no-enctype20':
        name = rest[0] if rest else 'alice'
        check(name in CLIENTS, 'client-principal')
        # Re-key with aes256-cts-hmac-sha1-96 only: the KDC then has no enctype-20
        # key for this principal and cannot issue enctype 20 for it.
        kadmin('cpw', '-randkey', '-e', LEGACY_ENCTYPE + ':normal', PRINCIPALS[name])
        state.setdefault('principals', {})[name] = 'no-enctype20'
        result[name] = principal_kvno(name)
    elif switch == 'kvno-rotate':
        name = rest[0] if rest else 'alice'
        check(name in CLIENTS, 'client-principal')
        kadmin('cpw', '-randkey', '-e', ENCTYPE + ':normal', PRINCIPALS[name])
        info = principal_kvno(name)
        exported = KEYTABS / f'{name}-kvno{info["kvno"]}.keytab'
        result['exportedKeytab'] = exported.name
        result['keytab'] = export_keytab(name, exported)
        state.setdefault('principals', {})[name] = f'kvno-{info["kvno"]}'
        result[name] = info
    elif switch == 'ticket-lifetime':
        check(len(rest) == 2 and rest[0] in CLIENTS and rest[1].isdigit()
              and 30 <= int(rest[1]) <= 36000, 'ticket-lifetime-value')
        kadmin('modprinc', '-maxlife', f'{rest[1]} seconds', PRINCIPALS[rest[0]])
        state.setdefault('principals', {})[rest[0]] = f'maxlife-{rest[1]}s'
        result[rest[0]] = principal_kvno(rest[0])
    elif switch == 'kdc-restore':
        kdc_restore()
        state['principals'] = {}
        state['kdc'] = 'running'
        result['principals'] = {name: principal_kvno(name) for name in CLIENTS}
    else:
        raise FixtureError('unknown-switch')
    save_switches(state)
    result['switches'] = state
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


@with_lock
def mutate(arguments):
    check(arguments, 'mutation-required')
    operation, rest = arguments[0], arguments[1:]
    watched = list(TRANSITIONS.values()) + [LOCKED]
    before = stat(watched)
    if operation in ('dir-to-file', 'file-to-dir', 'recreate', 'restore-recreate', 'remove',
                     'restore-remove'):
        lines = transition_ops(operation)
    elif operation in ('chmod-000', 'chmod-restore'):
        target = rest[0] if rest else LOCKED
        check(target.startswith(ALICE_ROOT + '/') and '\t' not in target, 'chmod-target')
        mode = '0000' if operation == 'chmod-000' else '0755'
        lines = ['\t'.join(('login', PRINCIPALS['nn'], str(KEYTABS / 'nn.keytab'))),
                 '\t'.join(('chmod', target, mode))]
        watched.append(target)
    elif operation == 'reset':
        lines = (transition_ops('file-to-dir') + transition_ops('restore-recreate', False)
                 + transition_ops('restore-remove', False)
                 + ['\t'.join(('login', PRINCIPALS['nn'], str(KEYTABS / 'nn.keytab'))),
                    '\t'.join(('chmod', LOCKED, '0000'))])
    else:
        raise FixtureError('unknown-mutation')
    run_ops(lines, 'mutate')
    after = stat(watched)
    changes = {}
    for path in watched:
        old, new = before.get(path), after.get(path)
        if old != new:
            changes[path] = {
                'before': None if old is None else {k: old[k] for k in ('type', 'fileId', 'perm')},
                'after': None if new is None else {k: new[k] for k in ('type', 'fileId', 'perm')}}
    print(json.dumps({'mutation': operation, 'changes': changes}, ensure_ascii=False, sort_keys=True))


# --------------------------------------------------------------------------- observation

def ip_class(ip):
    ip = ip.lstrip('/')
    return 'internal' if ip in ('127.0.0.1', '::1', '0:0:0:0:0:0:0:1', 'localhost') else 'external'


def read_slice(path, start, end):
    if end <= start or not path.exists():
        return ''
    check(end - start <= MAX_OBSERVED_BYTES, 'observed-log-slice-bound')
    with open(path, 'rb') as handle:
        handle.seek(start)
        return handle.read(end - start).decode('utf-8', 'replace')


def bump(table, key):
    table[key] = table.get(key, 0) + 1


AUDIT_FIELD = re.compile(r'(allowed|ugi|ip|cmd|src|dst|perm|proto)=([^\t]*)')


def parse_audit(text):
    counts, sources = {}, {}
    for line in text.splitlines():
        fields = dict(AUDIT_FIELD.findall(line))
        if 'cmd' not in fields:
            continue
        principal = fields.get('ugi', '').split(' (')[0]
        key = '\t'.join((principal, fields['cmd'], ip_class(fields.get('ip', '')),
                         'allowed' if fields.get('allowed') == 'true' else 'denied'))
        bump(counts, key)
        bucket = sources.setdefault(principal, set())
        if len(bucket) < MAX_EXAMPLES:
            bucket.add(fields.get('src', ''))
    rows = [dict(zip(('principal', 'cmd', 'ip', 'outcome'), k.split('\t')), count=v)
            for k, v in sorted(counts.items())]
    return {'byPrincipalCommand': rows,
            'sourcesSample': {k: sorted(v) for k, v in sorted(sources.items())}}


RPC_CALL = re.compile(r'(?P<protocol>[A-Za-z0-9_.$]+)\.(?P<method>[A-Za-z0-9_]+) from '
                      r'(?P<ip>[0-9a-fA-F.:]+):(?P<port>\d+)')
RPC_SERVED = re.compile(r'Served: (?P<method>[A-Za-z0-9_]+)')
RPC_QOP = re.compile(r'Negotiated QoP is (?P<qop>[a-z-]+)')
RPC_AUTH = re.compile(r'authenticated client: (?P<principal>\S+)')
RPC_CONNECTION = re.compile(r'Server connection from (?P<ip>[0-9a-fA-F.:]+):(?P<port>\d+);')


def parse_rpc(text):
    calls, served, qops, authenticated, connections = {}, {}, {}, {}, {}
    for line in text.splitlines():
        match = RPC_CONNECTION.search(line)
        if match:
            bump(connections, ip_class(match.group('ip')))
            continue
        if ' Call#' in line and ' for RpcKind' in line:
            match = RPC_CALL.search(line)
            if match:
                protocol = match.group('protocol').rsplit('.', 1)[-1]
                bump(calls, '\t'.join((protocol, match.group('method'), ip_class(match.group('ip')))))
            continue
        match = RPC_SERVED.search(line)
        if match:
            bump(served, match.group('method'))
            continue
        match = RPC_QOP.search(line)
        if match:
            bump(qops, match.group('qop'))
            continue
        match = RPC_AUTH.search(line)
        if match:
            bump(authenticated, match.group('principal'))
    return {
        'callsByMethod': [dict(zip(('protocol', 'method', 'ip'), k.split('\t')), count=v)
                          for k, v in sorted(calls.items())],
        'protobufEngineServedLines': sum(served.values()),
        'acceptedConnections': connections,
        'negotiatedQop': qops,
        'authenticatedClients': authenticated,
    }


DN_TRACE = re.compile(r'src: /(?P<src>[0-9.]+):(?P<srcport>\d+), dest: /(?P<dest>[0-9.]+):(?P<destport>\d+)'
                      r'.*op: (?P<op>HDFS_[A-Z_]+)')
DN_CLIENT = re.compile(r' at /(?P<ip>[0-9.]+):(?P<port>\d+)')
DN_ERROR = re.compile(r'DataXceiver error processing \S+ operation\s+src: /(?P<src>[0-9.]+):\d+ '
                      r'dst: /[0-9.]+:(?P<port>\d+)')


def parse_dn(text):
    """DataXceiver activity: clienttrace operations, connection ends and errors.

    A clienttrace READ names the DataNode as src and the client as dest; other
    operations name the client as src, so the DataNode port tells the stock
    (19866) and the controlled GSS (19868) listener apart. A stock connection
    end carries the remote address in its DataXceiver thread name; the
    controlled GSS worker threads are named prisena-transfer-N instead.
    """
    events = {}
    for line in text.splitlines():
        trace = DN_TRACE.search(line)
        error = DN_ERROR.search(line)
        if trace:
            read = trace.group('op') == 'HDFS_READ'
            client = trace.group('dest') if read else trace.group('src')
            port = trace.group('srcport') if read else trace.group('destport')
            bump(events, '\t'.join(('clienttrace-' + trace.group('op'), ip_class(client), port)))
        elif error:
            bump(events, '\t'.join(('xceiver-error', ip_class(error.group('src')), error.group('port'))))
        elif 'Number of active connections' in line:
            if re.search(r'\S:Number of active connections', line):
                client = DN_CLIENT.search(line)
                kind = 'gss-connection-end' if '[prisena-transfer-' in line else 'connection-end'
                bump(events, '\t'.join((kind, ip_class(client.group('ip')) if client
                                         else 'unattributed', '')))
            else:
                bump(events, '\t'.join(('connection-start', 'unattributed', '')))
    return [dict(zip(('event', 'client', 'dataNodePort'), k.split('\t')), count=v)
            for k, v in sorted(events.items())]


KDC_LINE = re.compile(r'(?P<type>AS_REQ|TGS_REQ) \((?P<count>\d+) etypes \{(?P<etypes>[^}]*)\}\) '
                      r'(?P<ip>[0-9a-fA-F.:]+): (?P<status>[A-Z_]+): (?P<rest>.*)$')
KDC_NAMES = re.compile(r'(?P<client>[^\s,]+) for (?P<server>[^\s,]+)')
KDC_ISSUED = re.compile(r'etypes \{rep=(?P<rep>[^,]+), tkt=(?P<tkt>[^,]+), ses=(?P<ses>[^}]+)\}')


def parse_kdc(text):
    counts = {}
    for line in text.splitlines():
        match = KDC_LINE.search(line)
        if not match:
            continue
        names = KDC_NAMES.search(match.group('rest'))
        issued = KDC_ISSUED.search(match.group('rest'))
        key = '\t'.join((match.group('type'), match.group('status'),
                         names.group('client') if names else '?', names.group('server') if names else '?',
                         ip_class(match.group('ip')), match.group('etypes'),
                         issued.group('tkt') + '/' + issued.group('ses') if issued else ''))
        bump(counts, key)
    return [dict(zip(('request', 'status', 'client', 'server', 'ip', 'requestedEtypes', 'issuedTicketSession'),
                     k.split('\t')), count=v) for k, v in sorted(counts.items())]


def file_size(path):
    return path.stat().st_size if path.exists() else 0


def take_mark(label):
    """Log offsets around one superuser walk of the whole namespace.

    A window between two marks runs from the first mark's post-walk offsets to
    the second mark's pre-walk offsets, so the observer's own listing calls
    never appear inside it. The walk reads atime from getListing replies, which
    is the value `hdfs dfs -stat %X` prints; listing never changes atime.
    """
    check(re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]{0,63}', label) is not None, 'mark-label')
    before = {name: file_size(path) for name, path in WATCHED_LOGS.items()}
    taken = int(time.time() * 1000)
    tree = walk()
    after = {name: file_size(path) for name, path in WATCHED_LOGS.items()}
    snapshot = {'label': label, 'takenAtMillis': taken, 'offsetsBefore': before, 'offsetsAfter': after,
                'entries': {p: ({k: r[k] for k in ('type', 'fileId', 'atime', 'mtime', 'perm')} if r else None)
                            for p, r in tree.items()}}
    save_json(OBS / f'{label}.json', snapshot)
    return snapshot


def diff_marks(first, second):
    a = load_json(OBS / f'{first}.json')
    b = load_json(OBS / f'{second}.json')
    texts = {name: read_slice(WATCHED_LOGS[name], a['offsetsAfter'][name], b['offsetsBefore'][name])
             for name in WATCHED_LOGS}
    atime_changed, file_id_changed, type_changed, added, removed = [], [], [], [], []
    for path in sorted(set(a['entries']) | set(b['entries'])):
        old, new = a['entries'].get(path), b['entries'].get(path)
        if old is None and new is not None:
            added.append(path)
        elif new is None and old is not None:
            removed.append(path)
        elif old and new:
            if old['atime'] != new['atime'] and new['type'] == 'file':
                atime_changed.append(path)
            if old['fileId'] != new['fileId']:
                file_id_changed.append(path)
            if old['type'] != new['type']:
                type_changed.append(path)

    def bounded(values):
        return {'count': len(values), 'sample': values[:MAX_EXAMPLES]}

    return {
        'from': first, 'to': second,
        'windowMillis': b['takenAtMillis'] - a['takenAtMillis'],
        'audit': parse_audit(texts['audit']),
        'rpc': parse_rpc(texts['rpc']),
        'dataNode': parse_dn(texts['dn']),
        'kdc': parse_kdc(texts['kdc']),
        'namespace': {'atimeChanged': bounded(atime_changed), 'fileIdChanged': bounded(file_id_changed),
                      'typeChanged': bounded(type_changed), 'added': bounded(added),
                      'removed': bounded(removed), 'entriesWatched': len(b['entries'])},
    }


@with_lock
def observe(arguments):
    check(arguments, 'observation-required')
    operation, rest = arguments[0], arguments[1:]
    if operation == 'mark':
        snapshot = take_mark(rest[0])
        print(json.dumps({'mark': snapshot['label'], 'takenAtMillis': snapshot['takenAtMillis'],
                          'offsetsAfter': snapshot['offsetsAfter'], 'entries': len(snapshot['entries'])},
                         sort_keys=True))
    elif operation == 'diff':
        if len(rest) == 1 or rest[1] == 'now':
            take_mark('now')
            rest = [rest[0], 'now']
        print(json.dumps(diff_marks(rest[0], rest[1]), ensure_ascii=False, sort_keys=True))
    elif operation == 'atime-selftest':
        print(json.dumps(atime_selftest(), ensure_ascii=False, sort_keys=True))
    elif operation == 'dn-selftest':
        print(json.dumps(dn_selftest(), ensure_ascii=False, sort_keys=True))
    elif operation == 'probe':
        print(json.dumps(probe_calibration(), ensure_ascii=False, sort_keys=True))
    else:
        raise FixtureError('unknown-observation')


def atime_selftest():
    """Proves the atime detector works: metadata reads keep atime, one open changes it."""
    parent = OBSERVER_DIR
    take_mark('atime-selftest-0')
    tool_ok('nn', 'stat', write_list([SENTINEL]))
    tool_ok('nn', 'batches', parent)
    take_mark('atime-selftest-1')
    time.sleep(0.05)
    tool_ok('nn', 'open', SENTINEL)
    take_mark('atime-selftest-2')
    metadata_only = diff_marks('atime-selftest-0', 'atime-selftest-1')
    with_open = diff_marks('atime-selftest-1', 'atime-selftest-2')
    opens = [r for r in with_open['audit']['byPrincipalCommand'] if r['cmd'] == 'open']
    reads = [r for r in metadata_only['audit']['byPrincipalCommand'] if r['cmd'] == 'open']
    return {
        'sentinel': SENTINEL,
        'metadataReadsChangedAtime': metadata_only['namespace']['atimeChanged']['count'],
        'openChangedAtime': with_open['namespace']['atimeChanged'],
        'auditOpenAfterMetadataReads': reads,
        'auditOpenAfterOpen': opens,
        'passed': (metadata_only['namespace']['atimeChanged']['count'] == 0
                   and SENTINEL in with_open['namespace']['atimeChanged']['sample']
                   and not reads and sum(r['count'] for r in opens) == 1),
    }


def dn_selftest():
    """Proves the DataXceiver count works: one in-container read moves it."""
    take_mark('dn-selftest-0')
    tool_ok('nn', 'sha256', SENTINEL)
    time.sleep(1.0)
    take_mark('dn-selftest-1')
    events = diff_marks('dn-selftest-0', 'dn-selftest-1')['dataNode']

    def total(event):
        return sum(e['count'] for e in events if e['event'] == event and e['client'] == 'internal')

    return {'sentinel': SENTINEL, 'dataNodeEvents': events,
            'passed': total('clienttrace-HDFS_READ') >= 1 and total('connection-end') >= 1}


def write_list(paths):
    listing = RUN / 'list.txt'
    replace_private(listing, '\n'.join(paths) + '\n')
    return str(listing)


def probe_calibration():
    """Attributes one getFileInfo, getListing, getLocatedFileInfo and open to log lines."""
    rpc_start = file_size(WATCHED_LOGS['rpc'])
    audit_start = file_size(WATCHED_LOGS['audit'])
    dn_start = file_size(WATCHED_LOGS['dn'])
    out = tool_ok('nn', 'probe', SENTINEL, OBSERVER_DIR, '1500')
    steps = []
    for line in out.splitlines():
        fields = line.split('\t')
        if fields[0] == 'step':
            steps.append({'call': fields[1], 'startMillis': int(fields[2]), 'endMillis': int(fields[3])})
    time.sleep(0.5)
    rpc_text = read_slice(WATCHED_LOGS['rpc'], rpc_start, file_size(WATCHED_LOGS['rpc']))
    audit_text = read_slice(WATCHED_LOGS['audit'], audit_start, file_size(WATCHED_LOGS['audit']))

    def stamp(line):
        match = re.match(r'(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d),(\d{3})', line)
        if not match:
            return None
        seconds = time.mktime(time.strptime(match.group(1), '%Y-%m-%d %H:%M:%S'))
        return int(seconds * 1000) + int(match.group(2))

    attributed = []
    for step in steps:
        window = (step['startMillis'] - 5, step['endMillis'] + 5)
        audit_cmds = [dict(AUDIT_FIELD.findall(line)).get('cmd') for line in audit_text.splitlines()
                      if stamp(line) is not None and window[0] <= stamp(line) <= window[1]]
        rpc_methods = [m.group('method') for line in rpc_text.splitlines()
                       if ' Call#' in line and ' for RpcKind' in line
                       and stamp(line) is not None and window[0] <= stamp(line) <= window[1]
                       for m in [RPC_CALL.search(line)] if m]
        served = [m.group('method') for line in rpc_text.splitlines()
                  if stamp(line) is not None and window[0] <= stamp(line) <= window[1]
                  for m in [RPC_SERVED.search(line)] if m]
        attributed.append(dict(step, auditCmds=audit_cmds, serverCallMethods=rpc_methods,
                               protobufServedMethods=served))
    return {'steps': attributed,
            'dataNodeEventsDuringProbe': parse_dn(read_slice(WATCHED_LOGS['dn'], dn_start,
                                                             file_size(WATCHED_LOGS['dn']))),
            'rpcLogBytes': len(rpc_text.encode('utf-8'))}


# --------------------------------------------------------------------------- selftest

def kinit(keytab, principal):
    ccache = RUN / 'selftest.ccache'
    if ccache.exists():
        ccache.unlink()
    env = kerberos_env('FILE:' + str(ccache))
    with open(LOGS / 'selftest-kinit.out', 'ab') as log:
        result = subprocess.run(['/usr/bin/kinit', '-k', '-t', str(keytab), principal], env=env,
                                cwd=HOME, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
        log.write(result.stdout + result.stderr)
    lifetime = None
    if result.returncode == 0:
        listed = subprocess.run(['/usr/bin/klist', '-e'], env=env, cwd=HOME, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=30).stdout.decode('utf-8', 'replace')
        times = re.findall(r'(\d\d/\d\d/\d\d\s+\d\d:\d\d:\d\d)\s+(\d\d/\d\d/\d\d\s+\d\d:\d\d:\d\d)', listed)
        if times:
            start = time.mktime(time.strptime(times[0][0], '%m/%d/%y %H:%M:%S'))
            end = time.mktime(time.strptime(times[0][1], '%m/%d/%y %H:%M:%S'))
            lifetime = int(end - start)
        subprocess.run(['/usr/bin/kdestroy'], env=env, cwd=HOME, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=30)
    if ccache.exists():
        ccache.unlink()
    message = result.stderr.decode('utf-8', 'replace').strip().splitlines()
    return {'exit': result.returncode, 'error': message[-1].split(': ', 1)[-1] if message else '',
            'ticketLifetimeSeconds': lifetime}


def tcp_open(port):
    try:
        with socket.create_connection(('127.0.0.1', port), timeout=2):
            return True
    except OSError:
        return False


def selftest():
    """Every negative switch once, observed from inside the container, then restored."""
    alice_keytab = KEYTABS / 'alice.keytab'
    original_ls_limit = str(switches().get('lsLimit', 7))
    results = {}
    start = file_size(WATCHED_LOGS['kdc'])
    results['baselineKinit'] = kinit(alice_keytab, PRINCIPALS['alice'])
    run_switch(['kdc-no-enctype20', 'alice'])
    results['noEnctype20Kinit'] = kinit(alice_keytab, PRINCIPALS['alice'])
    run_switch(['kdc-restore'])
    results['afterRestoreKinit'] = kinit(alice_keytab, PRINCIPALS['alice'])
    rotated = run_switch(['kvno-rotate', 'alice'])
    results['kvnoRotate'] = {'kvno': rotated['alice']['kvno'],
                             'oldKeytabKinit': kinit(alice_keytab, PRINCIPALS['alice']),
                             'newKeytabKinit': kinit(KEYTABS / rotated['exportedKeytab'], PRINCIPALS['alice'])}
    (KEYTABS / rotated['exportedKeytab']).unlink()
    run_switch(['kdc-restore'])
    results['afterRotateRestoreKinit'] = kinit(alice_keytab, PRINCIPALS['alice'])
    run_switch(['ticket-lifetime', 'alice', '60'])
    results['shortTicketKinit'] = kinit(alice_keytab, PRINCIPALS['alice'])
    run_switch(['kdc-restore'])
    run_switch(['kdc', 'stop'])
    results['kdcStoppedTcpOpen'] = tcp_open(KDC_PORT)
    run_switch(['kdc', 'start'])
    results['kdcStartedTcpOpen'] = tcp_open(KDC_PORT)
    results['kdcLog'] = parse_kdc(read_slice(WATCHED_LOGS['kdc'], start, file_size(WATCHED_LOGS['kdc'])))
    rpc_start = file_size(WATCHED_LOGS['rpc'])
    run_switch(['nn-protection', 'integrity'])
    code, _ = tool('nn', 'datanodes', timeout=120)
    results['integrityOnlyPrivacyClientExit'] = code
    rpc_qop = parse_rpc(read_slice(WATCHED_LOGS['rpc'], rpc_start, file_size(WATCHED_LOGS['rpc'])))
    run_switch(['nn-protection', 'privacy'])
    code, _ = tool('nn', 'datanodes', timeout=120)
    results['privacyRestoredClientExit'] = code
    results['integrityWindowNegotiatedQop'] = rpc_qop['negotiatedQop']
    run_switch(['ls-limit', '1000'])
    results['lsLimit1000MixedBatches'] = [b['size'] for b in batches(ALICE_ROOT + '/mixed')]
    run_switch(['ls-limit', '7'])
    results['lsLimit7MixedBatches'] = [b['size'] for b in batches(ALICE_ROOT + '/mixed')]
    if original_ls_limit != '7':
        run_switch(['ls-limit', original_ls_limit])
    results['passed'] = (
        results['baselineKinit']['exit'] == 0 and results['noEnctype20Kinit']['exit'] != 0
        and results['afterRestoreKinit']['exit'] == 0
        and results['kvnoRotate']['oldKeytabKinit']['exit'] != 0
        and results['kvnoRotate']['newKeytabKinit']['exit'] == 0
        and results['afterRotateRestoreKinit']['exit'] == 0
        and results['shortTicketKinit']['exit'] == 0
        and (results['shortTicketKinit']['ticketLifetimeSeconds'] or 99999) <= 60
        and not results['kdcStoppedTcpOpen'] and results['kdcStartedTcpOpen']
        and results['integrityOnlyPrivacyClientExit'] != 0 and results['privacyRestoredClientExit'] == 0
        and results['lsLimit1000MixedBatches'] == [21] and results['lsLimit7MixedBatches'] == [7, 7, 7])
    print(json.dumps(results, ensure_ascii=False, sort_keys=True))


def run_switch(arguments):
    """Runs one ctl switch in a child so that its JSON result can be read back."""
    result = subprocess.run(['/usr/bin/python3', '-I', '-B', __file__, 'ctl', *arguments],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=300)
    check(result.returncode == 0, 'selftest-switch-' + arguments[0])
    return json.loads(result.stdout.decode('utf-8').strip().splitlines()[-1])


# --------------------------------------------------------------------------- main

def main(argv):
    if not argv:
        raise SystemExit(__doc__)
    command, rest = argv[0], argv[1:]
    if command == 'serve':
        return serve()
    if command == 'status':
        status()
    elif command == 'keytab':
        export_keytab_base64(rest[0])
    elif command == 'ctl':
        ctl(rest)
    elif command == 'mutate':
        mutate(rest)
    elif command == 'observe':
        observe(rest)
    elif command == 'selftest':
        selftest()
    else:
        raise SystemExit('unknown command')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except FixtureError as error:
        print(json.dumps({'error': error.args[0] if error.args else 'fixture-error'}), flush=True)
        sys.exit(2)
