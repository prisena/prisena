#!/usr/bin/env python3
"""HD16 disposable-fixture executor. Importing this module performs no I/O."""
import hashlib
import fcntl
import importlib.util
import json
from pathlib import Path
import re
import sys

TARGETS = ('oracle.parquet', 'oracle-copy')
MUTATIONS = ('append', 'truncate-regrow', 'overwrite', 'recreate-aba', 'concat')
BARRIERS = ('after_initial_observation', 'between_ranges', 'before_final_fence')
ORACLE_SHA = '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
ORACLE_BYTES = 346300
CONTENT_KEYS = ('fileId', 'length', 'mtime', 'blocks')
RESTORED_KEYS = ('path', 'length', 'mtime', 'atime', 'owner', 'group', 'perm',
                 'replication', 'blockSize', 'underConstruction', 'lastBlockComplete',
                 'bytes', 'sha256')


class StageFError(Exception):
    pass


def require(ok, message):
    if not ok:
        raise StageFError(message)


def owned_root(run_id):
    require(isinstance(run_id, str) and re.fullmatch(r'[A-Za-z0-9._-]{1,80}', run_id),
            'invalid-fixture-run-id')
    return '/acceptance/alice/hd16-owned-' + hashlib.sha256(run_id.encode()).hexdigest()[:24]


def changes(before, after, keys):
    return {k: {'before': before[k], 'after': after[k]}
            for k in keys if before[k] != after[k]}


def parse_witness(text):
    files = [line.split('\t') for line in text.splitlines() if line.startswith('file\t')]
    require(len(files) == 1 and len(files[0]) == 15, 'witness-file-shape')
    f = files[0]
    result = dict(zip(('path', 'fileId', 'length', 'mtime', 'atime', 'owner', 'group', 'perm',
                       'replication', 'blockSize', 'underConstruction', 'lastBlockComplete',
                       'bytes', 'sha256'), f[1:]))
    for k in ('fileId', 'length', 'mtime', 'atime', 'replication', 'blockSize', 'bytes'):
        result[k] = int(result[k])
    for k in ('underConstruction', 'lastBlockComplete'):
        require(result[k] in ('true', 'false'), 'witness-bool')
        result[k] = result[k] == 'true'
    result['blocks'] = []
    for line in text.splitlines():
        if line.startswith('block\t'):
            b = line.split('\t')
            require(len(b) == 7 and b[6] in ('true', 'false'), 'witness-block-shape')
            result['blocks'].append(dict(poolId=b[1], blockId=int(b[2]),
                generationStamp=int(b[3]), offset=int(b[4]), length=int(b[5]),
                corrupt=b[6] == 'true'))
    require(result['bytes'] == result['length'], 'witness-length')
    require(0 < result['fileId'] and 0 <= result['length'] <= ORACLE_BYTES + 65536
            and re.fullmatch(r'[0-9a-f]{64}', result['sha256']), 'witness-values')
    require(not result['underConstruction'] and result['lastBlockComplete'], 'witness-not-closed')
    require(all(not b['corrupt'] for b in result['blocks']), 'witness-corrupt')
    require(sum(b['length'] for b in result['blocks']) == result['length'], 'witness-vector-length')
    offset = 0
    for block in result['blocks']:
        require(block['offset'] == offset and block['length'] > 0 and block['poolId']
                and block['generationStamp'] >= 0, 'witness-vector-continuity')
        offset += block['length']
    return result


