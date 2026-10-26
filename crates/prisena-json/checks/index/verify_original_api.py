#!/usr/bin/env python3
"""Re-run the pinned pre-change JSON source; never uses the current parser as oracle."""
import argparse,hashlib,json,subprocess,tempfile
from pathlib import Path

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rustc',required=True,help='explicit selected Rust compiler')
    args=parser.parse_args();here=Path(__file__).resolve().parent
    repo=here.parents[3];record=json.loads((here/'ORIGINAL_API_ORACLE.json').read_text())
    source=subprocess.run(['git','show',record['baselineCommit']+':'+record['baselineSourcePath']],cwd=repo,stdout=subprocess.PIPE,check=True).stdout
    assert hashlib.sha256(source).hexdigest()==record['baselineSourceSha256']
    with tempfile.TemporaryDirectory(prefix='prisena-json-original-api-') as tmp:
        tmp=Path(tmp);original=tmp/'original.rs';original.write_bytes(source)
        text=(here/'original_api_driver.rs').read_text().replace('%ORIGINAL_JSON%',str(original)).replace('%CORPUS%',str(here/'oracle_corpus.rs'))
        driver=tmp/'driver.rs';driver.write_text(text);binary=tmp/'oracle'
        subprocess.run([args.rustc,'--edition=2024',str(driver),'-o',str(binary)],check=True)
        result=subprocess.run([str(binary)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True)
    count,digest=result.stderr.decode().split()
    assert int(count)==record['cases']
    assert digest==record['fnv1a64']
    assert hashlib.sha256(result.stdout).hexdigest()==record['canonicalOutcomeSha256']
    print(f"PASS: {count} original API results/counters/offsets/checkpoints from {record['baselineSourceSha256']}")

if __name__=='__main__':main()
