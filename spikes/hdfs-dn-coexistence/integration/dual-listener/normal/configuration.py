"""Private configuration generation for the one normal-only local cohort.

No top-level filesystem, subprocess, credential or network operations. The caller
must verify the complete source/cohort freeze before importing and invoking it.
"""
import hashlib
import re
from pathlib import Path
import xml.etree.ElementTree as ET

REALM = 'PRISENA.DUAL.NORMAL'
STATE = Path('/state/fixture')
CONF = Path('/state/hdfs-conf')
KEYTABS = {name: STATE / (name + '.keytab') for name in ('nn', 'dn', 'HTTP', 'coexist')}


def write_private(path, content):
    raw = content.encode('utf-8')
    with path.open('xb') as handle:
        handle.write(raw)
    path.chmod(0o600)
    return {'path': str(path), 'bytes': len(raw),
            'sha256': hashlib.sha256(raw).hexdigest(), 'mode': '0o600'}


def write_xml(path, properties):
    root = ET.Element('configuration')
    for name, value in sorted(properties.items()):
        element = ET.SubElement(root, 'property')
        ET.SubElement(element, 'name').text = name
        ET.SubElement(element, 'value').text = value
    return write_private(path, ET.tostring(root, encoding='unicode', xml_declaration=True) + '\n')