class Executor:
    """Injected adapter permits safety/transaction tests without processes."""
    def __init__(self, adapter):
        self.a = adapter
        self.profile = adapter.profile()
        require(self.profile.get('profile') == 'read', 'stage-f-requires-read-profile')
        self.run_id = self.profile.get('runId')
        self.root = owned_root(self.run_id)

    def state(self):
        s = self.a.load()
        require(isinstance(s, dict) and s.get('schema') == 'hd16-owned-v1'
                and s.get('runId') == self.run_id and s.get('root') == self.root
                and s.get('target') in TARGETS, 'owned-record-mismatch')
        return s

    def call(self, s, command, *args):
        fact = self.a.call(command, self.root, s['target'], self.run_id, *args)
        require(fact.get('path') == self.root + '/' + s['target'], 'witness-path-mismatch')
        return fact

    def prepare(self, target):
        require(target in TARGETS, 'target-not-whitelisted')
        require(self.a.load() is None, 'owned-record-already-exists')
        s = dict(schema='hd16-owned-v1', runId=self.run_id, root=self.root, target=target,
                 phase='preparing', baseline=None, history=[])
        self.a.save(s)
        try:
            baseline = self.call(s, 'prepare')
            require((baseline['bytes'], baseline['sha256']) == (ORACLE_BYTES, ORACLE_SHA),
                    'baseline-oracle-differs')
            s.update(baseline=baseline, originalBaseline=baseline, phase='baseline')
        except Exception as error:
            s.update(phase='prepare_failed', error=str(error))
            self.a.save(s)
            raise
        self.a.save(s)
        return dict(status='prepared', fixtureOnly=True, nativeAccepted=False, **s)

    def witness(self):
        return self.call(self.state(), 'witness')

    def mutate(self, operation):
        require(operation in MUTATIONS, 'mutation-not-whitelisted')
        s = self.state()
        require(s['phase'] == 'baseline' and s['baseline'], 'restore-required-before-mutation')
        before = self.call(s, 'witness')
        require(not changes(s['baseline'], before, CONTENT_KEYS + ('sha256',)),
                'baseline-drift-before-mutation')
        s.update(phase='mutating', pending=operation)
        self.a.save(s)
        report = dict(operation=operation, before=before, after=None, completed=False,
                      status='mutation_failed', fixtureOnly=True, nativeAccepted=False)
        try:
            report['after'] = self.call(s, operation)
            report['witnessChanges'] = changes(before, report['after'], CONTENT_KEYS)
            require(report['witnessChanges'], 'mutation-did-not-change-content-witness')
            report.update(completed=True, status='mutated')
        except Exception as error:
            report['error'] = str(error)
            try:
                report['after'] = self.call(s, 'witness')
            except Exception as observation_error:
                report['observationError'] = str(observation_error)
        s.update(phase='restore_required')
        s['history'].append(report)
        self.a.save(s)
        return report

    def restore(self):
        s = self.state()
        b = s.get('originalBaseline')
        require(b is not None, 'prepare-failed-without-baseline-manual-recovery-required')
        s['phase'] = 'restoring'
        self.a.save(s)
        report = dict(status='restore_failed', restored=False, fixtureOnly=True,
                      nativeAccepted=False)
        try:
            after = self.call(s, 'restore', b['perm'], b['owner'], b['group'],
                              str(b['replication']), str(b['mtime']), str(b['atime']))
            difference = changes(b, after, RESTORED_KEYS)
            report.update(after=after, remainingDifferences=difference,
                          identityDifferences=changes(b, after, ('fileId', 'blocks')))
            require(not difference, 'baseline-filefacts-or-content-not-restored')
            report.update(status='restored', restored=True)
            s['currentBaseline'] = after
            s['phase'] = 'restored'
        except Exception as error:
            report['error'] = str(error)
            s['phase'] = 'restore_failed'
        s['history'].append(report)
        self.a.save(s)
        return report

    def next_case(self):
        s = self.state()
        require(s['phase'] == 'restored', 'successful-restore-required')
        current = self.call(s, 'witness')
        require(not changes(s['currentBaseline'], current, CONTENT_KEYS + ('sha256',)),
                'restored-file-drift')
        s.update(baseline=current, phase='baseline')
        self.a.save(s)
        return dict(status='next_case_prepared', baseline=current, nativeAccepted=False)


