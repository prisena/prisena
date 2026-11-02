#!/usr/bin/env python3
"""HD-8 HDFS application-acceptance fixture: macOS host controller.

Starts, observes, switches and removes one owned Hadoop 3.5.0 + MIT KDC fixture
for native Prisena acceptance (D-H15). Run from anywhere with the system Python:

  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py up --profile browse
  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify
  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py observe mark before
  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py observe diff before
  python3 -I -B spikes/hdfs-app-acceptance/acceptance.py down

Only the cached image `prisena-hdfs-proof:20261026-k761` (by digest) is used;
nothing is pulled. Ports are published on 127.0.0.1 only. The fictional realm
PRISENA.TEST and its keys exist only inside the container and, for the two
client keytabs, in the private state directory until `down` deletes it.
"""
import argparse
import base64
import calendar
import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import stat
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
IMAGE_TAG = 'prisena-hdfs-proof:20261026-k761'
NAME = 'prisena-hdfs-acceptance'
LABEL = 'prisena.hdfs.acceptance'
DEFAULT_STATE = Path('/private/tmp/prisena-hdfs-acceptance')
STATE_MARKER = '.prisena-hdfs-acceptance'
REALM = 'PRISENA.TEST'
KDC_PORT, NN_PORT, GSS_PORT, DN_XFER = 18088, 18020, 19868, 19866
ORACLE = REPO / 'test-data' / 'prisena-demo.parquet'
ORACLE_SHA = '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
ORACLE_BYTES = 346300
NORMAL_COHORT = REPO / 'spikes/hdfs-dn-coexistence/integration/dual-listener/normal/cohort.json'
RECEIVER_COHORT = REPO / 'spikes/hdfs-dn-coexistence/integration/compile/cohort.json'
DUAL_COHORT = REPO / 'spikes/hdfs-dn-coexistence/integration/dual-listener/compile/cohort.json'
METADATA = REPO / 'spikes/hdfs-jdk-metadata'
METADATA_FILES = ('prepare_source.py', 'source-inventory.json', 'source-changes.json',
                  'controlled-source.patch', 'upstream/LICENSE', 'upstream/ADDITIONAL_LICENSE_INFO',
                  'upstream/ASSEMBLY_EXCEPTION',
                  'upstream/java.security.jgss/sun/security/jgss/krb5/Krb5Context.java',
                  'upstream/jdk.security.jgss/com/sun/security/jgss/InquireType.java')
CONTAINER_FILES = ('container/fixture.py', 'container/controlled_dn.py',
                   'container/java/AcceptanceNameNode.java', 'container/java/AcceptanceTool.java')
FIXTURE = ['/usr/bin/python3', '-I', '-B', '/input/container/fixture.py']
PROBE_PRINCIPAL = 'prisena-fixture-probe'


class HostError(Exception):
    pass


def check(condition, message):
    if not condition:
        raise HostError(message)


def info(message):
    print(message, flush=True)


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


# --------------------------------------------------------------------------- docker

class Docker:
    def __init__(self, cli):
        self.cli = cli

    def run(self, arguments, timeout=60, check_exit=True):
        result = subprocess.run([self.cli, *arguments], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, timeout=timeout)
        if check_exit and result.returncode != 0:
            raise HostError(f'docker {arguments[0]} failed: '
                            + result.stderr.decode('utf-8', 'replace').strip()[-400:])
        return result

    def output(self, arguments, timeout=60):
        return self.run(arguments, timeout).stdout.decode('utf-8')

    def inspect(self):
        result = self.run(['container', 'inspect', NAME], check_exit=False)
        if result.returncode != 0:
            return None
        value = json.loads(result.stdout)[0]
        check(value['Config']['Labels'].get(LABEL) == 'hd8',
              f'a container named {NAME} exists without the {LABEL}=hd8 label; refusing to touch it')
        return value

    def fixture(self, *arguments, timeout=900):
        result = self.run(['exec', NAME, *FIXTURE, *arguments], timeout=timeout, check_exit=False)
        text = result.stdout.decode('utf-8').strip()
        lines = text.splitlines()
        value = None
        if lines:
            try:
                value = json.loads(lines[-1])
            except json.JSONDecodeError:
                value = None
        if result.returncode != 0:
            detail = value.get('error') if isinstance(value, dict) else lines[-1:] or ''
            raise HostError(f'fixture {" ".join(arguments)} failed: {detail}')
        return value