def prepare(tls_password):
    if not re.fullmatch('[0-9a-f]{64}', tls_password):
        raise ValueError('normal fixture requires a fresh fixed-size private TLS password')
    if not STATE.is_dir() or STATE.is_symlink():
        raise ValueError('normal fixture private state must already be owned')
    CONF.mkdir(mode=0o700)
    for name in ('namenode', 'datanode', 'empty-home'):
        (STATE / name).mkdir(mode=0o700)

    result = []
    result.append(write_private(STATE / 'tls-password', tls_password + '\n'))
    krb = f'''[libdefaults]
 default_realm = {REALM}
 dns_lookup_kdc = false
 dns_lookup_realm = false
 dns_canonicalize_hostname = false
 canonicalize = false
 rdns = false
 forwardable = false
 proxiable = false
 default_tkt_enctypes = aes256-cts-hmac-sha384-192
 default_tgs_enctypes = aes256-cts-hmac-sha384-192
 permitted_enctypes = aes256-cts-hmac-sha384-192
 default_ccache_name = FILE:/state/fixture/unused-default-ccache
 kdc_timeout = 2000
 max_retries = 1
 udp_preference_limit = 1
[realms]
 {REALM} = {{
  kdc = 127.0.0.1:61189
 }}
[logging]
 default = FILE:/state/fixture/native-private.log
 admin_server = FILE:/state/fixture/native-private.log
 kdc = FILE:/state/fixture/native-private.log
'''
    kdc = f'''[realms]
 {REALM} = {{
  database_module = fixture_db
  database_name = /state/fixture/principal
  key_stash_file = /state/fixture/stash
  master_key_type = aes256-cts-hmac-sha384-192
  supported_enctypes = aes256-cts-hmac-sha384-192:normal
  kdc_listen = 127.0.0.1:61189
  kdc_tcp_listen = 127.0.0.1:61189
  max_life = 10m
  max_renewable_life = 0
  iprop_enable = false
 }}
[dbmodules]
 fixture_db = {{
  db_library = db2
  database_name = /state/fixture/principal
 }}
'''
    result.append(write_private(STATE / 'krb5.conf', krb))
    result.append(write_private(STATE / 'kdc.conf', kdc))

    realm_pattern = re.escape(REALM)
    rules = '\n'.join([
        f'RULE:[2:$1@$0]({service}@{realm_pattern})s/.*/root/'
        for service in ('nn', 'dn', 'HTTP')
    ] + [f'RULE:[1:$1@$0](coexist@{realm_pattern})s/.*/root/'])
    core = {
        'fs.defaultFS': 'hdfs://127.0.0.1:19100',
        'hadoop.security.authentication': 'kerberos',
        'hadoop.security.authorization': 'true',
        'hadoop.rpc.protection': 'privacy',
        'hadoop.http.authentication.type': 'kerberos',
        'hadoop.http.authentication.kerberos.principal': 'HTTP/localhost@' + REALM,
        'hadoop.http.authentication.kerberos.keytab': str(KEYTABS['HTTP']),
        'hadoop.security.secret-manager.key-generator.algorithm': 'HmacSHA256',
        'hadoop.security.secret-manager.key-length': '256',
        'hadoop.security.auth_to_local': rules,
        'hadoop.http.max.threads': '32',
        'ipc.server.listen.queue.size': '32',
        'hadoop.ssl.server.conf': 'ssl-server.xml',
        'hadoop.ssl.client.conf': 'ssl-client.xml',
        'io.bytes.per.checksum': '512',
    }
    hdfs = {
        'dfs.namenode.rpc-address': '127.0.0.1:19100',
        'dfs.namenode.rpc-bind-host': '127.0.0.1',
        'dfs.namenode.name.dir': 'file:///state/fixture/namenode',
        'dfs.namenode.edits.dir': 'file:///state/fixture/namenode',
        'dfs.datanode.data.dir': 'file:///state/fixture/datanode',
        'dfs.datanode.data.dir.perm': '700',
        'dfs.datanode.round-robin-volume-choosing-policy.additional-available-space': '67108864',
        'dfs.replication': '1',
        'dfs.namenode.kerberos.principal': 'nn/localhost@' + REALM,
        'dfs.namenode.keytab.file': str(KEYTABS['nn']),
        'dfs.datanode.kerberos.principal': 'dn/localhost@' + REALM,
        'dfs.datanode.keytab.file': str(KEYTABS['dn']),
        'dfs.web.authentication.kerberos.principal': 'HTTP/localhost@' + REALM,
        'dfs.web.authentication.kerberos.keytab': str(KEYTABS['HTTP']),
        'dfs.namenode.kerberos.internal.spnego.principal': 'HTTP/localhost@' + REALM,
        'dfs.block.access.token.enable': 'true',
        'dfs.data.transfer.protection': 'privacy',
        'dfs.encrypt.data.transfer': 'false',
        'dfs.encrypt.data.transfer.cipher.suites': '',
        'dfs.http.policy': 'HTTPS_ONLY',
        'dfs.namenode.https-address': '127.0.0.1:19971',
        'dfs.datanode.https.address': '127.0.0.1:19965',
        'dfs.datanode.http.internal-proxy.port': '19969',
        'dfs.datanode.address': '127.0.0.1:19966',
        'dfs.datanode.ipc.address': '127.0.0.1:19967',
        'dfs.datanode.hostname': 'localhost',
        'dfs.client.use.datanode.hostname': 'false',
        'dfs.namenode.fs-limits.min-block-size': '16384',
        'dfs.blocksize': '65536',
        'dfs.checksum.type': 'CRC32C',
        'dfs.datanode.max.transfer.threads': '16',
        'dfs.client.socket-timeout': '10000',
        'dfs.datanode.socket.write.timeout': '10000',
        'dfs.datanode.socket.reuse.keepalive': '5000',
        'dfs.datanode.prisena.gss.development.enabled': 'true',
        'dfs.datanode.prisena.gss.bind.ipv4': '127.0.0.1',
        'dfs.datanode.prisena.gss.port': '19968',
        'dfs.datanode.prisena.gss.principal': 'dn/localhost@' + REALM,
        'dfs.datanode.prisena.gss.handshake.read.timeout.ms': '10000',
        'dfs.domain.socket.path': '',
        'dfs.client.read.shortcircuit': 'false',
        'dfs.client.domain.socket.data.traffic': 'false',
    }
    result.append(write_xml(CONF / 'core-site.xml', core))
    result.append(write_xml(CONF / 'hdfs-site.xml', hdfs))
    store = str(STATE / 'localhost.p12')
    result.append(write_xml(CONF / 'ssl-server.xml', {
        'ssl.server.keystore.location': store,
        'ssl.server.keystore.password': tls_password,
        'ssl.server.keystore.keypassword': tls_password,
        'ssl.server.keystore.type': 'PKCS12',
        'ssl.server.truststore.location': store,
        'ssl.server.truststore.password': tls_password,
        'ssl.server.truststore.type': 'PKCS12',
    }))
    result.append(write_xml(CONF / 'ssl-client.xml', {
        'ssl.client.truststore.location': store,
        'ssl.client.truststore.password': tls_password,
        'ssl.client.truststore.type': 'PKCS12',
    }))
    return result