class ContainerAdapter:
    def __init__(self, packet):
        spec = importlib.util.spec_from_file_location('hd8_fixture', '/input/container/fixture.py')
        self.f = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.f)
        self.packet = packet
        self.record = self.f.OBS / 'hd16-owned.json'

    def profile(self):
        return self.f.profile()

    def load(self):
        return self.f.load_json(self.record) if self.record.exists() else None

    def save(self, value):
        self.f.save_json(self.record, value)

    def call(self, command, root, target, run_id, *args):
        cp = [str(self.f.CONF / 'client'), str(self.packet / 'classes')] + self.f.classpath()
        argv = self.f.java_args('tool', 'prisena.acceptance.AcceptanceStageF', '384m', cp)
        code, out = self.f.capture(argv + [command, root, target, run_id, *args],
                                  self.f.java_env(), 180, self.f.LOGS / 'hd16-tool.err')
        require(code == 0, 'owned-java-' + command + '-exit-' + str(code))
        return parse_witness(out)


def dn_bytes(text, fixture):
    result = {}
    for line in text.splitlines():
        trace = fixture.DN_TRACE.search(line)
        count = re.search(r'(?:^|[ ,])bytes: (\d+)', line)
        if not trace or not count:
            continue
        read = trace.group('op') == 'HDFS_READ'
        client = trace.group('dest' if read else 'src')
        port = trace.group('srcport' if read else 'destport')
        key = (trace.group('op'), fixture.ip_class(client), port)
        entry = result.setdefault(key, dict(operation=key[0], origin=key[1],
            dataNodePort=port, calls=0, bytes=0, maximumCallBytes=0))
        n = int(count.group(1))
        entry.update(calls=entry['calls'] + 1, bytes=entry['bytes'] + n,
                     maximumCallBytes=max(entry['maximumCallBytes'], n))
    return [result[key] for key in sorted(result)]


def activity(adapter, labels):
    require(len(labels) == 2 and all(re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]{0,63}', x)
                                    for x in labels), 'activity-mark-labels')
    f = adapter.f
    first, second = (f.load_json(f.OBS / (label + '.json')) for label in labels)
    report = f.diff_marks(*labels)
    text = f.read_slice(f.WATCHED_LOGS['dn'], first['offsetsAfter']['dn'],
                        second['offsetsBefore']['dn'])
    report.update(dataNodeBytes=dn_bytes(text, f), nativeAccepted=False,
                  note='Fixture Java hash/mutation reads are internal, not application Reader reads.')
    return report


def control_lock(fixture, function):
    # Share the original fixture lock, but never wait behind service/switch work.
    with open(fixture.RUN / 'ctl.lock', 'a+') as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise StageFError('fixture-control-busy-explicit-retry-required') from error
        return function()


def main(argv):
    require(argv, 'stage-f-command-required')
    packet = Path(__file__).resolve().parent
    adapter = ContainerAdapter(packet)
    executor = Executor(adapter)
    command, *rest = argv
    if command == 'install':
        require(not rest, 'install-arguments')
        classes = packet / 'classes'
        classes.mkdir(exist_ok=True)
        code = adapter.f.run([adapter.f.JAVAC, '-cp', ':'.join(adapter.f.classpath()),
            '-d', str(classes), str(packet / 'AcceptanceStageF.java')],
            adapter.f.java_env(), 120, log=adapter.f.LOGS / 'hd16-javac.log')
        require(code == 0, 'hd16-javac-failed')
        result = dict(status='installed', runId=executor.run_id, root=executor.root,
                      serviceRestarted=False, nativeAccepted=False)
    else:
        def execute():
            if command == 'activity':
                return activity(adapter, rest)
            if command == 'prepare':
                require(len(rest) == 1, 'prepare-requires-target-name')
                return executor.prepare(rest[0])
            require(not rest, 'unexpected-arguments')
            if command in MUTATIONS:
                return executor.mutate(command)
            require(command in ('witness', 'restore', 'next-case', 'state'), 'unknown-stage-f-command')
            return {'witness': executor.witness, 'restore': executor.restore,
                    'next-case': executor.next_case, 'state': executor.state}[command]()
        result = control_lock(adapter.f, execute)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))
    return 1 if result.get('status') in ('mutation_failed', 'restore_failed') else 0


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except Exception as error:
        print(json.dumps(dict(status='failed', error=str(error), nativeAccepted=False)))
        sys.exit(2)