def docker_cli(explicit):
    for candidate in ([explicit] if explicit else []) + [shutil.which('docker'), '/usr/local/bin/docker']:
        if candidate and Path(candidate).is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise HostError('docker CLI not found; pass --docker /absolute/path/to/docker')


# --------------------------------------------------------------------------- state

def state_dir(args):
    return Path(args.state_dir).absolute() if args.state_dir else DEFAULT_STATE


def owned_state(path):
    info_ = path.lstat()
    check(stat.S_ISDIR(info_.st_mode) and not path.is_symlink(), f'{path} is not a private directory')
    check(info_.st_uid == os.getuid() and stat.S_IMODE(info_.st_mode) == 0o700,
          f'{path} must be owned by you with mode 0700')
    check((path / STATE_MARKER).is_file(), f'{path} is not a fixture state directory')
    return path


def write_private(path, data, mode=0o600):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode)
    with os.fdopen(descriptor, 'wb') as handle:
        handle.write(data)
    os.chmod(path, mode)


def save_json(path, value):
    if path.exists():
        path.unlink()
    write_private(path, (json.dumps(value, ensure_ascii=False, indent=1, sort_keys=True) + '\n').encode('utf-8'))


def port_free(port):
    """No listener on 127.0.0.1:port. SO_REUSEADDR ignores TIME_WAIT left by
    Docker Desktop's forwarder after earlier probe connections."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            probe.bind(('127.0.0.1', port))
            return True
        except OSError:
            return False


# --------------------------------------------------------------------------- inputs

def input_dirs(directory):
    """Creates snapshot directories as 0755 despite the controller's 0077 umask."""
    missing = []
    while not directory.exists():
        missing.append(directory)
        directory = directory.parent
    for path in reversed(missing):
        path.mkdir()
        os.chmod(path, 0o755)


def copy_input(source, target, manifest, relative):
    input_dirs(target.parent)
    shutil.copyfile(source, target)
    os.chmod(target, 0o644)
    data = target.read_bytes()
    manifest[relative] = {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data)}


def write_input(target, data, manifest, relative):
    input_dirs(target.parent)
    target.write_bytes(data)
    os.chmod(target, 0o644)
    manifest[relative] = {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data)}


def repository_input(cohort, name):
    entry = cohort['repositoryInputs'][name]
    path = REPO / entry['repositoryPath']
    check(path.is_file() and sha256(path) == entry['sha256'],
          f'{entry["repositoryPath"]} differs from its compile cohort')
    return path


def stage_inputs(snapshot, profile, ls_limit, run_id, publish_stock):
    manifest = {}
    input_dirs(snapshot)
    for relative in CONTAINER_FILES:
        copy_input(HERE / relative, snapshot / relative, manifest, relative)
    check(ORACLE.is_file() and sha256(ORACLE) == ORACLE_SHA and ORACLE.stat().st_size == ORACLE_BYTES,
          'test-data/prisena-demo.parquet differs from the oracle (SHA-256 78c20112…)')
    copy_input(ORACLE, snapshot / 'oracle.parquet', manifest, 'oracle.parquet')
    normal = json.loads(NORMAL_COHORT.read_text())
    classpath = {'source': str(NORMAL_COHORT.relative_to(REPO)), 'sourceSha256': sha256(NORMAL_COHORT),
                 'classpath': normal['hadoop']['classpath'], 'jarsSha256': normal['hadoop']['jarsSha256']}
    write_input(snapshot / 'hadoop-classpath.json', json.dumps(classpath, indent=1).encode(), manifest,
                'hadoop-classpath.json')
    chosen = {'profile': profile, 'lsLimit': ls_limit, 'runId': run_id, 'publishStockDataNode': publish_stock}
    write_input(snapshot / 'profile.json', json.dumps(chosen).encode(), manifest, 'profile.json')
    if profile == 'read':
        stage_controlled(snapshot / 'controlled-dn', normal, manifest)
    (snapshot / 'input-manifest.json').write_text(json.dumps(manifest, indent=1, sort_keys=True) + '\n')
    os.chmod(snapshot / 'input-manifest.json', 0o644)
    return manifest


