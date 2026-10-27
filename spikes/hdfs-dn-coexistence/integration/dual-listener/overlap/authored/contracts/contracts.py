"""Fixed source-only leaf contracts for one excluded finite overlap fixture.

Callers must actually wait the owned child before parse_leaf reads its private
closed output file. No target module, process, log or credential is accessed at
import. Controllers must admit these exact bytes and their own codec before
installing the two own modules under their fixed names; no ambient loader/pyc.
"""
import re

from overlap_codec import (Refusal, check, read_file, decoded, fields, integer,
                           boolean, identifier, bounded_tree)

STOCK_ROLES = ('stock-1', 'stock-2')
GSS_ROLES = ('gss-1', 'gss-2')
STOCK_PREFIX = b'PRISENA_OVERLAP_STOCK '
GSS_PREFIX = b'PRISENA_OVERLAP_GSS '
PRIVATE_LOG_MAX = 16 * 1024 * 1024
RESULT_LINE_MAX = 4096
LONG_MIN = -(2 ** 63)
LONG_MAX = 2 ** 63 - 1

STOCK_FIELDS = (
    'schema', 'role', 'passed', 'localOracleValidated', 'loginReturned',
    'mainThreadSubjectActionObserved', 'closedFileObserved', 'sixBlockShapeObserved',
    'readyBarrierReported', 'goReceived', 'earlyWithdrawn', 'inputOpenReturned',
    'readReturned', 'oracleMatched', 'readHeldBarrierReported', 'finishReceived',
    'controlEofReceived', 'logicalReadBytes', 'initialPosition', 'positionAfterRead',
    'firstBlockName', 'inputCloseAttempted', 'inputCloseReturned', 'inputCloseUncertain',
    'filesystemCloseAttempted', 'filesystemCloseReturned', 'filesystemCloseUncertain',
    'logoutAttempted', 'logoutReturned', 'logoutUncertain', 'hierarchyCloseSkipped',
    'uncertainOwnerRetained', 'loginCreationUncertain', 'filesystemCreationUncertain',
    'inputCreationUncertain', 'stage', 'failureStage', 'failureClass',
    'fourEstablishedMixedPeersAfterValidReadsObserved', 'ordinaryTcpReuseQualified',
    'actualNn20Qualified', 'fullAuthenticationQualified', 'fullSourceNativeClosureQualified',
    'fundingQualified', 'readerCredentialBoundaryQualified', 'applicationAcceptance',
)
GSS_FIELDS = (
    'schema', 'role', 'mode', 'passed', 'cleanlyWithdrawn', 'localOracleValidated',
    'loginReturned', 'closedFileObserved', 'sixBlockShapeObserved', 'blocks',
    'firstBlockName', 'readyReported', 'goReceived', 'earlyWithdrawn',
    'commandBytesConsumed', 'gssSessionOwnerSaved', 'gssSessionConstructionUncertain',
    'gssOpenAttempted', 'gssOpenReturned', 'gssNegotiated', 'readReturned', 'oracleMatched',
    'logicalReadOffset', 'logicalReadBytes', 'heldReported', 'finishReceived',
    'controlEofObserved', 'gssRangeReads', 'gssBlockReads', 'gssAckWrites', 'gssPackets',
    'gssChecksumChunks', 'gssWraps', 'gssUnwraps', 'maxReceivedToken',
    'gssFinishAttempted', 'gssCleanEof', 'gssCloseAttempted', 'gssCloseReturned',
    'gssCloseUncertain', 'filesystemCloseAttempted', 'filesystemCloseReturned',
    'filesystemCloseUncertain', 'logoutAttempted', 'logoutReturned', 'logoutUncertain',
    'hierarchyCloseSkipped', 'uncertainOwnerRetained', 'loginCreationUncertain',
    'filesystemCreationUncertain', 'stage', 'failureStage', 'failureClass',
    'lastServerAckConsumptionQualified', 'fourEstablishedMixedPeersAfterValidReadsObserved',
    'transportQualified', 'actualNn20Qualified', 'fullAuthenticationQualified',
    'fullSourceNativeClosureQualified', 'fundingQualified', 'readerCredentialBoundaryQualified',
    'applicationAcceptance',
)
STOCK_STAGES = (
    'arguments', 'explicit-keytab-login', 'filesystem-create', 'closed-file-witness',
    'ready-barrier', 'start-command', 'input-open', 'positioned-read',
    'read-held-barrier', 'finish-command', 'input-close', 'filesystem-close', 'logout',
    'public-read-and-close-complete', 'early-withdrawal-and-close-complete',
)
GSS_STAGES = (
    'arguments', 'ready', 'gss-session-create', 'gss-open', 'one-valid-gss-read',
    'read-held', 'gss-finish', 'gss-close', 'filesystem-create', 'closed-file-witness',
    'filesystem-close', 'explicit-keytab-login', 'logout',
    'one-valid-read-and-close-complete', 'early-withdrawn-complete',
)
STOCK_QUALIFICATIONS = (
    'fourEstablishedMixedPeersAfterValidReadsObserved', 'ordinaryTcpReuseQualified',
    'actualNn20Qualified', 'fullAuthenticationQualified', 'fullSourceNativeClosureQualified',
    'fundingQualified', 'readerCredentialBoundaryQualified', 'applicationAcceptance',
)
GSS_QUALIFICATIONS = (
    'lastServerAckConsumptionQualified', 'fourEstablishedMixedPeersAfterValidReadsObserved',
    'transportQualified', 'actualNn20Qualified', 'fullAuthenticationQualified',
    'fullSourceNativeClosureQualified', 'fundingQualified', 'readerCredentialBoundaryQualified',
    'applicationAcceptance',
)
STOCK_STRINGS = ('schema', 'role', 'firstBlockName', 'stage', 'failureStage', 'failureClass')
STOCK_INTEGERS = ('logicalReadBytes', 'initialPosition', 'positionAfterRead')
GSS_STRINGS = ('schema', 'role', 'mode', 'firstBlockName', 'stage', 'failureStage', 'failureClass')
GSS_INTEGER_BOUNDS = {
    'blocks': (0, 6), 'commandBytesConsumed': (0, 11), 'logicalReadOffset': (-1, 17),
    'logicalReadBytes': (0, 1025), 'gssRangeReads': (0, 1), 'gssBlockReads': (0, 1),
    'gssAckWrites': (0, 1), 'gssPackets': (0, 512), 'gssChecksumChunks': (0, 128),
    'gssWraps': (0, 4096), 'gssUnwraps': (0, 4096), 'maxReceivedToken': (0, 512),
}


