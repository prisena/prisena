#!/usr/bin/env python3
"""Create only private state for a disposable networkless Java probe."""
from pathlib import Path
import tempfile

root = Path(tempfile.mkdtemp(prefix="prisena-hdfs-modern-proof-20261026.", dir="/private/tmp"))
root.chmod(0o700)
(root / "docker-config").mkdir(mode=0o700)
(root / "docker-config" / "config.json").write_text("{}\n")
(root / "output").mkdir(mode=0o700)
(root / "dummy-krb5.conf").write_text("""[libdefaults]
 default_realm = PRISENA.PROBE
 dns_lookup_kdc = false
 dns_lookup_realm = false
 rdns = false
 dns_canonicalize_hostname = false
[realms]
 PRISENA.PROBE = {
  kdc = 127.0.0.1:9
 }
""")
print(root)
