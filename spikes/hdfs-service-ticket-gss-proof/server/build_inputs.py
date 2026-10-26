"""Bind all compiler classpath JARs, tools and invocation source bytes."""
import hashlib
import json
from pathlib import Path
import sys


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


root = Path(__file__).resolve().parent
out = Path(sys.argv[1])
cohort = Path(sys.argv[2])
d = json.loads(cohort.read_text())
assert d['image']['Id'] == 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
assert d['image']['Os'] == 'linux' and d['image']['Architecture'] == 'arm64'
entries = (out / 'classpath.txt').read_text().strip().split(':')
jars = {}
directories = []
for name in entries:
    p = Path(name)
    assert p.is_absolute() and p.exists(), name
    if p.is_file():
        assert p.suffix == '.jar', name
        jars[name] = sha(p)
    else:
        # A directory entry loads package .class files, never nested JARs implicitly.
        assert p.is_dir() and not list(p.rglob('*.class')), name
        directories.append(name)
inputs = {'compileCohort': d, 'compileCohortInputSha256': sha(cohort),
          'classpathEntries': entries, 'classpathJarsSha256': jars, 'classpathDirectoriesWithoutClassFiles': directories,
          'toolSha256': {str(p): sha(p) for p in [Path('/opt/java/openjdk/bin') / n for n in ['java','javac','jar']]},
          'invocationSourceSha256': {n: sha(root / n) for n in ['build.sh','build_inputs.py','record_build.py','verify_source.py','source-inventory.json','hadoop-3.5.0-gss.patch','tests/HandshakeFrameBounds.java']}}
(out / 'build-inputs.json').write_text(json.dumps(inputs, indent=2) + '\n')
