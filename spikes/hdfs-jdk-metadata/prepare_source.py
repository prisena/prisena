#!/usr/bin/env python3
"""Prepare only hash-verified control/modified source copies; never build or load GSS."""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import stat

COMMIT = "20a272cada273ceeec432dc027ddb62a93304143"
STAGE = "metadata-case-after-genuine-healthy-unavailable-red"
SELECTOR = "PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1"
SELECTOR_IMPLEMENTED = True
METADATA_CASE_IMPLEMENTED = True
MODULE_PATHS = (
    "java.security.jgss/sun/security/jgss/krb5/Krb5Context.java",
    "jdk.security.jgss/com/sun/security/jgss/InquireType.java",
)
UPSTREAM_PATHS = tuple("upstream/" + p for p in MODULE_PATHS) + (
    "upstream/LICENSE", "upstream/ADDITIONAL_LICENSE_INFO", "upstream/ASSEMBLY_EXCEPTION",
)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_owned(root, relative, cap):
    path = root / relative
    for parent in path.parents:
        if parent == root:
            break
        if parent.is_symlink():
            raise ValueError("source parent symlink refused")
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o644:
        raise ValueError("owned input must be a regular0644 file")
    if info.st_size > cap:
        raise ValueError("owned input byte ceiling")
    with path.open("rb") as stream:
        data = stream.read(cap + 1)
    if len(data) != info.st_size or len(data) > cap:
        raise ValueError("owned input changed or exceeded ceiling")
    return data


def original_sources(root):
    inventory_bytes = read_owned(root, "source-inventory.json", 65536)
    inventory = json.loads(inventory_bytes)
    if inventory.get("schema") != "prisena-jdk-metadata-source-inventory-v1":
        raise ValueError("source inventory schema refused")
    origin = inventory.get("origin", {})
    if (origin.get("repository"), origin.get("commit")) != ("openjdk/jdk17u", COMMIT):
        raise ValueError("source inventory origin refused")
    entries = inventory.get("files", [])
    if len(entries) != len(UPSTREAM_PATHS) or {i["path"] for i in entries} != set(UPSTREAM_PATHS):
        raise ValueError("exact upstream input allowlist required")
    verified = {}
    for item in entries:
        data = read_owned(root, item["path"], 1048576)
        git_blob = hashlib.sha1(b"blob " + str(len(data)).encode("ascii") + b"\0" + data).hexdigest()
        if (len(data), digest(data), git_blob, item["mode"]) != (
                item["bytes"], item["sha256"], item["gitBlobSha1"], "0o644"):
            raise ValueError("original source bytes/mode/blob mismatch")
        verified[item["path"]] = data
    for path in MODULE_PATHS:
        data = verified["upstream/" + path]
        if b"DO NOT ALTER OR REMOVE COPYRIGHT NOTICES OR THIS FILE HEADER." not in data:
            raise ValueError("original Java notice absent")
    return {p: verified["upstream/" + p] for p in MODULE_PATHS}, verified, inventory_bytes


ENUM_DECLARATION = """    /**
     * Prisena prototype-only metadata selector, not an upstream or production API.
     * Appended without changing the existing enum member order or ordinals.
     *
     * <p>A supported experimental implementation returns a fresh {@code int[9]}
     * for the same actual, established Kerberos acceptor context queried here:
     * <ul>
     * <li>0: schema version, exactly 1.</li>
     * <li>1: phase, exactly 1 for GSS-established only; not SASL-ready.</li>
     * <li>2: side, exactly 1 for the checked acceptor.</li>
     * <li>3: actual selected protection-key enctype, positive.</li>
     * <li>4: actual selected key byte length, positive; no key bytes.</li>
     * <li>5: selected key role: 0 session key, 1 initiator subkey,
     *     or 2 acceptor subkey.</li>
     * <li>6: direct stored context-state flag subset described below.</li>
     * <li>7: non-acquiring effective context flag subset described below.</li>
     * <li>8: already-held delegated credential present, exactly 0 or 1.</li>
     * </ul>
     *
     * <p>The selected bit positions are delegation 0x01, mutual 0x02,
     * replay 0x04, sequence 0x08, confidentiality 0x10, integrity 0x20 and
     * anonymity 0x40. The stored subset directly observes the first six
     * completed-context booleans; it is not the complete original request
     * checksum. The effective subset couples replay and sequence when either
     * stored feature is enabled, matching this provider's public effective
     * service semantics. Its delegation bit is set if stored delegation is
     * enabled or a delegated credential is already held. The exact Kerberos
     * provider does not support anonymity, so its anonymity bit is zero.
     * Neither subset reports unrelated GSS flags or grants their authority.
     *
     * <p>A strict prototype consumer checks type, exact length/version/phase/side,
     * known roles, flag domains and cross-field coherence before requiring actual
     * enctype 20, 32-byte protection key, required effective services and absent
     * delegation. Stored bits are observational and do not introduce a separate
     * InitialToken request-bit equality policy. Actual complete identities and
     * mechanism, expiry, SASL phases and every message's protection are separate
     * checks on that same genuinely owned context. This result grants no
     * authentication, application-readiness, source or resource authority.
     *
     * <p>The metadata implementation must read provider-owned state without a
     * session-key-export inquiry, new secret copy, credential retrieval,
     * delegation probe, login/acquisition or reflective private access. It must
     * not invoke the side-effecting delegation getter. The array is independent
     * caller-owned metadata; it exposes no key, credential or context handle.
     * Its finite primitive payload is not whole-JVM allocation/funding proof.
     *
     * <p>Pre-establishment and disposed contexts refuse with {@code NO_CONTEXT}.
     * Unsupported side or unavailable/incoherent metadata refuses with
     * {@code UNAVAILABLE}; an unsupported implementation may refuse this selector.
     * The normal inquiry permission check remains in force. Adding this enum
     * member alone does not implement the provider inquiry: the enum-only
     * prototype cohort retains the original provider switch and qualifies no
     * successful metadata observation or authentication exchange.
     */
    PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1,
"""

