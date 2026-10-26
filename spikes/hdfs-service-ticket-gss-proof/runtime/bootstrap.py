import os, pathlib, secrets, subprocess, xml.etree.ElementTree as ET, shutil
root=pathlib.Path('/proof')
root.mkdir(parents=True,exist_ok=True)
root.chmod(0o755)
if (root/'bootstrapped').exists():
    raise SystemExit('Refusing to reformat an existing proof state')
for name in ['config','secrets','export','host-export','logs','pids','namenode','datanode','control']:
    (root/name).mkdir(parents=True,exist_ok=True)
(root/'secrets').chmod(0o700)
(root/'config'/'krb5.conf').write_text('''[libdefaults]
 default_realm = PRISENA.GSS.PROOF
 dns_lookup_kdc = false
 dns_lookup_realm = false
 dns_canonicalize_hostname = false
 rdns = false
 qualify_shortname = ""
 udp_preference_limit = 1
 ticket_lifetime = 10m
 forwardable = false
 proxiable = false
 renewable = false
 allow_weak_crypto = false
 permitted_enctypes = aes256-cts-hmac-sha384-192 aes128-cts-hmac-sha256-128
 default_tkt_enctypes = aes256-cts-hmac-sha384-192 aes128-cts-hmac-sha256-128
 default_tgs_enctypes = aes256-cts-hmac-sha384-192 aes128-cts-hmac-sha256-128
[realms]
 PRISENA.GSS.PROOF = {
  kdc = localhost:61188
 }
[domain_realm]
 localhost = PRISENA.GSS.PROOF
''')
(root/'config'/'kdc.conf').write_text('''[kdcdefaults]
 kdc_ports = 61188
 kdc_tcp_ports = 61188
[realms]
 PRISENA.GSS.PROOF = {
  database_name = /proof/secrets/principal
  key_stash_file = /proof/secrets/stash
  acl_file = /proof/secrets/kadm5.acl
  max_life = 1h
  max_renewable_life = 1h
  default_principal_flags = +preauth,-forwardable,-proxiable,-renewable
  supported_enctypes = aes256-cts-hmac-sha384-192:normal aes128-cts-hmac-sha256-128:normal
 }
[logging]
 kdc = FILE:/proof/logs/kdc-events.log
''')
(root/'secrets'/'kadm5.acl').write_text('')
env=dict(os.environ,KRB5_CONFIG=str(root/'config'/'krb5.conf'),KRB5_KDC_PROFILE=str(root/'config'/'kdc.conf'))
def run(args,**kwargs):
    result=subprocess.run(args,env=env,text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,**kwargs)
    if result.returncode: raise RuntimeError(str(args[0])+': '+result.stdout)
    return result.stdout
master=secrets.token_urlsafe(40)
run(['kdb5_util','create','-r','PRISENA.GSS.PROOF','-s','-k','aes256-cts-hmac-sha384-192'],input=master+'\n'+master+'\n')
def kadmin(query):
    return run(['kadmin.local','-r','PRISENA.GSS.PROOF','-q',query])
for name in ['nn/localhost','dn/localhost','HTTP/localhost','hadoop','reader','denied','shortreader','invalid','wrong/localhost']:
    kadmin('addprinc -randkey -e aes256-cts-hmac-sha384-192:normal,aes128-cts-hmac-sha256-128:normal '+name+'@PRISENA.GSS.PROOF')
    target=name.split('/')[0]+'.keytab'
    kadmin('ktadd -norandkey -k /proof/export/'+target+' '+name+'@PRISENA.GSS.PROOF')
kadmin('modprinc -maxlife 45seconds shortreader@PRISENA.GSS.PROOF')
shutil.copyfile(root/'export'/'invalid.keytab',root/'export'/'invalid-stale.keytab')
kadmin('cpw -randkey -e aes256-cts-hmac-sha384-192:normal,aes128-cts-hmac-sha256-128:normal invalid@PRISENA.GSS.PROOF')
for name in ['nn','dn','HTTP']:
    shutil.copyfile(root/'export'/(name+'.keytab'),root/'config'/(name+'.keytab'))
tls=secrets.token_urlsafe(32)
(root/'secrets'/'tls-password').write_text(tls+'\n')
run(['keytool','-genkeypair','-alias','localhost','-dname','CN=localhost','-ext','SAN=dns:localhost,ip:127.0.0.1','-keyalg','RSA','-keysize','2048','-validity','7','-storetype','PKCS12','-keystore','/proof/config/localhost.p12','-storepass:file','/proof/secrets/tls-password','-keypass:file','/proof/secrets/tls-password','-noprompt'])
def xml(name,props):
    c=ET.Element('configuration')
    for key,val in props.items():
        p=ET.SubElement(c,'property')
        ET.SubElement(p,'name').text=key
        ET.SubElement(p,'value').text=str(val)
    ET.indent(c)
    ET.ElementTree(c).write(root/'config'/name,encoding='unicode',xml_declaration=True)
