#!/usr/bin/env python3
"""Deterministic, offline assertions over the sealed task776 evidence, not a replay."""
import argparse
from datetime import datetime
import hashlib
import json
from pathlib import Path

SEALED = {
 'cleanup-receipt.json': 'd0b7f38eef660f152afab0e3812cc635a00dc14b3471bbe7168bfed65d6dca74',
 'invalid-token-validation-witness.json': '0d1745778850d641ce6f09243db48a05ebf18b48dd71f1a6463e5bbefb1a9f19',
 'native-matrix.json': 'e2cba36207cf3e3da062b1bd523468274bfb0093872fa5d36d7ba8a032dc17a3',
 'runtime-cohort.json': '7ff1b12191185be9cd75264b1d3083508a23163f6693ba2d94aa9eabd2fb43a0',
 'server-build.json': '354b5f250b0d610a406cc064cd388e41eaa95965d0d374f425a84f6bbd045c3e',
 'server-compile-cohort.json': '9dd531c9d2f12f344beeaaba875fc3c0d8930aa9d4dc2a5a118fd34d61aafdb7',
 'server-observations.json': '6ba3c476f8ae51eb259492d2a504f01c24ea7e34bc80b31b0280b1332a1f368e',
 'stock-control.json': '79dd2c022d8f1218048f106177b96f0f67c378807161bf78204eb30c4b8b01d9',
}
BINARY = '3c31a4578950fbef982e3da4fbe1aa3b3bd23aec6557d5e69ba9407bf2692a2b'


def require(ok, message):
    if not ok:
        raise ValueError(message)


def event(case, name):
    found = [e for e in case['events'] if e['event'] == name]
    require(len(found) == 1, case.get('name', 'stock') + ': expected exactly one ' + name)
    return found[0]


def forbidden_success(case):
    require(not any(e['event'] == 'operationSucceeded' for e in case['events']), 'negative operation succeeded')
    require(case['exitCode'] == 2, 'negative exit code')
    t = event(case, 'hostChildTerminal')
    require(t['exitCode'] == 2 and t['success'] is False and t['credentialBytesLogged'] is False, 'negative terminal')


def protection(case, count, major):
    e = event(case, 'actualProtectionEvidence')
    require(len(e['contexts']) == count and e['protectedRecordFailureMajor'] == major, 'context count/GSS major')
    for c in e['contexts']:
        require(c['actualGssEnctype'] == 20 and c['flags'] == 318, 'actual GSS enctype/flags')
        service = {'NameNode': 'nn', 'DataNode': 'dn'}[c['leg']]
        require(c['acceptor'] == service + '/localhost@PRISENA.GSS.PROOF', 'actual service identity')
        require(c['initiator'] == case.get('identity', 'reader') + '@PRISENA.GSS.PROOF', 'actual peer identity')
    require(sum(c['leg'] == 'NameNode' for c in e['contexts']) == 1, 'one NN context')
    require(e['sourceQuiescenceProven'] is False and e['jobAccountZeroProven'] is False and e['applicationAcceptance'] is False,
            'process/task counters must not become account-zero or application proof')
    return e