CONTEXT_INSERTION_LINE = 1483
CONTEXT_CASE = """            case "PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1": {
                if (initiator || key == null || cipherHelper == null
                        || keySrc < SESSION_KEY
                        || keySrc > ACCEPTOR_SUBKEY) {
                    throw new GSSException(GSSException.UNAVAILABLE, -1,
                            "Prisena prototype context metadata unavailable");
                }
                final int metadataEnctype = key.getEType();
                final byte[] metadataKeyBytes = key.getBytes();
                if (metadataEnctype <= 0 || metadataKeyBytes == null
                        || metadataKeyBytes.length == 0
                        || cipherHelper.getEType() != metadataEnctype) {
                    throw new GSSException(GSSException.UNAVAILABLE, -1,
                            "Prisena prototype context metadata unavailable");
                }
                final int metadataStoredFlags = (credDelegState ? 0x01 : 0)
                        | (mutualAuthState ? 0x02 : 0)
                        | (replayDetState ? 0x04 : 0)
                        | (sequenceDetState ? 0x08 : 0)
                        | (confState ? 0x10 : 0)
                        | (integState ? 0x20 : 0);
                final int metadataDelegatedPresent = delegatedCred != null ? 1 : 0;
                final int metadataEffectiveFlags = (metadataStoredFlags & 0x33)
                        | ((metadataStoredFlags & 0x0c) != 0 ? 0x0c : 0)
                        | (metadataDelegatedPresent == 1 ? 0x01 : 0);
                return new int[] {
                    1, 1, 1, metadataEnctype, metadataKeyBytes.length,
                    keySrc, metadataStoredFlags, metadataEffectiveFlags,
                    metadataDelegatedPresent
                };
            }
"""
CONTEXT_ANCHOR = '                    throw gsse;\n                }\n        }\n        throw new GSSException(GSSException.UNAVAILABLE, -1,\n                "Inquire type not supported.");'
CONTEXT_ANCHOR_PREFIX = '                    throw gsse;\n                }\n'


def metadata_insertion(originals, modified):
    original = originals[MODULE_PATHS[0]].decode("utf-8")
    if original.count(CONTEXT_ANCHOR) != 1:
        raise ValueError("exact original context insertion anchor required")
    at = original.index(CONTEXT_ANCHOR) + len(CONTEXT_ANCHOR_PREFIX)
    if original[:at].count("\n") + 1 != CONTEXT_INSERTION_LINE:
        raise ValueError("selected original insertion line differs")
    expected = (original[:at] + CONTEXT_CASE + original[at:]).encode("utf-8")
    if modified[MODULE_PATHS[0]] != expected or CONTEXT_CASE.count("\n") != 31:
        raise ValueError("exact selected metadata insertion differs")
    return {"modulePath": MODULE_PATHS[0], "originalLine": CONTEXT_INSERTION_LINE,
            "addedLines": CONTEXT_CASE.count("\n"), "bytes": len(CONTEXT_CASE.encode("utf-8")),
            "sha256": digest(CONTEXT_CASE.encode("utf-8")),
            "originalSourceSha256": digest(originals[MODULE_PATHS[0]]),
            "modifiedSourceSha256": digest(modified[MODULE_PATHS[0]]),
            "originalPrefixSha256": digest(original[:at].encode("utf-8")),
            "originalSuffixSha256": digest(original[at:].encode("utf-8"))}