def _block_name(value):
    check(type(value) is str and len(value) <= 24, 'leaf-block-name-required')
    if value:
        check(re.fullmatch(r'blk_-?(?:0|[1-9][0-9]{0,18})', value) is not None,
              'leaf-block-name-required')
        number = int(value[4:])
        integer(number, LONG_MIN, LONG_MAX)
        check(value == 'blk_' + str(number), 'leaf-canonical-block-name-required')


def _common(value, role, required, strings, integers, stages, qualifications):
    bounded_tree(value)
    fields(value, required)
    check(value['role'] == role, 'leaf-role-echo-differs')
    for name in required:
        if name in strings:
            check(type(value[name]) is str, 'leaf-string-required')
        elif name not in integers:
            boolean(value[name])
    identifier(value['stage'], 64)
    check(value['stage'] in stages and value['failureStage'] in ('',) + stages,
          'leaf-fixed-stage-required')
    if value['failureStage']:
        identifier(value['failureStage'], 64)
    check(re.fullmatch(r'[A-Za-z0-9_.$]{0,256}', value['failureClass']) is not None,
          'leaf-fixed-failure-class-required')
    check(bool(value['failureClass']) == bool(value['failureStage']),
          'leaf-failure-class-stage-incoherent')
    check(not value['failureClass'] or not value['passed'], 'leaf-failed-success-refused')
    _block_name(value['firstBlockName'])
    check(all(value[name] is False for name in qualifications),
          'leaf-qualification-must-remain-false')
    check(not value['loginReturned'] or value['localOracleValidated'],
          'leaf-login-oracle-incoherent')
    check(not value['loginCreationUncertain'] or
          value['localOracleValidated'] and not value['loginReturned'],
          'leaf-login-creation-incoherent')
    check(not value['closedFileObserved'] or value['loginReturned'],
          'leaf-closed-file-login-incoherent')
    check(not value['sixBlockShapeObserved'] or value['closedFileObserved'],
          'leaf-closed-block-shape-incoherent')
    check(not value['oracleMatched'] or value['readReturned'], 'leaf-oracle-read-incoherent')
    check(not value['hierarchyCloseSkipped'] or value['uncertainOwnerRetained'],
          'leaf-skipped-owner-not-retained')
    check(not value['uncertainOwnerRetained'] or bool(value['failureClass']),
          'leaf-uncertain-owner-failure-required')
    check(not value['logoutAttempted'] or value['filesystemCloseReturned'],
          'leaf-logout-filesystem-incoherent')
    _close(value, 'filesystemCloseAttempted', 'filesystemCloseReturned', 'filesystemCloseUncertain')
    _close(value, 'logoutAttempted', 'logoutReturned', 'logoutUncertain')


