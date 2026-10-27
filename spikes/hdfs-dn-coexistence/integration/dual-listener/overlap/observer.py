"""Passive four-owner connection census; no entry point or target side effects.

The two primitives below retain their exact admitted E source span. The shared
admitted overlap_codec module supplies check and sha without global rewriting.
"""
import os
from pathlib import Path
import re
import time

from overlap_codec import check, sha

ROLES = ('stock-1', 'stock-2', 'gss-1', 'gss-2')
ROLE_ENDPOINTS = {'stock-1':'0100007F:4DFE', 'stock-2':'0100007F:4DFE',
                  'gss-1':'0100007F:4E00', 'gss-2':'0100007F:4E00'}


def fd_sockets(pid):
    check(type(pid) is int and pid > 0, 'actual-positive-pid-required')
    directory = Path('/proc')/str(pid)/'fd'
    entries = []
    with os.scandir(directory) as scan:
        for entry in scan:
            check(len(entries) < 1024, 'pid-fd-entry-limit')
            entries.append(entry.name)
    sockets = {}
    for name in entries:
        check(re.fullmatch('[0-9]{1,10}', name) is not None, 'numeric-fd-name-required')
        link = os.readlink(directory/name)
        check(len(link) <= 4096, 'fd-link-character-limit')
        match = re.fullmatch(r'socket:\[([0-9]{1,20})\]', link)
        if match:
            inode = int(match.group(1))
            check(inode > 0 and inode not in sockets, 'one-fd-per-observed-socket-required')
            sockets[inode] = int(name)
    return sockets, len(entries)


def proc_tcp(pid):
    path = Path('/proc')/str(pid)/'net/tcp'
    with path.open('rb') as stream:
        raw = stream.read(65537)
    check(len(raw) <= 65536, 'proc-tcp-byte-limit')
    lines = raw.decode('ascii').splitlines()
    check(1 <= len(lines) <= 513 and all(len(line) <= 2048 for line in lines), 'proc-tcp-row-limit')
    check('local_address' in lines[0] and 'rem_address' in lines[0] and 'inode' in lines[0],
          'proc-tcp-header-differs')
    rows = []
    for line in lines[1:]:
        fields = line.split()
        check(10 <= len(fields) <= 32 and re.fullmatch('[0-9A-F]{8}:[0-9A-F]{4}', fields[1])
              and re.fullmatch('[0-9A-F]{8}:[0-9A-F]{4}', fields[2])
              and re.fullmatch('[0-9A-F]{2}', fields[3])
              and re.fullmatch('[0-9]{1,20}', fields[9]), 'proc-tcp-fixed-fields')
        rows.append({'local':fields[1], 'remote':fields[2], 'state':fields[3], 'inode':int(fields[9])})
    return rows, {'bytes':len(raw), 'sha256':sha(raw), 'rowCount':len(rows)}


def network_namespace(pid):
    check(type(pid) is int and pid > 0, 'actual-positive-network-pid-required')
    value = os.readlink(Path('/proc')/str(pid)/'ns/net')
    check(len(value) <= 4096, 'network-namespace-link-bound')
    match = re.fullmatch(r'net:\[([1-9][0-9]{0,19})\]',value)
    check(match is not None and int(match.group(1)) <= 18446744073709551615,
          'canonical-numeric-network-namespace-required')
    return match.group(1)


def capture_group(readers, dn_owner, deadline):
    """One table must contain all four selected PID-owned reversed peers together."""
    started = time.monotonic()
    check(type(deadline) is float and started < deadline
          and readers.group_deadline is not None and deadline <= readers.group_deadline
          and deadline <= started+1, 'fixed-group-census-deadline-required')
    check(readers.held_alive() and set(readers.owners) == set(ROLES),
          'four-held-alive-readers-required')
    check(dn_owner['process'] is not None and dn_owner['record']['role'] == 'dn'
          and dn_owner['record']['started'] is True and dn_owner['process'].poll() is None,
          'actual-live-owned-datanode-required')
    dn_pid = dn_owner['process'].pid
    pids = {role:readers.owners[role]['process'].pid for role in ROLES}
    pids['dn'] = dn_pid
    check(all(type(pid) is int and pid > 0 for pid in pids.values())
          and len(set(pids.values())) == 5, 'five-distinct-owned-pids-required')
    namespaces_before = {role:network_namespace(pid) for role,pid in pids.items()}
    check(len(set(namespaces_before.values())) == 1, 'shared-network-namespace-required')
    check(time.monotonic() < deadline and readers.held_alive(), 'group-census-live-deadline')
    before = {role:fd_sockets(pid) for role,pid in pids.items()}
    check(time.monotonic() < deadline and readers.held_alive(), 'group-census-live-deadline')
    rows, metadata = proc_tcp(dn_pid)  # The one shared table for all four peers.
    after = {role:fd_sockets(pid) for role,pid in pids.items()}
    namespaces_after = {role:network_namespace(pid) for role,pid in pids.items()}
    check(before == after and namespaces_before == namespaces_after,
          'group-fd-or-network-namespace-changed')
    check(time.monotonic() < deadline and readers.held_alive()
          and dn_owner['process'].poll() is None, 'group-census-live-deadline')
    result = {}
    client_inodes, dn_inodes, client_tuples = set(), set(), set()
    dn_fds, dn_count = before['dn']
    for role in ROLES:
        client_fds, client_count = before[role]
        candidates = [row for row in rows if row['inode'] in client_fds and row['state'] == '01'
            and row['remote'] == ROLE_ENDPOINTS[role] and row['local'].startswith('0100007F:')]
        check(len(candidates) == 1, 'exact-one-held-mode-peer-per-reader')
        client = candidates[0]
        check(1 <= int(client['local'].split(':')[1],16) <= 65535,
              'positive-client-ephemeral-port-required')
        reverse = [row for row in rows if row['inode'] in dn_fds and row['state'] == '01'
            and row['local'] == client['remote'] and row['remote'] == client['local']]
        check(len(reverse) == 1, 'exact-one-dn-owned-reverse-peer-required')
        server = reverse[0]
        check(client['inode'] != server['inode'], 'distinct-reverse-endpoint-inodes-required')
        check(all(0 <= value <= 2147483647 for value in
                  (client_fds[client['inode']],dn_fds[server['inode']])), 'selected-fd-number-bound')
        client_inodes.add(client['inode'])
        dn_inodes.add(server['inode'])
        client_tuples.add((client['local'],client['remote']))
        result[role] = {
            'client':{**client,'inode':str(client['inode']),'pid':pids[role],
                      'fd':client_fds[client['inode']],'fdCount':client_count},
            'dn':{**server,'inode':str(server['inode']),'pid':dn_pid,
                  'fd':dn_fds[server['inode']],'fdCount':dn_count}}
    check(len(client_tuples) == len(client_inodes) == len(dn_inodes) == 4
          and not client_inodes & dn_inodes, 'four-distinct-mixed-reversed-peers-required')
    check(time.monotonic() < deadline and readers.held_alive(), 'group-census-live-deadline')
    return {'networkNamespaceId':namespaces_before['dn'], 'sharedTable':metadata, 'peers':result}