def modified_sources(originals):
    modified = dict(originals)
    context = originals[MODULE_PATHS[0]].decode("utf-8")
    if context.count(CONTEXT_ANCHOR) != 1:
        raise ValueError("exact original context insertion anchor required")
    at = context.index(CONTEXT_ANCHOR) + len(CONTEXT_ANCHOR_PREFIX)
    modified[MODULE_PATHS[0]] = (context[:at] + CONTEXT_CASE + context[at:]).encode("utf-8")
    metadata_insertion(originals, modified)
    path = MODULE_PATHS[1]
    original = originals[path].decode("utf-8")
    anchor = "    KRB5_GET_KRB_CRED,\n}"
    if original.count(anchor) != 1:
        raise ValueError("exact original enum append anchor required")
    modified[path] = original.replace(
        anchor, "    KRB5_GET_KRB_CRED,\n" + ENUM_DECLARATION + "}", 1).encode("utf-8")
    return modified


def exact_patch(originals, modified):
    parts = []
    for path in MODULE_PATHS:
        parts.extend(difflib.unified_diff(
            originals[path].decode("utf-8").splitlines(keepends=True),
            modified[path].decode("utf-8").splitlines(keepends=True),
            fromfile="a/" + path, tofile="b/" + path, n=3))
    return "".join(parts).encode("utf-8")


def changes_manifest(originals, modified, patch):
    files = []
    prepared = {}
    for path in MODULE_PATHS:
        before, after = originals[path], modified[path]
        files.append({"modulePath": path, "originalSha256": digest(before),
                      "modifiedSha256": digest(after), "originalBytes": len(before),
                      "modifiedBytes": len(after), "mode": "0o644", "changed": before != after})
        for kind, data in (("control", before), ("modified", after)):
            prepared[kind + "/" + path] = {"sha256": digest(data), "bytes": len(data), "mode": "0o644"}
    return {"schema": "prisena-jdk-metadata-source-changes-v1", "originCommit": COMMIT,
            "stage": STAGE, "selectedPrototypeSelector": SELECTOR,
            "selectorImplemented": SELECTOR_IMPLEMENTED,
            "metadataCaseImplemented": METADATA_CASE_IMPLEMENTED,
            "metadataCaseInsertion": metadata_insertion(originals, modified),
            "changedFileCount": sum(i["changed"] for i in files), "files": files,
            "patch": {"path": "controlled-source.patch", "bytes": len(patch), "sha256": digest(patch)},
            "preparedSourceFiles": prepared}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    output = args.output
    if (not output.is_absolute() or output.exists() or output.is_symlink()
            or not output.parent.is_dir() or output.parent.resolve() != output.parent):
        raise SystemExit("fresh absolute output under a direct existing parent required")
    root = Path(__file__).resolve().parent
    originals, verified, inventory_bytes = original_sources(root)
    modified = modified_sources(originals)
    if set(modified) != set(MODULE_PATHS):
        raise ValueError("exact modified-source allowlist required")
    patch = exact_patch(originals, modified)
    manifest = changes_manifest(originals, modified, patch)
    declared_bytes = read_owned(root, "source-changes.json", 65536)
    if json.loads(declared_bytes) != manifest:
        raise ValueError("generated changed-source manifest differs")
    if read_owned(root, "controlled-source.patch", 65536) != patch:
        raise ValueError("generated exact source patch differs")
    output.mkdir(mode=0o700)
    for path in MODULE_PATHS:
        for kind, data in (("control", originals[path]), ("modified", modified[path])):
            target = output / kind / path
            target.parent.mkdir(parents=True, exist_ok=True, mode=0o755)
            with target.open("xb") as stream:
                stream.write(data)
            target.chmod(0o644)
    # Retain any incomplete output on failure; never erase an unqualified partial preparation.
    for relative, data in verified.items():
        if read_owned(root, relative, 1048576) != data:
            raise ValueError("original input changed during preparation")
    actual = {str(p.relative_to(output)) for p in output.rglob("*") if p.is_file()}
    if actual != set(manifest["preparedSourceFiles"]):
        raise ValueError("unexpected prepared source output")
    for relative, item in manifest["preparedSourceFiles"].items():
        data = read_owned(output, relative, 1048576)
        if len(data) != item["bytes"] or digest(data) != item["sha256"]:
            raise ValueError("prepared source bytes differ from declared identity")
    prepared = {"schema": "prisena-jdk-metadata-preparation-v1", "originCommit": COMMIT,
                "stage": STAGE, "sourceInventorySha256": digest(inventory_bytes),
                "sourceChangesSha256": digest(declared_bytes), "exactPatchSha256": digest(patch),
                "preparedSourceFiles": manifest["preparedSourceFiles"],
                "originalSourceBytesAndModesStable": True,
                "buildOrJavaOrCredentialOrGssExecuted": False}
    with (output / "preparation-manifest.json").open("x") as stream:
        stream.write(json.dumps(prepared, indent=2) + "\n")
    (output / "preparation-manifest.json").chmod(0o644)
    print(json.dumps({"output": str(output), "stage": STAGE,
                      "preparedSourceFileCount": len(manifest["preparedSourceFiles"])}))


if __name__ == "__main__":
    main()