def _close(value, attempted, returned, uncertain):
    check(not value[returned] or value[attempted], 'leaf-close-return-without-attempt')
    check(not value[uncertain] or value[attempted] and value['uncertainOwnerRetained'],
          'leaf-close-uncertainty-incoherent')
    check(not value[attempted] or value[returned] != value[uncertain],
          'leaf-close-settlement-required')
    check(not (value[returned] and value[uncertain]), 'leaf-close-return-uncertainty-conflict')


def _stock(value, role):
    _common(value, role, STOCK_FIELDS, STOCK_STRINGS, STOCK_INTEGERS,
            STOCK_STAGES, STOCK_QUALIFICATIONS)
    check(value['schema'] == 'prisena-overlap-stock-v1', 'leaf-stock-schema-differs')
    integer(value['logicalReadBytes'], 0, 65536)
    integer(value['initialPosition'], LONG_MIN, LONG_MAX)
    integer(value['positionAfterRead'], LONG_MIN, LONG_MAX)
    check(value['logicalReadBytes'] == (65536 if value['readReturned'] else 0),
          'leaf-stock-logical-bytes-incoherent')
    check(value['closedFileObserved'] == value['sixBlockShapeObserved']
          == bool(value['firstBlockName']), 'leaf-stock-block-witness-incoherent')
    check(not value['mainThreadSubjectActionObserved'] or value['loginReturned'],
          'leaf-stock-main-subject-login-incoherent')
    check(not value['closedFileObserved'] or value['mainThreadSubjectActionObserved'],
          'leaf-stock-main-subject-witness-required')
    check(not value['readyBarrierReported'] or value['sixBlockShapeObserved'],
          'leaf-stock-ready-witness-required')
    check(not value['goReceived'] or value['readyBarrierReported'] and not value['earlyWithdrawn'],
          'leaf-stock-go-ready-incoherent')
    check(not value['inputOpenReturned'] or value['goReceived'], 'leaf-stock-open-before-go')
    check(not value['readReturned'] or value['inputOpenReturned'] and value['initialPosition'] == 0,
          'leaf-stock-read-open-position-incoherent')
    check(value['positionAfterRead'] == -1 or value['oracleMatched'],
          'leaf-stock-position-without-oracle')
    check(value['inputOpenReturned'] or value['initialPosition'] == value['positionAfterRead'] == -1,
          'leaf-stock-unopened-position-incoherent')
    check(not value['readHeldBarrierReported'] or value['oracleMatched']
          and value['initialPosition'] == value['positionAfterRead'] == 0,
          'leaf-stock-held-read-position-required')
    check(not value['finishReceived'] or value['readyBarrierReported'],
          'leaf-stock-finish-before-ready')
    check(not (value['goReceived'] and value['finishReceived']) or value['readHeldBarrierReported'],
          'leaf-stock-finish-before-held')
    check(not value['controlEofReceived'] or value['readyBarrierReported'],
          'leaf-stock-eof-before-ready')
    check(not (value['goReceived'] and value['controlEofReceived']) or value['finishReceived'],
          'leaf-stock-post-go-eof-without-finish')
    _close(value, 'inputCloseAttempted', 'inputCloseReturned', 'inputCloseUncertain')
    check(not value['inputCloseAttempted'] or value['inputOpenReturned'],
          'leaf-stock-close-unopened-input')
    check(not value['inputCreationUncertain'] or value['goReceived']
          and not value['inputOpenReturned'] and value['hierarchyCloseSkipped'],
          'leaf-stock-input-creation-incoherent')
    check(not value['filesystemCreationUncertain'] or value['mainThreadSubjectActionObserved']
          and value['hierarchyCloseSkipped'] and not value['filesystemCloseAttempted'],
          'leaf-stock-filesystem-creation-incoherent')
    check(not value['filesystemCloseAttempted'] or not (value['filesystemCreationUncertain']
          or value['inputCreationUncertain'] or value['inputCloseUncertain']),
          'leaf-stock-hierarchy-close-retry-refused')
    if value['earlyWithdrawn']:
        check(value['controlEofReceived'] and value['readyBarrierReported']
              and not any(value[name] for name in (
                  'passed', 'goReceived', 'inputOpenReturned', 'readReturned', 'oracleMatched',
                  'readHeldBarrierReported', 'inputCloseAttempted', 'inputCloseReturned',
                  'inputCreationUncertain'))
              and value['initialPosition'] == value['positionAfterRead'] == -1,
              'leaf-stock-early-withdrawal-incoherent')
    prepared_closed = (not value['failureClass'] and not value['uncertainOwnerRetained']
        and all(value[name] for name in (
            'localOracleValidated', 'loginReturned', 'mainThreadSubjectActionObserved',
            'closedFileObserved', 'sixBlockShapeObserved', 'readyBarrierReported',
            'filesystemCloseReturned', 'logoutReturned')))
    success = (prepared_closed and not value['earlyWithdrawn'] and all(value[name] for name in (
        'goReceived', 'inputOpenReturned', 'readReturned', 'oracleMatched',
        'readHeldBarrierReported', 'finishReceived', 'controlEofReceived', 'inputCloseReturned'))
        and value['initialPosition'] == value['positionAfterRead'] == 0)
    withdrawal = (prepared_closed and value['earlyWithdrawn'] and value['controlEofReceived']
        and not any(value[name] for name in ('goReceived', 'inputOpenReturned', 'readReturned',
            'oracleMatched', 'readHeldBarrierReported', 'inputCloseAttempted'))
        and value['initialPosition'] == value['positionAfterRead'] == -1)
    check(value['passed'] == success, 'leaf-stock-success-predicate-differs')
    check((value['stage'] == 'public-read-and-close-complete') == success,
          'leaf-stock-success-stage-differs')
    check((value['stage'] == 'early-withdrawal-and-close-complete') == withdrawal,
          'leaf-stock-withdrawal-stage-differs')