def verify(directory, rejected_path):
    records = {}
    for name, expected in SEALED.items():
        content = (directory / name).read_bytes()
        require(hashlib.sha256(content).hexdigest() == expected, 'sealed byte hash changed: ' + name)
        records[name] = json.loads(content)
    matrix = records['native-matrix.json']['matrix']
    require(matrix['binarySha256'] == BINARY, 'final binary cohort')
    cases = {c['name']: c for c in matrix['cases']}
    expected = ['reader-positive', 'permission-denied', 'tamper-nn', 'tamper-dn', 'replay-nn', 'replay-dn', 'invalid-block-token', 'expired-service-ticket']
    require(list(cases) == expected and len(matrix['cases']) == 8, 'exact eight-case matrix')
    for name, c in cases.items():
        require(c['confined'] is True and c['finishedUnix'] >= c['startedUnix'], 'case confinement/time')
        if name != 'expired-service-ticket':
            imported = event(c, 'workerCredentialImported')
            require(imported['environmentCount'] == 0 and imported['serviceOnlyInventory'] is True and imported['explicitSealedProfile'] is True,
                    'service-only empty-environment import')
            require(imported['ticketSessionEnctypes'] == [20,20] and imported['actualFourLaneWorkerProtocolProven'] is False and imported['applicationAcceptance'] is False,
                    'import enctypes/scope')
        if name != 'reader-positive':
            forbidden_success(c)
    positive = cases['reader-positive']
    require(positive['exitCode'] == 0 and event(positive, 'hostChildTerminal')['success'] is True, 'positive terminal')
    r = event(positive, 'operationSucceeded')['result']
    require(r['oracleEqual'] is True and r['returnedBytes'] == 108 and r['rangeCount'] == 4, 'range oracle')
    require(r['actualWireSourceBytesAccounted'] is False and r['fullFileStagingFallback'] is False, 'range accounting scope')
    p = protection(positive, 7, 0)
    require(p['encryptedWrapRecords'] > 0 and p['authenticatedEncryptedUnwrapRecords'] > 0, 'actual privacy records')
    protection(cases['permission-denied'], 1, 0)
    require(event(cases['permission-denied'], 'operationRejected')['error']['class'] == 'AccessControlException', 'permission rejection')
    for name, count, major in [('tamper-nn',1,393216),('tamper-dn',2,393216),('replay-nn',1,2),('replay-dn',2,2),('invalid-block-token',2,0)]:
        protection(cases[name], count, major)
        event(cases[name], 'operationRejected')
    expired = cases['expired-service-ticket']
    e = event(expired, 'workerCredentialImportRejected')
    require(e['code'] == 6 and e['stage'] == 4 and expired['finishedUnix'] >= e['detail'] > expired['startedUnix'], 'actual ticket expiry')
    require(not any(e['event'] in ['workerCredentialImported','actualProtectionEvidence'] for e in expired['events']), 'expiry rejected before GSS')
    obs = records['server-observations.json']['records']
    short = obs['shortreader-maxlife45.json']['record']
    require(short['maxLifeSeconds'] == 45 and short['keyMetadataUnchanged'] is True, 'short lifetime without key rotation')
    witness = records['invalid-token-validation-witness.json']
    require(witness['authenticatedBlockOpResponseStatusObserved'] is False, 'source-bound witness is not wire status')
    invalid = cases['invalid-block-token']
    for w in witness['matchingServerEvents']:
        require(invalid['startedUnix'] <= w['timestampUnix'] <= invalid['finishedUnix'] and w['operation'] == 'READ_BLOCK' and w['incorrectTokenPasswordTemplate'] is True, 'token WARN window/template')
    w = witness['unmodifiedClassWitness']
    build = records['server-build.json']
    require(w['classSha256'] == build['unmodifiedTokenAuthorizationClasses'][w['classResource']]['sha256'], 'historical class-resource witness')
    require(w['classSha256'] == '55c4f9418cdb4fafece5a606a1b2a1f824daa6df4376a26273d8f8a920fe14d2' and w['jarSha256'] == 'd4521ec634ad4dec8cb6d9a0f187763854191eccb6763eccc642df90e9940982' and w['classSha256'] != w['jarSha256'], 'class/JAR hash distinction')
    require(build['sourcePatchSha256'] == 'ff02e74dd95a3a3b532d28e2210c4ab7a2b9a7a56245b997f9a7e67c05f7e61e' and build['patchJarSha256'] == '8af4ebf0e1ab376309046c7084ea9817a7f6c492860a61ae5a96f6abbab8829a', 'historical server source/artifact cohort')
    stock = records['stock-control.json']['record']
    require(stock['binarySha256'] == BINARY, 'stock uses exact final native binary')
    forbidden_success(stock); protection(stock, 1, 0)
    require(event(stock, 'operationRejected')['error']['kind'] == 'DataTransferError', 'stock refusal category')
    cleanup = records['cleanup-receipt.json']
    date = lambda s: datetime.fromisoformat(s.replace('Z','+00:00'))
    deadline = date(cleanup['originalDeadlineUtc'])
    ended = date(cleanup['terminalState']['FinishedAt'])
    require(deadline < ended < date(cleanup['completedAtUtc']), 'cleanup is later than lease and timeout drain')
    require(cleanup['terminalState']['ExitCode'] == 124 and cleanup['deadlineExtended'] is False, 'bounded timeout/unchanged lease')
    require(cleanup['ownershipLabelsVerified'] is True and cleanup['containerVolumeNetworkAbsenceVerified'] is True and cleanup['privateDockerConfigRemoved'] is True and cleanup['remainingCredentialFilenameMatches'] == [] and cleanup['globalPruneOrUnrelatedTargetDeletion'] is False, 'owned cleanup receipt')
    require(max([c['finishedUnix'] for c in cases.values()] + [stock['finishedUnix']]) < ended.timestamp(), 'all cases terminal before service exit')
    rejected = json.loads(rejected_path.read_text())
    require(rejected['binarySha256'] != BINARY and rejected['applicationAcceptance'] is False, 'rejected first cohort is separate')
    old = {c['name']: c for c in rejected['cases']}
    for name, major in [('tamper-nn',393216),('replay-nn',2)]:
        c = old[name]
        require(c['exitCode'] == 0 and event(c, 'hostChildTerminal')['success'] is True, 'retain rejected retry success')
        event(c, 'operationSucceeded')
        require(event(c, 'actualProtectionEvidence')['protectedRecordFailureMajor'] == major, 'retain first actual GSS failure')
    require(rejected['sourceSha256']['client/vendor/hdfs-native/src/security/proof.rs'] != matrix['sourceSha256']['client/vendor/hdfs-native/src/security/proof.rs'], 'retry terminal fix has distinct source')
    return {'sealedFiles': len(SEALED), 'finalCases': len(cases), 'rejectedFirstNnFalseSuccesses': 2,
            'cleanupAfterLease': True, 'sourceQuiescenceProven': False, 'jobAccountZeroProven': False,
            'applicationAcceptance': False, 'scope': 'offline evidence consistency only; no service or native replay'}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--evidence', type=Path, default=Path(__file__).resolve().parent / 'evidence')
    parser.add_argument('--rejected-first', type=Path, default=Path(__file__).resolve().parents[1] / 'evidence/rejected-first-matrix.json')
    args = parser.parse_args()
    print(json.dumps(verify(args.evidence, args.rejected_first), sort_keys=True))


if __name__ == '__main__':
    main()