def stage_controlled(root, normal, manifest):
    """The reviewed controlled-DataNode sources, checked against their compile cohorts."""
    receiver = json.loads(RECEIVER_COHORT.read_text())
    dual = json.loads(DUAL_COHORT.read_text())
    for relative in METADATA_FILES:
        copy_input(METADATA / relative, root / 'metadata' / relative, manifest,
                   'controlled-dn/metadata/' + relative)
    for name in receiver['ownedSources']:
        copy_input(repository_input(receiver, name), root / 'receiver' / name, manifest,
                   'controlled-dn/receiver/' + name)
    names = dual['derivativeSources'] + dual['ownedSources'] + [
        dual['lifecycleSource'], 'upstream/hadoop/LICENSE.txt', 'upstream/hadoop/NOTICE.txt']
    for name in names:
        copy_input(repository_input(dual, name), root / 'dual' / name, manifest, 'controlled-dn/dual/' + name)
    module_jars = normal['moduleBuild']['jars']
    plan = {
        'source': {'normalCohort': sha256(NORMAL_COHORT), 'receiverCohort': sha256(RECEIVER_COHORT),
                   'dualCohort': sha256(DUAL_COHORT)},
        'classpath': normal['hadoop']['classpath'],
        'receiverOwnedSources': receiver['ownedSources'],
        'derivativeSources': dual['derivativeSources'],
        'ownedSources': dual['ownedSources'],
        'lifecycleSource': dual['lifecycleSource'],
        'classPrefixes': dual['classPrefixes'],
        'ownedClassPrefixes': dual['ownedClassPrefixes'],
        'expected': {
            'modules': {m: {'sha256': module_jars[m]['sha256'], 'entries': module_jars[m]['entries']}
                        for m in ('java.security.jgss', 'jdk.security.jgss')},
            'server': {n: {'sha256': v['sha256'], 'entries': v['entries']}
                       for n, v in normal['serverBuild']['jars'].items()},
        },
    }
    write_input(root / 'plan.json', json.dumps(plan, indent=1, sort_keys=True).encode(), manifest,
                'controlled-dn/plan.json')


# --------------------------------------------------------------------------- keytabs

def keytab_metadata(data):
    """Principal, kvno, enctype and key length per entry; never key bytes."""
    check(data[:2] == b'\x05\x02', 'unexpected keytab version')
    offset, entries = 2, []
    while offset + 4 <= len(data):
        size = int.from_bytes(data[offset:offset + 4], 'big', signed=True)
        offset += 4
        if size <= 0:
            offset += -size
            continue
        record, offset, position = data[offset:offset + size], offset + size, 0

        def take(count):
            nonlocal position
            chunk = record[position:position + count]
            check(len(chunk) == count, 'truncated keytab entry')
            position += count
            return chunk

        components = int.from_bytes(take(2), 'big')
        realm = take(int.from_bytes(take(2), 'big')).decode()
        names = [take(int.from_bytes(take(2), 'big')).decode() for _ in range(components)]
        take(8)
        kvno = take(1)[0]
        enctype = int.from_bytes(take(2), 'big')
        key_length = int.from_bytes(take(2), 'big')
        take(key_length)
        if len(record) - position >= 4:
            kvno = int.from_bytes(take(4), 'big')
        entries.append({'principal': '/'.join(names) + '@' + realm, 'kvno': kvno, 'enctype': enctype,
                        'keyBytes': key_length})
    return entries


def export_keytab(docker, state, name):
    result = docker.run(['exec', NAME, *FIXTURE, 'keytab', name], timeout=60)
    data = base64.b64decode(result.stdout.strip(), validate=True)
    entries = keytab_metadata(data)
    keytabs = state / 'keytabs'
    target = keytabs / (name + '.keytab')
    if target.exists():
        target.unlink()
    write_private(target, data)
    del data
    return {'path': str(target), 'entries': entries}


# --------------------------------------------------------------------------- probes