xml('core-site.xml',{
 'fs.defaultFS':'hdfs://localhost:19100',
 'hadoop.security.authentication':'kerberos',
 'hadoop.security.authorization':'true',
 'hadoop.rpc.protection':'privacy',
 'hadoop.security.secret-manager.key-generator.algorithm':'HmacSHA256',
 'hadoop.security.secret-manager.key-length':'256',
 'hadoop.http.max.threads':'32',
 'hadoop.security.auth_to_local':'RULE:[2:$1@$0](nn@PRISENA.GSS.PROOF)s/.*/hadoop/\nRULE:[2:$1@$0](dn@PRISENA.GSS.PROOF)s/.*/hadoop/\nDEFAULT',
 'hadoop.ssl.server.conf':'ssl-server.xml',
 'hadoop.ssl.client.conf':'ssl-client.xml',
})
xml('hdfs-site.xml',{
 'dfs.namenode.rpc-address':'localhost:19100',
 'dfs.namenode.rpc-bind-host':'0.0.0.0',
 'dfs.namenode.name.dir':'file:///proof/namenode',
 'dfs.datanode.data.dir':'file:///proof/datanode',
 'dfs.datanode.data.dir.perm':'700',
 'dfs.replication':'1',
 'dfs.namenode.kerberos.principal':'nn/localhost@PRISENA.GSS.PROOF',
 'dfs.namenode.keytab.file':'/proof/config/nn.keytab',
 'dfs.datanode.kerberos.principal':'dn/localhost@PRISENA.GSS.PROOF',
 'dfs.datanode.keytab.file':'/proof/config/dn.keytab',
 'dfs.web.authentication.kerberos.principal':'HTTP/localhost@PRISENA.GSS.PROOF',
 'dfs.web.authentication.kerberos.keytab':'/proof/config/HTTP.keytab',
 'dfs.namenode.kerberos.internal.spnego.principal':'HTTP/localhost@PRISENA.GSS.PROOF',
 'dfs.block.access.token.enable':'true',
 'dfs.data.transfer.protection':'privacy',
 'dfs.encrypt.data.transfer':'false',
 'dfs.encrypt.data.transfer.cipher.suites':'',
 'dfs.http.policy':'HTTPS_ONLY',
 'dfs.namenode.https-address':'0.0.0.0:19971',
 'dfs.datanode.https.address':'0.0.0.0:19965',
 'dfs.datanode.address':'0.0.0.0:19966',
 'dfs.datanode.ipc.address':'0.0.0.0:19967',
 'dfs.datanode.hostname':'localhost',
 'dfs.client.use.datanode.hostname':'true',
 'dfs.webhdfs.enabled':'false',
 'dfs.namenode.fs-limits.min-block-size':'16384',
 'dfs.blocksize':'65536',
})
xml('ssl-server.xml',{
 'ssl.server.keystore.location':'/proof/config/localhost.p12',
 'ssl.server.keystore.password':tls,
 'ssl.server.keystore.keypassword':tls,
 'ssl.server.keystore.type':'PKCS12',
 'ssl.server.truststore.location':'/proof/config/localhost.p12',
 'ssl.server.truststore.password':tls,
 'ssl.server.truststore.type':'PKCS12',
})
xml('ssl-client.xml',{
 'ssl.client.truststore.location':'/proof/config/localhost.p12',
 'ssl.client.truststore.password':tls,
 'ssl.client.truststore.type':'PKCS12',
})
(root/'config'/'hadoop-env.sh').write_text('export JAVA_HOME=/usr/lib/jvm/temurin-17-jdk\n')
# Discover the pinned base's actual Java home rather than assume a distro path.
java_home=pathlib.Path(shutil.which('java')).resolve().parent.parent
(root/'config'/'hadoop-env.sh').write_text('export JAVA_HOME='+str(java_home)+'\n')
for folder in ['config','logs','pids','namenode','datanode']:
    for p in [root/folder,*(root/folder).rglob('*')]:
        os.chown(p,1001,100)
        p.chmod(0o700 if p.is_dir() else 0o600)
(root/'config').chmod(0o755)
# Export only synthetic client material for the host harness, never the KDC DB.
shutil.copyfile(root/'config'/'krb5.conf',root/'export'/'krb5.conf')
for name,target in [('hadoop','admin'),('reader','reader'),('denied','denied'),('shortreader','shortreader'),('invalid-stale','invalid-stale')]:
    shutil.copyfile(root/'export'/(name+'.keytab'),root/'host-export'/(target+'.keytab'))
shutil.copyfile(root/'config'/'krb5.conf',root/'host-export'/'krb5-host.conf')
worker_profile=(root/'config'/'krb5.conf').read_text().replace('kdc = localhost:61188','kdc = 127.0.0.1:9')
(root/'host-export'/'krb5-worker.conf').write_text(worker_profile)
for folder in ['export','host-export']:
    (root/folder).chmod(0o700)
    for p in (root/folder).iterdir(): p.chmod(0o600)
# Sanitized principal/enctype inventory only, never key bytes.
summary=[]
for principal in ['K/M','krbtgt/PRISENA.GSS.PROOF','nn/localhost','dn/localhost','HTTP/localhost','hadoop','reader','denied']:
    info=kadmin('getprinc '+principal+'@PRISENA.GSS.PROOF')
    summary.extend(line for line in info.splitlines() if line.startswith(('Principal:','Number of keys:','Key:','Maximum ticket life:','Attributes:')))
(root/'logs'/'principal-enctypes.txt').write_text('\n'.join(summary)+'\n')
(root/'control'/'realm').write_text('PRISENA.GSS.PROOF\n')
(root/'bootstrapped').write_text('PRISENA.GSS.PROOF synthetic proof only\n')
