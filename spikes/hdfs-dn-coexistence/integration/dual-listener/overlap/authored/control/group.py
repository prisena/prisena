"""Four fixed owned reader children; no entry point or import-time operations.

The admitted overlap_codec module owns the one Refusal/check implementation.
Reader owners never enter H.live; their actual records share children.records.
"""
import os
from pathlib import Path
import signal
import stat
import subprocess
import time

from overlap_codec import check

ROLES = ('stock-1', 'stock-2', 'gss-1', 'gss-2')
MAX_STDOUT = 16384
MAX_STDERR = 4194304
MAX_LINE = 4096


class OwnedReaders:
    def __init__(self, children, state):
        self.children = children
        self.state = Path(state)
        self.owners = {}
        self.registered = False
        self.go_started_at = None
        self.group_deadline = None
        for role in ROLES:
            record = {'role':role, 'started':False, 'actualWaitReturned':False,
                'exitCode':None, 'timedOut':False, 'killSent':False,
                'normalStopPipeSent':False, 'privateStdinBytes':0,
                'commands':[], 'observedMarkers':[], 'stdinCloseAttempted':False,
                'stdinCloseReturned':False, 'pipeCloseUncertain':False}
            self.owners[role] = {'process':None, 'record':record,
                'stdout':self.state/(role+'.stdout'), 'stderr':self.state/(role+'.stderr'),
                'service':False, 'phase':'registered', 'markerOffset':0, 'markerTail':b''}

    def start_all(self, specs):
        check(not self.registered and isinstance(specs,dict) and set(specs) == set(ROLES),
              'exact-four-reader-specifications-required')
        for role in ROLES:
            spec = specs[role]
            check(isinstance(spec,dict) and set(spec) == {'arguments','environment'},
                  'fixed-reader-launch-specification')
            args, env = spec['arguments'], spec['environment']
            check(isinstance(args,list) and 5 <= len(args) <= 128
                  and all(isinstance(v,str) and 0 < len(v.encode('utf-8')) <= 65536 for v in args)
                  and sum(len(v.encode('utf-8')) for v in args) <= 131072
                  and args[-1] == role, 'bounded-five-tail-reader-arguments-required')
            check(all(Path(args[index]).is_absolute() for index in (-5,-4,-2)),
                  'absolute-oracle-source-keytab-paths-required')
            check(isinstance(env,dict) and 1 <= len(env) <= 64
                  and all(isinstance(k,str) and 0 < len(k) <= 128 and isinstance(v,str)
                          and len(v.encode('utf-8')) <= 4096 for k,v in env.items()),
                  'bounded-explicit-reader-environment-required')
        # All four records exist in the combined ledger before the first Popen.
        for role in ROLES:
            self.children.records.append(self.owners[role]['record'])
        self.registered = True
        for role in ROLES:
            owner = self.owners[role]
            with owner['stdout'].open('xb') as out, owner['stderr'].open('xb') as err:
                os.chmod(owner['stdout'],0o600)
                os.chmod(owner['stderr'],0o600)
                # Save the handle before record updates or context-manager closes.
                owner['process'] = subprocess.Popen(specs[role]['arguments'],
                    env=specs[role]['environment'], cwd=self.state, stdin=subprocess.PIPE,
                    stdout=out, stderr=err, start_new_session=True, bufsize=0)
                process = owner['process']
                owner['record'].update(started=True,pid=process.pid,processGroup=process.pid)
                owner['phase'] = 'started'
        return self.owners

    def _bounds(self):
        self.children.bounds()
        for owner in self.owners.values():
            for stream, maximum in (('stdout',MAX_STDOUT),('stderr',MAX_STDERR)):
                path = owner[stream]
                if path.exists():
                    info = path.lstat()
                    check(stat.S_ISREG(info.st_mode) and not path.is_symlink()
                          and stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= maximum,
                          'bounded-private-reader-log-required')
                    if stream == 'stdout':
                        with path.open('rb') as source:
                            raw = source.read(MAX_STDOUT+1)
                        check(len(raw) <= MAX_STDOUT
                              and all(len(line) <= MAX_LINE for line in raw.split(b'\n')),
                              'reader-output-file-or-line-bound')

    def _poll_markers(self):
        self._bounds()
        for role in ROLES:
            owner = self.owners[role]
            if owner['process'] is None:
                continue
            check(owner['stdout'].stat().st_size >= owner['markerOffset'],
                  'reader-stdout-truncation-refused')
            with owner['stdout'].open('rb') as stream:
                stream.seek(owner['markerOffset'])
                raw = stream.read(8192)
            owner['markerOffset'] += len(raw)
            lines = (owner['markerTail']+raw).split(b'\n')
            owner['markerTail'] = lines.pop()
            check(len(owner['markerTail']) <= MAX_LINE, 'reader-output-line-bound')
            for line in lines:
                check(len(line) <= MAX_LINE, 'reader-output-line-bound')
                if line == b'READY':
                    check(owner['phase'] == 'started', 'reader-ready-phase-order')
                    owner['phase'] = 'ready'
                    owner['record']['observedMarkers'].append('READY')
                elif line == b'READ_HELD':
                    check(owner['phase'] == 'go-returned', 'reader-held-phase-order')
                    owner['phase'] = 'held'
                    owner['record']['observedMarkers'].append('READ_HELD')
        self._bounds()

    def _all_alive(self):
        return all(self.owners[r]['process'] is not None
                   and self.owners[r]['process'].poll() is None for r in ROLES)

    def _await(self, phase, deadline):
        for _ in range(6000):
            check(time.monotonic() < deadline, 'four-reader-marker-deadline')
            self._poll_markers()
            check(time.monotonic() < deadline, 'four-reader-marker-deadline')
            check(self._all_alive(), 'reader-exited-before-group-marker')
            if all(self.owners[r]['phase'] == phase for r in ROLES):
                return
            time.sleep(0.005)
        check(False,'four-reader-marker-poll-limit')

    def await_ready(self, seconds=30):
        check(self.registered and self.go_started_at is None and type(seconds) is int and seconds == 30,
              'fixed-pre-go-ready-budget-required')
        check(all(self.owners[r]['record']['started'] for r in ROLES),
              'all-four-started-before-ready-await')
        self._await('ready',time.monotonic()+seconds)

    def _command(self, owner, command):
        check(command in ('GO','FINISH') and owner['process'] is not None,
              'fixed-owned-reader-command-required')
        record = owner['record']
        check(not any(v['command'] == command for v in record['commands']),
              'reader-command-attempt-cannot-repeat')
        raw = (command+'\n').encode('ascii')
        event = {'command':command, 'attempted':True, 'requestedBytes':len(raw),
                 'writeReturned':False, 'bytesReturned':None}
        record['commands'].append(event)  # Attempt precedes the actual write.
        returned = owner['process'].stdin.write(raw)
        event['writeReturned'] = True
        if type(returned) is int:
            event['bytesReturned'] = returned
            if 0 <= returned <= len(raw):
                record['privateStdinBytes'] += returned
        check(type(returned) is int and returned == len(raw), 'reader-command-write-incomplete')
        if command == 'GO':
            owner['phase'] = 'go-returned'
        else:
            owner['phase'] = 'finish-returned'
            self._close_stdin(owner)

    def _close_stdin(self, owner):
        record = owner['record']
        if record['stdinCloseAttempted']:
            return  # An uncertain actual close is retained, never retried.
        record['stdinCloseAttempted'] = True
        try:
            owner['process'].stdin.close()
        except BaseException:
            record['pipeCloseUncertain'] = True
            raise
        record['stdinCloseReturned'] = True

    def go_all(self):
        check(self.go_started_at is None and self._all_alive()
              and all(self.owners[r]['phase'] == 'ready' for r in ROLES),
              'all-four-ready-before-common-go')
        self.go_started_at = time.monotonic()
        self.group_deadline = self.go_started_at+2
        for role in ROLES:
            check(time.monotonic() < self.group_deadline, 'common-go-dispatch-deadline')
            self._command(self.owners[role],'GO')
        check(time.monotonic() < self.group_deadline, 'common-go-dispatch-deadline')
        return self.group_deadline

    def await_held(self, deadline):
        check(self.group_deadline is not None and deadline == self.group_deadline,
              'exact-common-group-deadline-required')
        self._await('held',deadline)

    def held_alive(self):
        return bool(self.group_deadline is not None and self._all_alive()
            and all(self.owners[r]['phase'] == 'held'
                    and not any(v['command'] == 'FINISH' for v in self.owners[r]['record']['commands'])
                    for r in ROLES))

    def finish_all(self, deadline):
        """Root calls only after both actual group censuses have passed."""
        check(deadline == self.group_deadline and self.held_alive(),
              'four-held-readers-required-before-finish')
        for role in ROLES:
            check(time.monotonic() < deadline, 'group-finish-dispatch-deadline')
            self._command(self.owners[role],'FINISH')
        check(time.monotonic() < deadline, 'group-finish-dispatch-deadline')

    def wait_all(self, seconds=10):
        check(type(seconds) is int and seconds == 10, 'fixed-reader-wait-budget-required')
        deadline = time.monotonic()+seconds
        for role in ROLES:
            owner = self.owners[role]
            check(owner['process'] is not None, 'actual-reader-owner-required')
            if not owner['record']['actualWaitReturned']:
                check(time.monotonic() < deadline, 'reader-group-wait-deadline')
                self.children.wait(owner,max(0.001,deadline-time.monotonic()))
        self._bounds()
        return all(self.owners[r]['record']['actualWaitReturned'] for r in ROLES)

    def settle_failure(self):
        """Known nominal withdrawal/close only; never send another GO."""
        first_error = None
        for role in ROLES:
            owner = self.owners[role]
            if owner['process'] is None:
                continue
            try:
                if owner['process'].poll() is not None:
                    if not owner['record']['actualWaitReturned']:
                        self.children.wait(owner,1)
                    continue
                commands = {v['command']:v for v in owner['record']['commands']}
                if 'FINISH' in commands:
                    # No further command follows a known or uncertain FINISH.
                    # Its independently owned EOF/close is attempted at most once.
                    self._close_stdin(owner)
                elif 'GO' in commands:
                    event = commands['GO']
                    if event['writeReturned'] and event['bytesReturned'] == 3:
                        self._command(owner,'FINISH')
                    else:
                        self._close_stdin(owner)
                elif owner['phase'] == 'ready':
                    self._command(owner,'FINISH')  # Clean pre-GO withdrawal.
                else:
                    self._close_stdin(owner)  # Immediate EOF before GO.
            except BaseException as error:
                if first_error is None:
                    first_error = error
        if first_error is not None:
            raise first_error

    def retire_all(self):
        """Actually reap every started owner, even if a collector blocks H.wait."""
        first_error = None
        for role in ROLES:
            owner = self.owners[role]
            process, record = owner['process'], owner['record']
            if process is None:
                continue
            try:
                if not record['actualWaitReturned']:
                    try:
                        self.children.wait(owner,5)
                    except BaseException as error:
                        if first_error is None:
                            first_error = error
                        if process.poll() is None:
                            record['forcedTermination'] = True
                            os.killpg(process.pid,signal.SIGTERM)
                        try:
                            self.children.wait(owner,5)
                        except BaseException as error:
                            if first_error is None:
                                first_error = error
                            if process.poll() is None:
                                record['killSent'] = True
                                os.killpg(process.pid,signal.SIGKILL)
            except BaseException as error:
                if first_error is None:
                    first_error = error
            finally:
                # H.wait performs bounds before Popen.wait. Its collector failure
                # must not prevent this independently owned actual final reap.
                if not record['actualWaitReturned']:
                    try:
                        code = process.wait(timeout=5)
                        record.update(actualWaitReturned=True,exitCode=code)
                    except BaseException as error:
                        if isinstance(error,subprocess.TimeoutExpired):
                            record['timedOut'] = True
                        if first_error is None:
                            first_error = error
                # This separate close owner runs even after a failed final wait.
                # An earlier unknown close remains sticky and is never retried.
                try:
                    self._close_stdin(owner)
                except BaseException as error:
                    if first_error is None:
                        first_error = error
        if first_error is not None:
            raise first_error
        return all(not self.owners[r]['record']['started']
                   or self.owners[r]['record']['actualWaitReturned'] for r in ROLES)
