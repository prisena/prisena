#!/usr/bin/env python3
"""Reconstruct one exact, isolated MIT experiment; never download implicitly."""
import hashlib
import json
import pathlib
import shutil
import sys
import tarfile

EXPECTED = '3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13'
HERE = pathlib.Path(__file__).resolve().parent

def sha(data):
    return hashlib.sha256(data).hexdigest()

def replace(root, name, old, new):
    path = root / name
    text = path.read_text()
    if text.count(old) != 1:
        raise RuntimeError(f'exact patch context mismatch: {name}: {old[:70]!r}')
    path.write_text(text.replace(old, new))

def main():
    archive, destination = map(pathlib.Path, sys.argv[1:])
    if sha(archive.read_bytes()) != EXPECTED:
        raise RuntimeError('MIT archive identity mismatch')
    if destination.exists():
        raise RuntimeError('destination must not exist')
    destination.mkdir(parents=True)
    inventory = []
    with tarfile.open(archive, 'r:gz') as handle:
        for member in handle:
            path = pathlib.PurePosixPath(member.name)
            if path.parts[0] != 'krb5-1.22.2' or '..' in path.parts or path.is_absolute():
                raise RuntimeError('unsafe archive member')
            relative = pathlib.PurePosixPath(*path.parts[1:])
            if not relative.parts:
                if not member.isdir():
                    raise RuntimeError('archive root must be a directory')
                destination.chmod(member.mode)
                inventory.append({'path': '.', 'mode': oct(member.mode), 'type': 'directory'})
                continue
            target = destination.joinpath(*relative.parts)
            record = {'path': str(relative), 'mode': oct(member.mode)}
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
                target.chmod(member.mode)
                record['type'] = 'directory'
            elif member.isfile():
                target.parent.mkdir(parents=True, exist_ok=True)
                data = handle.extractfile(member).read()
                target.write_bytes(data)
                target.chmod(member.mode)
                record.update(type='file', bytes=len(data), sha256=sha(data))
            elif member.issym():
                # No symlinks are needed by the published MIT archive.
                raise RuntimeError('unexpected archive symlink')
            else:
                raise RuntimeError('unexpected archive member type')
            inventory.append(record)
    (destination.parent / 'upstream-inventory.json').write_text(
        json.dumps({'archiveSha256': EXPECTED, 'entries': inventory}, indent=2) + '\n')
    base = 'src/lib/gssapi/krb5/'
    replace(destination, base + 'gssapiP_krb5.h',
            'typedef struct _krb5_gss_name_rec {',
            'typedef struct _krb5_gss_name_rec {\n    void *hdfs_owner;\n    krb5_context hdfs_release_context;')
    replace(destination, base + 'gssapiP_krb5.h',
            'typedef struct _krb5_gss_cred_id_rec {',
            'typedef struct _krb5_gss_cred_id_rec {\n    void *hdfs_owner;\n    krb5_context hdfs_release_context;')
    path = destination / (base + 'init_sec_context.c')
    text = path.read_text()
    start = text.index('    if (*context_handle == GSS_C_NO_CONTEXT) {\n        kerr = krb5_gss_init_context')
    end = text.index('\n    /* set up return values', start)
    text = text[:start] + '''    /* This isolated artifact admits only explicitly owned initiator objects. */
    cred = (krb5_gss_cred_id_t)claimant_cred_handle;
    if (cred == NULL || target_name == GSS_C_NO_NAME ||
        cred->hdfs_owner == NULL || cred->hdfs_release_context == NULL ||
        cred->hdfs_owner != ((krb5_gss_name_t)target_name)->hdfs_owner ||
        mech_type == GSS_C_NULL_OID || !g_OID_equal(mech_type, gss_mech_krb5) ||
        (req_flags & ~(GSS_C_MUTUAL_FLAG | GSS_C_REPLAY_FLAG |
                       GSS_C_SEQUENCE_FLAG | GSS_C_CONF_FLAG | GSS_C_INTEG_FLAG)) ||
        (exts == NULL || exts->iakerb.conv != NULL || exts->iakerb.verified)) {
        *minor_status = EACCES;
        return GSS_S_FAILURE;
    }
    if (*context_handle == GSS_C_NO_CONTEXT) {
        kerr = krb5_copy_context(cred->hdfs_release_context, &context);
        if (kerr) {
            *minor_status = kerr;
            return GSS_S_FAILURE;
        }
    } else {
        context = ((krb5_gss_ctx_id_rec *)*context_handle)->k5_context;
    }
''' + text[end:]
    old = '    krb5_flags          flags = 0;'
    assert text.count(old) == 1
    text = text.replace(old, '    krb5_flags          flags = KRB5_GC_CACHED;')
    needle = '    *out_creds = NULL;\n\n    k5_mutex_assert_locked(&cred->lock);'
    assert text.count(needle) == 1
    text = text.replace(needle, '''    *out_creds = NULL;
    if (cred->hdfs_owner == NULL || cred->impersonator != NULL ||
        cred->iakerb_mech || cred->password != NULL || cred->client_keytab != NULL ||
        cred->have_tgt || cred->default_identity)
        return EACCES;

    k5_mutex_assert_locked(&cred->lock);''')
    start = text.index('    krb5_error_code err;\n#ifndef _WIN32\n    int is_kdc;', text.index('krb5_gss_init_context ('))
    end = text.index('\n}\n', start)
    text = text[:start] + '    *ctxp = NULL;\n    return EACCES; /* No ambient profile/default credential factories. */' + text[end:]
    path.write_text(text)
    replace(destination, base + 'acquire_cred.c',
            '    *minor_status = 0;\n\n    maj = krb5_gss_validate_cred_1(minor_status, cred_handle, context);',
            '''    *minor_status = 0;
    if (cred == NULL || cred->hdfs_owner == NULL || cred->name == NULL ||
        cred->ccache == NULL || cred->usage != GSS_C_INITIATE ||
        cred->impersonator != NULL || cred->iakerb_mech || cred->default_identity ||
        cred->password != NULL || cred->client_keytab != NULL || cred->have_tgt) {
        *minor_status = EACCES;
        return GSS_S_NO_CRED;
    }

    maj = krb5_gss_validate_cred_1(minor_status, cred_handle, context);''')
    path = destination / (base + 'rel_cred.c')
    text = path.read_text()
    start = text.index('    code1 = krb5_gss_init_context(&context);')
    end = text.index('\n    k5_mutex_destroy(&cred->lock);', start)
    text = text[:start] + '''    if (*cred_handle == GSS_C_NO_CREDENTIAL) {
        *minor_status = 0;
        return GSS_S_COMPLETE;
    }
    cred = (krb5_gss_cred_id_t)*cred_handle;
    context = cred->hdfs_release_context;
    if (context == NULL || cred->hdfs_owner == NULL) {
        *minor_status = EACCES;
        return GSS_S_FAILURE;
    }
''' + text[end:]
    path.write_text(text)
    path = destination / (base + 'rel_name.c')
    text = path.read_text().replace('    krb5_error_code code;\n','')
    start = text.index('    code = krb5_gss_init_context(&context);')
    end = text.index('\n    kg_release_name(', start)
    text = text[:start] + '''    if (*input_name == GSS_C_NO_NAME) {
        *minor_status = 0;
        return GSS_S_COMPLETE;
    }
    context = ((krb5_gss_name_t)*input_name)->hdfs_release_context;
    if (context == NULL || ((krb5_gss_name_t)*input_name)->hdfs_owner == NULL) {
        *minor_status = EACCES;
        return GSS_S_FAILURE;
    }
''' + text[end:]
    path.write_text(text)
    # Selected calls retain only their bounded numeric status, never TLS error text.
    path = destination / (base + 'disp_status.c')
    text = path.read_text()
    start = text.index('#define save_error_string_nocopy')
    end = text.index('void save_error_string(', start)
    text = text[:start] + text[end:]
    for signature in ('void save_error_string(', 'void save_error_message(',
                      'void krb5_gss_save_error_info('):
        start = text.index(signature)
        body = text.index('{', start)
        depth, end = 1, body + 1
        while depth:
            depth += (text[end] == '{') - (text[end] == '}')
            end += 1
        args = {'void save_error_string(': '(void)minor_code; (void)msg;',
                'void save_error_message(': '(void)minor_code; (void)format;',
                'void krb5_gss_save_error_info(': '(void)minor_code; (void)ctx;'}[signature]
        text = text[:body] + '{ ' + args + ' }' + text[end:]
    path.write_text(text)
    for name in ('scoped_gss.c', 'scoped_gss.h'):
        shutil.copyfile(HERE / name, destination / base / name)
        (destination / base / name).chmod(0o644)
    for name in ('immutable_profile.c', 'immutable_profile.h'):
        shutil.copyfile(HERE.parent / 'profile' / name, destination / base / name)
        (destination / base / name).chmod(0o644)
    replace(destination, base + 'Makefile.in', 'SRCS = \\\n',
            'SRCS = \\\n\t$(srcdir)/scoped_gss.c \\\n\t$(srcdir)/immutable_profile.c \\\n')
    replace(destination, base + 'Makefile.in', '\nOBJS = \\\n',
            'OBJS = \\\n\t$(OUTPRE)scoped_gss.$(OBJEXT) \\\n\t$(OUTPRE)immutable_profile.$(OBJEXT) \\\n')
    replace(destination, base + 'Makefile.in', 'STLIBOBJS = \\\n',
            'STLIBOBJS = \\\n\tscoped_gss.o \\\n\timmutable_profile.o \\\n')
    exports = destination / 'src/lib/gssapi/libgssapi_krb5.exports'
    with exports.open('a') as handle:
        for name in ('pg_owner_create','pg_channel_open','pg_channel_first_step',
                     'pg_channel_close','pg_owner_close'):
            handle.write(name + '\n')
    print(json.dumps({'source': str(destination), 'originalEntries': len(inventory)}))

if __name__ == '__main__':
    main()