def der_length(n):
    if n < 0x80:
        return bytes([n])
    raw = n.to_bytes((n.bit_length() + 7) // 8, 'big')
    return bytes([0x80 | len(raw)]) + raw


def der(tag, content):
    return bytes([tag]) + der_length(len(content)) + content


def der_int(value):
    return der(0x02, value.to_bytes(max(1, (value.bit_length() + 8) // 8), 'big', signed=True))


def der_string(text):
    return der(0x1B, text.encode('ascii'))


def der_seq(*items):
    return der(0x30, b''.join(items))


def ctx(number, content):
    return der(0xA0 + number, content)


def principal_name(kind, parts):
    return der_seq(ctx(0, der_int(kind)), ctx(1, der_seq(*[der_string(p) for p in parts])))


def der_read(data, offset):
    tag = data[offset]
    length = data[offset + 1]
    offset += 2
    if length & 0x80:
        count = length & 0x7F
        length = int.from_bytes(data[offset:offset + count], 'big')
        offset += count
    return tag, data[offset:offset + length], offset + length


def der_children(content):
    children, offset = [], 0
    while offset < len(content):
        tag, value, offset = der_read(content, offset)
        children.append((tag, value))
    return children


def kdc_probe(port, client=PROBE_PRINCIPAL):
    """One credential-free AS-REQ (no pre-authentication) over TCP.

    For the non-existent probe principal, a KRB-ERROR (C_PRINCIPAL_UNKNOWN)
    proves the published port reaches the fixture KDC and carries the KDC clock
    (stime/susec) for the skew check. For a real client principal the KDC
    can answer PREAUTH_REQUIRED with optional ETYPE-INFO/ETYPE-INFO2 offers.
    Missing offer fields are null, distinct from an explicitly empty list;
    METHOD-DATA alone does not prove that either field was present. No key or
    ticket is involved, and the request still lists only enctype 20.
    """
    body = der_seq(
        ctx(0, der(0x03, b'\x00\x00\x00\x00\x00')),
        ctx(1, principal_name(1, [client])),
        ctx(2, der_string(REALM)),
        ctx(3, principal_name(2, ['krbtgt', REALM])),
        ctx(5, der(0x18, b'20370913024805Z')),
        ctx(7, der_int(secrets.randbelow(2 ** 31))),
        ctx(8, der_seq(der_int(20))),
    )
    request = der(0x6A, der_seq(ctx(1, der_int(5)), ctx(2, der_int(10)), ctx(4, body)))
    sent = time.time()
    with socket.create_connection(('127.0.0.1', port), timeout=5) as connection:
        connection.sendall(len(request).to_bytes(4, 'big') + request)
        header = connection.recv(4, socket.MSG_WAITALL)
        size = int.from_bytes(header, 'big')
        check(0 < size <= 65536, 'KDC reply length out of bounds')
        reply = b''
        while len(reply) < size:
            chunk = connection.recv(size - len(reply))
            check(chunk, 'KDC closed before the reply ended')
            reply += chunk
    received = time.time()
    tag, content, _ = der_read(reply, 0)
    check(tag == 0x7E, 'KDC reply is not a KRB-ERROR')
    _, sequence = der_children(content)[0]
    fields = {t - 0xA0: der_children(v)[0][1] for t, v in der_children(sequence)}
    stime = fields[4].decode('ascii')
    susec = int.from_bytes(fields[5], 'big', signed=True)
    error_code = int.from_bytes(fields[6], 'big', signed=True)
    kdc_time = calendar.timegm(time.strptime(stime, '%Y%m%d%H%M%SZ')) + susec / 1e6
    midpoint = (sent + received) / 2
    padata_types = []
    offers = {11: None, 19: None}
    if 12 in fields:
        _, method_data, _ = der_read(fields[12], 0)
        for _, pa_data in der_children(method_data):
            parts = {t - 0xA0: der_children(v)[0][1] for t, v in der_children(pa_data)}
            kind = int.from_bytes(parts[1], 'big', signed=True)
            padata_types.append(kind)
            if kind in offers:
                if offers[kind] is None:
                    offers[kind] = []
                _, entries, _ = der_read(parts[2], 0)
                for _, entry in der_children(entries):
                    items = {t - 0xA0: der_children(v)[0][1] for t, v in der_children(entry)}
                    offers[kind].append(int.from_bytes(items[0], 'big', signed=True))
    return {'errorCode': error_code, 'clientPrincipalUnknown': error_code == 6,
            'preauthRequired': error_code == 25, 'padataTypes': padata_types,
            'etypeInfoPresent': offers[11] is not None, 'etypeInfoEnctypes': offers[11],
            'etypeInfo2Present': offers[19] is not None, 'etypeInfo2Enctypes': offers[19],
            'kdcTime': stime, 'skewSeconds': round(kdc_time - midpoint, 3),
            'roundTripMillis': round((received - sent) * 1000, 1)}


def varint(value):
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        out.append(byte | (0x80 if value else 0))
        if not value:
            return bytes(out)


def read_varint(data, offset):
    value, shift = 0, 0
    while True:
        byte = data[offset]
        offset += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, offset
        shift += 7


def zigzag(value):
    return ((value << 1) ^ (value >> 31)) & 0xFFFFFFFF


def proto_fields(data):
    fields, offset = [], 0
    while offset < len(data):
        key, offset = read_varint(data, offset)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, offset = read_varint(data, offset)
        elif wire == 2:
            length, offset = read_varint(data, offset)
            value, offset = data[offset:offset + length], offset + length
        else:
            raise HostError('unexpected protobuf wire type in NameNode reply')
        fields.append((number, value))
    return fields


def nn_probe(port):
    """The first SASL NEGOTIATE of every Hadoop client, credential-free.

    The reply lists the NameNode's offered mechanisms; for Kerberos it carries
    the protocol and server id of the service principal the app must configure.
    """
    header = (varint(1 << 3) + varint(2) + varint(2 << 3) + varint(0) + varint(3 << 3) + varint(zigzag(-33))
              + varint(4 << 3 | 2) + varint(0) + varint(5 << 3) + varint(zigzag(-1)))
    sasl = varint(2 << 3) + varint(1)
    payload = varint(len(header)) + header + varint(len(sasl)) + sasl
    packet = b'hrpc' + bytes([9, 0, 0xDF]) + len(payload).to_bytes(4, 'big') + payload
    with socket.create_connection(('127.0.0.1', port), timeout=5) as connection:
        connection.sendall(packet)
        size = int.from_bytes(connection.recv(4, socket.MSG_WAITALL), 'big')
        check(0 < size <= 1 << 20, 'NameNode reply length out of bounds')
        reply = b''
        while len(reply) < size:
            chunk = connection.recv(size - len(reply))
            check(chunk, 'NameNode closed before the reply ended')
            reply += chunk
    length, offset = read_varint(reply, 0)
    response_header = dict(proto_fields(reply[offset:offset + length]))
    offset += length
    length, offset = read_varint(reply, offset)
    sasl_reply = proto_fields(reply[offset:offset + length])
    auths = []
    for number, value in sasl_reply:
        if number == 4:
            auth = {}
            for field, item in proto_fields(value):
                if field in (1, 2, 3, 4):
                    auth[('method', 'mechanism', 'protocol', 'serverId')[field - 1]] = item.decode('utf-8')
            auths.append(auth)
    state = dict(sasl_reply).get(2)
    return {'status': response_header.get(2), 'saslState': state, 'negotiate': state == 1, 'auths': auths,
            'kerberosServicePrincipal': next((f'{a["protocol"]}/{a["serverId"]}@{REALM}' for a in auths
                                             if a.get('method') == 'KERBEROS'), None)}


def tcp_open(port):
    try:
        with socket.create_connection(('127.0.0.1', port), timeout=3):
            return True
    except OSError:
        return False


# --------------------------------------------------------------------------- commands

def settings(state, ready):
    keytabs = state / 'keytabs'
    dn = ready['seed']['advertisedDataNodes'][0]
    lines = [
        'Connection settings (non-secret; one Connection per client identity):',
        f'  realm                 {REALM}',
        f'  KDC (TCP)             127.0.0.1:{KDC_PORT}',
        f'  NameNode              127.0.0.1:{NN_PORT}',
        f'  NameNode SPN          nn/fixture.test@{REALM}',
        f'  DataNode mapping      advertised {dn["ipAddr"]}:{dn["xferPort"]} -> connect 127.0.0.1:{GSS_PORT},'
        f' SPN dn/fixture.test@{REALM}',
        f'  client alice          alice@{REALM}   keytab {keytabs / "alice.keytab"}',
        f'  client bob            bob@{REALM}     keytab {keytabs / "bob.keytab"}',
        '  mount paths           /acceptance/alice (alice Root), /acceptance/bob (bob Root)',
    ]
    if ready['profile'] == 'browse':
        lines.append('  (browse profile: the DataNode mapping is required by the form but no DN port is published)')
    return '\n'.join(lines)


def cmd_up(args, docker):
    started = time.monotonic()
    state = state_dir(args)
    check(not state.exists() and not state.is_symlink(),
          f'{state} already exists; run `down` first (it deletes the previous keytabs)')
    check(docker.inspect() is None, f'container {NAME} already exists; run `down` first')
    image = json.loads(docker.output(['image', 'inspect', IMAGE]))[0]
    check(image['Id'] == IMAGE and image['Os'] == 'linux' and image['Architecture'] == 'arm64',
          'cached image identity differs')
    check(not args.publish_stock_dn or args.profile == 'read', '--publish-stock-dn applies to the read profile only')
    ports = ([KDC_PORT, NN_PORT] + ([GSS_PORT] if args.profile == 'read' else [])
             + ([DN_XFER] if args.publish_stock_dn else []))
    busy = [p for p in ports if not port_free(p)]
    check(not busy, f'127.0.0.1 ports already in use: {busy}')
    state.mkdir(mode=0o700)
    os.chmod(state, 0o700)
    (state / STATE_MARKER).write_text('HD-8 HDFS acceptance fixture state; removed by `down`.\n')
    for name in ('keytabs', 'observations'):
        (state / name).mkdir(mode=0o700)
    run_id = time.strftime('%Y%m%d-%H%M%S') + '-' + secrets.token_hex(3)
    manifest = stage_inputs(state / 'input', args.profile, args.ls_limit, run_id, args.publish_stock_dn)
    publish = []
    for port in ports:
        publish += ['-p', f'127.0.0.1:{port}:{port}/tcp']
    arguments = ['run', '-d', '--name', NAME, '--label', f'{LABEL}=hd8', '--label', f'{LABEL}.run={run_id}',
                 '--label', f'{LABEL}.profile={args.profile}', '--add-host', 'fixture.test:127.0.0.1',
                 '--pull', 'never', '--init', '--read-only', '--user', '0:0', '--cap-drop', 'ALL',
                 '--security-opt', 'no-new-privileges', '--memory', '3g', '--memory-swap', '3g',
                 '--cpus', '2', '--pids-limit', '512', '--stop-timeout', '30',
                 '--tmpfs', '/state:rw,nosuid,nodev,noexec,size=402653184,mode=0700',
                 '--tmpfs', '/tmp:rw,nosuid,nodev,size=134217728',
                 '--mount', f'type=bind,src={state / "input"},dst=/input,readonly', *publish,
                 '--entrypoint', '/usr/bin/python3', IMAGE, '-I', '-B', '/input/container/fixture.py', 'serve']
    info(f'starting {NAME} ({args.profile}) from {IMAGE_TAG} with {len(manifest)} input files')
    docker.run(arguments, timeout=120)
    deadline = time.monotonic() + (900 if args.profile == 'read' else 420)
    status = None
    while time.monotonic() < deadline:
        current = docker.inspect()
        check(current and current['State']['Running'], 'fixture container exited during setup; see `docker logs`')
        try:
            status = docker.fixture('status', timeout=60)
        except HostError:
            status = None
        if status and (status['ready'] or status['failed']):
            break
        time.sleep(3)
    check(status and status['ready'], 'fixture setup failed: '
          + json.dumps(status.get('failure') if status else 'deadline') + '; inspect, then run `down`')
    ready = json.loads(docker.output(['exec', NAME, 'cat', '/state/run/ready.json']))
    save_json(state / 'ready.json', ready)
    exported = {name: export_keytab(docker, state, name) for name in ('alice', 'bob')}
    for name, value in exported.items():
        entry = value['entries']
        check(len(entry) == 1 and entry[0]['principal'] == f'{name}@{REALM}' and entry[0]['enctype'] == 20
              and entry[0]['keyBytes'] == 32, f'exported {name} keytab shape')
    elapsed = round(time.monotonic() - started, 1)
    fixture = {'runId': run_id, 'profile': args.profile, 'image': IMAGE, 'container': NAME,
               'publishedPorts': [f'127.0.0.1:{p}/tcp' for p in ports], 'upSeconds': elapsed,
               'keytabs': {n: {'path': v['path'], 'entries': v['entries']} for n, v in exported.items()},
               'inContainerTimingsMillis': ready['timingsMillis']}
    save_json(state / 'fixture.json', fixture)
    info(f'fixture ready in {elapsed}s; keytabs exported (0600) to {state / "keytabs"}')
    report = cmd_verify(args, docker, quiet=True)
    info(json.dumps(report['summary'], indent=1))
    info(settings(state, ready))
    return 0 if report['summary']['passed'] else 1


def cmd_verify(args, docker, quiet=False):
    state = owned_state(state_dir(args))
    current = docker.inspect()
    check(current and current['State']['Running'], f'{NAME} is not running')
    ready = json.loads((state / 'ready.json').read_text())
    profile = ready['profile']
    report = {'checkedAt': time.strftime('%Y-%m-%dT%H:%M:%S%z')}
    bindings = current['HostConfig']['PortBindings']
    report['portBindings'] = {k: [b['HostIp'] + ':' + b['HostPort'] for b in v] for k, v in bindings.items()}
    published = [int(k.split('/')[0]) for k in bindings]
    report['tcp'] = {str(p): tcp_open(p) for p in published if p != DN_XFER}
    report['kdcProbe'] = kdc_probe(KDC_PORT)
    report['nameNodeProbe'] = nn_probe(NN_PORT)
    before = time.time()
    container_time = float(docker.output(['exec', NAME, 'date', '+%s.%N']).strip())
    after = time.time()
    report['containerClockSkewSeconds'] = round(container_time - (before + after) / 2, 3)
    status = docker.fixture('status', timeout=60)
    report['services'] = status['services']
    report['containerListeners'] = status['listeners']
    seed = ready['seed']
    mounts = current['Mounts']
    summary = {
        'profile': profile,
        'portsBoundToLoopbackOnly': all(b.split(':')[0] == '127.0.0.1' for v in report['portBindings'].values()
                                        for b in v),
        'hostReachesKdc': report['tcp'][str(KDC_PORT)] and report['kdcProbe']['clientPrincipalUnknown'],
        'hostReachesNameNode': report['tcp'][str(NN_PORT)] and report['nameNodeProbe']['negotiate'],
        'nameNodeOffersSpn': report['nameNodeProbe']['kerberosServicePrincipal'],
        'kdcClockSkewSeconds': report['kdcProbe']['skewSeconds'],
        'containerClockSkewSeconds': report['containerClockSkewSeconds'],
        'clockSkewUnder5Minutes': abs(report['kdcProbe']['skewSeconds']) < 300
                                  and abs(report['containerClockSkewSeconds']) < 300,
        'servicesRunning': all(status['services'].values()),
        'seedPassed': seed['passed'],
        'seedChecks': seed['checks'],
        'noVolumeMounts': all(m['Type'] in ('bind', 'tmpfs') for m in mounts),
    }
    if DN_XFER in published:
        summary['stockDataNodePublishedForIsolationProbe'] = True
    if profile == 'read':
        summary['hostReachesGssPort'] = report['tcp'][str(GSS_PORT)]
        summary['controlledDataNodeClassesEqualQualified'] = bool(
            ready.get('controlledDataNodeBuild', {}) and ready['controlledDataNodeBuild'].get('passed'))
    summary['passed'] = all(v for k, v in summary.items()
                            if isinstance(v, bool)) and summary['nameNodeOffersSpn'] == f'nn/fixture.test@{REALM}'
    report['summary'] = summary
    save_json(state / 'observations' / f'verify-{int(time.time())}.json', report)
    if not quiet:
        info(json.dumps(report, indent=1, ensure_ascii=False))
    return report


def cmd_kdc_offer(args, docker):
    check(docker.inspect() is not None, f'{NAME} is not running')
    principal = args.principal
    check(principal in ('alice', 'bob'), 'kdc-offer accepts alice or bob')
    result = kdc_probe(KDC_PORT, principal)
    result['principal'] = f'{principal}@{REALM}'
    info(json.dumps(result, indent=1))
    return 0


def cmd_status(args, docker):
    current = docker.inspect()
    if current is None:
        info(f'{NAME}: absent')
        return 0
    info(f'{NAME}: running={current["State"]["Running"]} profile={current["Config"]["Labels"].get(LABEL + ".profile")}')
    if current['State']['Running']:
        info(json.dumps(docker.fixture('status', timeout=60), indent=1, ensure_ascii=False))
    state = state_dir(args)
    if state.exists() and (state / 'ready.json').exists():
        info(settings(state, json.loads((state / 'ready.json').read_text())))
    return 0


def passthrough(args, docker, command):
    state = owned_state(state_dir(args))
    check(docker.inspect() is not None, f'{NAME} is not running')
    result = docker.fixture(command, *args.rest, timeout=1200)
    label = '-'.join([command] + [a.replace('/', '_') for a in args.rest])[:120]
    save_json(state / 'observations' / f'{label}-{int(time.time())}.json', result)
    if command == 'ctl' and args.rest and args.rest[0] == 'kvno-rotate':
        exported = export_keytab(docker, state, result['exportedKeytab'].removesuffix('.keytab'))
        result['hostKeytab'] = exported
    info(json.dumps(result, indent=1, ensure_ascii=False))
    return 0 if not (isinstance(result, dict) and result.get('passed') is False) else 1


def cmd_down(args, docker):
    state = state_dir(args)
    report = {}
    current = docker.inspect()
    if current is not None:
        report['mountsBeforeRemoval'] = [{'type': m['Type'], 'destination': m['Destination']}
                                         for m in current['Mounts']]
        if current['State']['Running']:
            docker.run(['stop', '--time', '30', NAME], timeout=90)
        stopped = docker.inspect()
        report['containerExitCode'] = stopped['State']['ExitCode']
        logs = docker.run(['logs', '--tail', '2', NAME], timeout=30)
        report['lastServeLines'] = (logs.stdout + logs.stderr).decode('utf-8', 'replace').strip().splitlines()[-2:]
        docker.run(['rm', NAME], timeout=60)
    leftovers = docker.output(['ps', '-a', '--filter', f'name=^/{NAME}$', '--format', '{{.ID}}']).strip()
    labelled = docker.output(['ps', '-a', '--filter', f'label={LABEL}', '--format', '{{.ID}}']).strip()
    volumes = docker.output(['volume', 'ls', '--filter', f'label={LABEL}', '--format', '{{.Name}}']).strip()
    report['containerAbsent'] = not leftovers and not labelled
    report['labelledVolumesAbsent'] = not volumes
    if state.exists() or state.is_symlink():
        owned_state(state)
        if args.keep_observations:
            target = Path(args.keep_observations).absolute()
            check(not target.exists() and not target.is_symlink(),
                  f'{target} already exists; choose a new directory for the observations')
            target.mkdir(mode=0o700)
            for name in ('ready.json', 'fixture.json'):
                if (state / name).exists():
                    shutil.copyfile(state / name, target / name)
            shutil.copytree(state / 'observations', target / 'observations')
            report['observationsKept'] = str(target)
        shutil.rmtree(state)
    report['stateAbsent'] = not state.exists() and not state.is_symlink()
    report['keytabsDeleted'] = report['stateAbsent']
    deadline = time.monotonic() + 20
    while True:
        report['portsFree'] = {str(p): port_free(p) for p in (KDC_PORT, NN_PORT, GSS_PORT, DN_XFER)}
        if all(report['portsFree'].values()) or time.monotonic() > deadline:
            break
        time.sleep(1)
    report['clean'] = (report['containerAbsent'] and report['labelledVolumesAbsent'] and report['stateAbsent']
                       and all(report['portsFree'].values()))
    info(json.dumps(report, indent=1))
    return 0 if report['clean'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--docker', help='absolute path to the docker CLI')
    parser.add_argument('--state-dir', help=f'private state directory (default {DEFAULT_STATE})')
    commands = parser.add_subparsers(dest='command', required=True)
    up = commands.add_parser('up', help='start, seed and verify the fixture; export the two client keytabs')
    up.add_argument('--profile', choices=('browse', 'read'), default='browse')
    up.add_argument('--ls-limit', type=int, default=7, help='NameNode dfs.ls.limit (default 7)')
    up.add_argument('--publish-stock-dn', action='store_true',
                    help='read profile only: also publish the stock DataNode port 127.0.0.1:19866, so a Reader '
                         'isolation probe (B-HD33) is refused by the Reader rather than by an unreachable port')
    commands.add_parser('verify', help='host reachability, clock skew, seed and service checks')
    commands.add_parser('status', help='container, service and switch state plus connection settings')
    offer = commands.add_parser('kdc-offer', help='credential-free AS-REQ: which enctypes the KDC offers a client')
    offer.add_argument('principal', choices=('alice', 'bob'))
    for name, help_text in (('observe', 'mark LABEL | diff FROM [TO] | atime-selftest | dn-selftest | probe'),
                            ('ctl', 'server-side switches: nn-protection | ls-limit | kdc | kdc-no-enctype20 | '
                                    'kvno-rotate | ticket-lifetime | kdc-restore'),
                            ('mutate', 'dir-to-file | file-to-dir | recreate | remove | restore-remove | '
                                       'chmod-000 | chmod-restore | reset'),
                            ('selftest', 'exercise every switch once inside the container')):
        sub = commands.add_parser(name, help=help_text)
        sub.add_argument('rest', nargs='*')
    down = commands.add_parser('down', help='remove the container and the private state (keytabs included)')
    down.add_argument('--keep-observations', help='copy non-secret observations here before deletion')
    args = parser.parse_args()
    os.umask(0o077)
    docker = Docker(docker_cli(args.docker))
    try:
        if args.command == 'up':
            return cmd_up(args, docker)
        if args.command == 'verify':
            return 0 if cmd_verify(args, docker)['summary']['passed'] else 1
        if args.command == 'status':
            return cmd_status(args, docker)
        if args.command == 'kdc-offer':
            return cmd_kdc_offer(args, docker)
        if args.command == 'down':
            return cmd_down(args, docker)
        return passthrough(args, docker, args.command)
    except HostError as error:
        print(f'error: {error}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    raise SystemExit(main())