def _gss(value, role):
    _common(value, role, GSS_FIELDS, GSS_STRINGS, GSS_INTEGER_BOUNDS,
            GSS_STAGES, GSS_QUALIFICATIONS)
    check(value['schema'] == 'prisena-overlap-gss-v1' and value['mode'] == 'gss',
          'leaf-gss-schema-mode-differs')
    for name, limits in GSS_INTEGER_BOUNDS.items():
        integer(value[name], *limits)
    check(value['blocks'] == (6 if value['closedFileObserved'] else 0),
          'leaf-gss-block-count-incoherent')
    check(value['sixBlockShapeObserved'] == bool(value['firstBlockName']),
          'leaf-gss-block-name-shape-incoherent')
    check(not value['readyReported'] or value['sixBlockShapeObserved'],
          'leaf-gss-ready-witness-required')
    check(not value['goReceived'] or value['readyReported'] and not value['earlyWithdrawn']
          and value['commandBytesConsumed'] >= 3, 'leaf-gss-go-ready-incoherent')
    check(value['logicalReadOffset'] == (17 if value['readReturned'] else -1)
          and value['logicalReadBytes'] == (1025 if value['readReturned'] else 0),
          'leaf-gss-logical-range-incoherent')
    check(value['gssRangeReads'] == int(value['oracleMatched']),
          'leaf-gss-oracle-range-count-incoherent')
    check(value['gssBlockReads'] == value['gssAckWrites'], 'leaf-gss-block-status-count-incoherent')
    check(not value['gssSessionOwnerSaved'] or value['goReceived'] and value['gssCloseAttempted'],
          'leaf-gss-session-owner-incoherent')
    check(not value['gssSessionConstructionUncertain'] or value['goReceived']
          and not value['gssSessionOwnerSaved'] and value['hierarchyCloseSkipped'],
          'leaf-gss-session-construction-incoherent')
    check(not value['gssOpenAttempted'] or value['gssSessionOwnerSaved'],
          'leaf-gss-open-owner-required')
    check(not value['gssOpenReturned'] or value['gssOpenAttempted'],
          'leaf-gss-open-return-without-attempt')
    check(value['gssOpenReturned'] == value['gssNegotiated'],
          'leaf-gss-open-negotiation-incoherent')
    check(not value['readReturned'] or value['gssOpenReturned']
          and value['gssBlockReads'] == value['gssAckWrites'] == 1,
          'leaf-gss-read-return-status-incoherent')
    check(not value['heldReported'] or value['oracleMatched'] and value['gssRangeReads'] == 1,
          'leaf-gss-held-oracle-required')
    check(not value['finishReceived'] or value['readyReported'] and value['controlEofObserved'],
          'leaf-gss-finish-eof-incoherent')
    check(not (value['goReceived'] and value['finishReceived']) or value['heldReported'],
          'leaf-gss-finish-before-held')
    check(not value['gssFinishAttempted'] or value['heldReported'] and value['finishReceived'],
          'leaf-gss-finish-without-control')
    check(not value['gssCleanEof'] or value['gssFinishAttempted'], 'leaf-gss-eof-without-finish')
    _close(value, 'gssCloseAttempted', 'gssCloseReturned', 'gssCloseUncertain')
    check(not value['gssCloseAttempted'] or value['gssSessionOwnerSaved'],
          'leaf-gss-close-owner-required')
    check((value['gssUnwraps'] > 0) == (value['maxReceivedToken'] > 0),
          'leaf-gss-token-unwrap-incoherent')
    if not value['gssSessionOwnerSaved']:
        check(not any(value[name] for name in ('gssOpenAttempted', 'gssOpenReturned',
            'gssNegotiated', 'readReturned', 'oracleMatched', 'heldReported',
            'gssFinishAttempted', 'gssCleanEof', 'gssCloseAttempted', 'gssCloseReturned'))
            and all(value[name] == 0 for name in ('gssRangeReads', 'gssBlockReads',
                'gssAckWrites', 'gssPackets', 'gssChecksumChunks', 'gssWraps',
                'gssUnwraps', 'maxReceivedToken')), 'leaf-gss-no-owner-transfer-incoherent')
    check(not value['filesystemCreationUncertain'] or value['loginReturned']
          and value['hierarchyCloseSkipped'] and not value['filesystemCloseAttempted'],
          'leaf-gss-filesystem-creation-incoherent')
    check(not value['filesystemCloseAttempted'] or not (value['filesystemCreationUncertain']
          or value['gssSessionConstructionUncertain'] or value['gssCloseUncertain']),
          'leaf-gss-hierarchy-close-retry-refused')
    if value['earlyWithdrawn']:
        check(value['readyReported'] and value['controlEofObserved']
              and not value['goReceived'] and not value['gssSessionOwnerSaved']
              and not value['gssSessionConstructionUncertain']
              and value['commandBytesConsumed'] in (0, 7)
              and value['finishReceived'] == (value['commandBytesConsumed'] == 7),
              'leaf-gss-early-withdrawal-incoherent')
    retired = (not value['failureClass'] and not value['uncertainOwnerRetained']
        and value['loginReturned'] and not any(value[name] for name in (
            'loginCreationUncertain', 'filesystemCreationUncertain',
            'gssSessionConstructionUncertain', 'gssCloseUncertain',
            'filesystemCloseUncertain', 'logoutUncertain', 'hierarchyCloseSkipped'))
        and all(value[name] for name in ('filesystemCloseAttempted', 'filesystemCloseReturned',
            'logoutAttempted', 'logoutReturned')))
    prepared = (all(value[name] for name in ('localOracleValidated', 'closedFileObserved',
        'sixBlockShapeObserved', 'readyReported')) and value['blocks'] == 6)
    success = (retired and prepared and not value['earlyWithdrawn']
        and all(value[name] for name in ('goReceived', 'gssSessionOwnerSaved',
            'gssOpenAttempted', 'gssOpenReturned', 'gssNegotiated', 'readReturned', 'oracleMatched',
            'heldReported', 'finishReceived', 'controlEofObserved', 'gssFinishAttempted',
            'gssCleanEof', 'gssCloseAttempted', 'gssCloseReturned'))
        and value['commandBytesConsumed'] == 10
        and value['gssRangeReads'] == value['gssBlockReads'] == value['gssAckWrites'] == 1
        and 2 <= value['gssPackets'] <= 512 and 1 <= value['gssChecksumChunks'] <= 128
        and 1 <= value['gssWraps'] <= 4096 and 1 <= value['gssUnwraps'] <= 4096
        and 1 <= value['maxReceivedToken'] <= 512)
    withdrawal = (retired and prepared and value['earlyWithdrawn'] and value['controlEofObserved']
        and not any(value[name] for name in ('goReceived', 'gssSessionOwnerSaved',
            'gssOpenAttempted', 'gssOpenReturned', 'gssNegotiated', 'readReturned', 'oracleMatched',
            'heldReported', 'gssFinishAttempted', 'gssCloseAttempted', 'gssCloseReturned'))
        and value['commandBytesConsumed'] in (0, 7))
    check(value['passed'] == success and value['cleanlyWithdrawn'] == withdrawal,
          'leaf-gss-success-withdrawal-predicate-differs')
    check((value['stage'] == 'one-valid-read-and-close-complete') == success,
          'leaf-gss-success-stage-differs')
    check((value['stage'] == 'early-withdrawn-complete') == withdrawal,
          'leaf-gss-withdrawal-stage-differs')


