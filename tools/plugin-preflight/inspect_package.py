#!/usr/bin/env python3
"""Inspect a signed native-plugin draft package without loading or installing it.

The caller provides the host's identity and an external trusted Ed25519 public key.
This draft accepts uncompressed tar only. It is not an installer or trust store.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile


MAX_ARCHIVE = 512 * 1024 * 1024
MAX_PAYLOAD = 256 * 1024 * 1024
MAX_FILE = 64 * 1024 * 1024
MAX_MANIFEST = 128 * 1024
MAX_MEMBERS = 10_000
MAX_KEY = 4096
ED25519_SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")
HEX = re.compile(r"[0-9a-f]{64}\Z")
NAME = re.compile(r"[a-z][a-z0-9_-]{0,63}\Z")
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\Z")
PATH = re.compile(r"payload/[A-Za-z0-9_][A-Za-z0-9_./-]{0,199}\Z")


class Rejected(ValueError):
    pass


def reject_duplicates(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise Rejected(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def exact_fields(obj, fields, label):
    if not isinstance(obj, dict) or set(obj) != set(fields):
        raise Rejected(f"invalid {label} fields")


def version(value):
    match = VERSION.fullmatch(value) if isinstance(value, str) and len(value) <= 32 else None
    if not match:
        raise Rejected("only stable major.minor.patch versions are accepted")
    return tuple(int(part) for part in match.groups())


def sha(value):
    if not isinstance(value, str) or not HEX.fullmatch(value):
        raise Rejected("invalid SHA-256")
    return value


def package_path(value):
    if not isinstance(value, str) or not PATH.fullmatch(value):
        raise Rejected("invalid payload path")
    if any(part in ("", ".", "..") for part in value.split("/")):
        raise Rejected("invalid payload path component")
    return value


def call_openssl(args, *, data=None):
    try:
        result = subprocess.run(
            ["openssl", *args], input=data, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, check=False, timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise Rejected("OpenSSL is unavailable or timed out") from exc
    if result.returncode:
        raise Rejected("signature or trusted key verification failed")
    return result.stdout


def verify_signature(key_bytes, manifest, signature):
    # Parse the externally supplied PEM key, then require an Ed25519 SPKI.
    der = call_openssl(["pkey", "-pubin", "-outform", "DER"], data=key_bytes)
    if len(der) != len(ED25519_SPKI_PREFIX) + 32 or not der.startswith(ED25519_SPKI_PREFIX):
        raise Rejected("trusted key is not an Ed25519 public key")
    with tempfile.TemporaryDirectory(prefix="crucible-plugin-preflight-") as temp:
        root = Path(temp)
        (root / "key.der").write_bytes(der)
        (root / "manifest").write_bytes(manifest)
        (root / "signature").write_bytes(signature)
        call_openssl([
            "pkeyutl", "-verify", "-pubin", "-keyform", "DER", "-inkey", str(root / "key.der"),
            "-rawin", "-in", str(root / "manifest"), "-sigfile", str(root / "signature"),
        ])


def read_small(source, member, limit):
    if member.size < 0 or member.size > limit:
        raise Rejected(f"file too large: {member.name}")
    source.seek(member.offset_data)
    data = source.read(member.size)
    if len(data) != member.size:
        raise Rejected(f"truncated file: {member.name}")
    return data


def raw_members(source, length):
    """Walk fixed headers without letting tarfile allocate extension payloads."""
    members = {}
    pos = 0
    while pos < length:
        source.seek(pos)
        header = source.read(min(512, length - pos))
        if not any(header):
            source.seek(pos)
            for block in iter(lambda: source.read(1024 * 1024), b""):
                if any(block):
                    raise Rejected("nonzero data after final archive entry")
            break
        if len(header) != 512:
            raise Rejected("truncated tar header")
        member = tarfile.TarInfo.frombuf(header, "utf-8", "surrogateescape")
        if member.type not in (tarfile.REGTYPE, tarfile.AREGTYPE):
            raise Rejected("extended tar headers or non-regular members are not supported")
        if len(members) >= MAX_MEMBERS or member.name in members:
            raise Rejected("too many members or duplicate member")
        if member.name not in ("manifest.json", "manifest.ed25519"):
            package_path(member.name)
        if member.size < 0 or member.size > MAX_FILE:
            raise Rejected(f"file too large: {member.name}")
        member.offset = pos
        member.offset_data = pos + 512
        pos = member.offset_data + (member.size + 511) // 512 * 512
        if pos > length:
            raise Rejected(f"truncated file: {member.name}")
        source.seek(member.offset_data + member.size)
        if any(source.read(pos - member.offset_data - member.size)):
            raise Rejected("nonzero tar padding")
        members[member.name] = member
    return members


def parse_manifest(raw, host):
    def invalid_constant(_):
        raise Rejected("non-finite JSON number")

    try:
        doc = json.loads(raw.decode("utf-8"), object_pairs_hook=reject_duplicates, parse_constant=invalid_constant)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as exc:
        raise Rejected("manifest is not valid UTF-8 JSON") from exc
    exact_fields(doc, ("format", "id", "version", "abi", "core_min", "core_max_exclusive",
                       "os", "arch", "schema_sha256", "modules", "native_library", "files"), "manifest")
    if type(doc["format"]) is not int or doc["format"] != 1:
        raise Rejected("unsupported package format")
    if not isinstance(doc["id"], str) or not NAME.fullmatch(doc["id"]):
        raise Rejected("invalid plugin id")
    version(doc["version"])
    minimum, maximum, current = version(doc["core_min"]), version(doc["core_max_exclusive"]), version(host.core)
    if not minimum < maximum or not minimum <= current < maximum:
        raise Rejected("incompatible core version")
    if type(doc["abi"]) is not int or doc["abi"] < 1 or doc["abi"] != host.abi:
        raise Rejected("incompatible ABI")
    if doc["os"] != host.os or doc["arch"] != host.arch:
        raise Rejected("incompatible operating system or architecture")
    if sha(doc["schema_sha256"]) != sha(host.schema_sha256):
        raise Rejected("incompatible client schema")
    modules = doc["modules"]
    if not isinstance(modules, list) or any(not isinstance(m, str) or not NAME.fullmatch(m) for m in modules):
        raise Rejected("invalid module list")
    if len(modules) != len(set(modules)) or not set(modules).issubset(set(host.module)):
        raise Rejected("duplicate or unavailable module")
    native = package_path(doc["native_library"])
    if not native.endswith(".so"):
        raise Rejected("expected a native .so library")
    if not isinstance(doc["files"], list) or not doc["files"]:
        raise Rejected("missing payload file list")
    files = {}
    total = 0
    for entry in doc["files"]:
        exact_fields(entry, ("path", "size", "sha256"), "file")
        name = package_path(entry["path"])
        size = entry["size"]
        if name in files or type(size) is not int or not 0 <= size <= MAX_FILE:
            raise Rejected("duplicate path or invalid file size")
        total += size
        if total > MAX_PAYLOAD:
            raise Rejected("payload is too large")
        files[name] = (size, sha(entry["sha256"]))
    if native not in files:
        raise Rejected("native library is absent from payload")
    return doc, files


def inspect(args):
    with args.trusted_key.open("rb") as key_file:
        key = key_file.read(MAX_KEY + 1)
    if not 0 < len(key) <= MAX_KEY:
        raise Rejected("invalid trusted key size")
    # No extraction: archive contents remain inert throughout this inspection.
    with args.archive.open("rb") as source:
        before = os.fstat(source.fileno())
        length = before.st_size
        if not 0 < length <= MAX_ARCHIVE:
            raise Rejected("invalid archive size")
        members = raw_members(source, length)
        if "manifest.json" not in members or "manifest.ed25519" not in members:
            raise Rejected("missing signed manifest")
        raw = read_small(source, members["manifest.json"], MAX_MANIFEST)
        signature = read_small(source, members["manifest.ed25519"], 64)
        if len(signature) != 64:
            raise Rejected("invalid Ed25519 signature size")
        verify_signature(key, raw, signature)
        doc, files = parse_manifest(raw, args)
        if set(members) != set(files) | {"manifest.json", "manifest.ed25519"}:
            raise Rejected("archive does not match signed file list")
        for name, (size, expected) in files.items():
            member = members[name]
            if member.size != size:
                raise Rejected(f"payload size mismatch: {name}")
            value = hashlib.sha256()
            remaining = size
            source.seek(member.offset_data)
            while remaining:
                block = source.read(min(1024 * 1024, remaining))
                if not block:
                    raise Rejected(f"truncated payload: {name}")
                remaining -= len(block)
                value.update(block)
            if value.hexdigest() != expected:
                raise Rejected(f"payload hash mismatch: {name}")
        after = os.fstat(source.fileno())
        if (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns) != (
            after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns
        ):
            raise Rejected("archive changed during inspection")
    if not getattr(args, "quiet", False):
        print(f"PASS: signed package {doc['id']} {doc['version']} inspected; no code loaded or installed")
    return doc, files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--trusted-key", required=True, type=Path)
    parser.add_argument("--core", required=True)
    parser.add_argument("--abi", required=True, type=int)
    parser.add_argument("--os", required=True)
    parser.add_argument("--arch", required=True)
    parser.add_argument("--schema-sha256", required=True)
    parser.add_argument("--module", action="append", default=[])
    inspect(parser.parse_args())


if __name__ == "__main__":
    try:
        main()
    except (Rejected, OSError, tarfile.TarError, OverflowError) as exc:
        print(f"REJECTED: {exc}", file=sys.stderr)
        sys.exit(1)