def validate_leaf(value, role, require_success=False):
    """Return the same exact leaf dict after fixed admission; never project fields."""
    boolean(require_success)
    check(type(role) is str and role in STOCK_ROLES + GSS_ROLES, 'fixed-leaf-role-required')
    if role in STOCK_ROLES:
        _stock(value, role)
    else:
        _gss(value, role)
    check(not require_success or value['passed'] is True, 'leaf-primary-success-required')
    return value


def parse_leaf(path, role, require_success=False):
    """Read one waited child's private mode0600 output; return (dict, file_fact).

    The caller must own and actually wait this child's process before calling.
    This helper cannot infer a wait from a pathname, output marker or exit DTO.
    It exports only the validated fixed record and bounded file metadata.
    """
    boolean(require_success)
    check(type(role) is str and role in STOCK_ROLES + GSS_ROLES, 'fixed-leaf-role-required')
    expected = STOCK_PREFIX if role in STOCK_ROLES else GSS_PREFIX
    try:
        raw, fact = read_file(path, PRIVATE_LOG_MAX, 0o600)
    except OSError:
        raise Refusal('private-leaf-output-read-refused') from None
    selected = None
    found = False
    start = 0
    while start < len(raw):
        end = raw.find(b'\n', start)
        terminated = end >= 0
        if not terminated:
            end = len(raw)
        if raw.startswith(STOCK_PREFIX, start) or raw.startswith(GSS_PREFIX, start):
            check(not found and raw.startswith(expected, start),
                  'exactly-one-matching-leaf-result-required')
            check(terminated and end - start <= RESULT_LINE_MAX,
                  'bounded-terminated-leaf-result-required')
            found = True
            line = raw[start:end]
            check(all(32 <= item <= 126 for item in line), 'ascii-leaf-result-required')
            try:
                selected = decoded(line[len(expected):].decode('ascii'))
            except (UnicodeError, ValueError, RecursionError):
                raise Refusal('fixed-leaf-json-refused') from None
        if not terminated:
            break
        start = end + 1
    check(found, 'one-leaf-result-required')
    return validate_leaf(selected, role, require_success), fact
