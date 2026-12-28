#!/usr/bin/env python3
"""Stage signed draft plugins in a private store without loading native code.

The operator must create the store directory with mode 0700. The store and its
owner are trusted. This Linux-only draft does not run a host or implement ABI.
"""

import argparse
from contextlib import contextmanager
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
import tarfile
import tempfile

import inspect_package as inspector


STATE_LIMIT = 16 * 1024
MAX_VERSIONS = 16
DIR_NAME = re.compile(r"[a-z][a-z0-9_-]{0,63}--(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)--[0-9a-f]{64}\Z")
O_DIR = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC


class CommitUncertain(RuntimeError):
    """A state rename succeeded but its persistence could not be confirmed."""


class SelectionConflict(inspector.Rejected):
    """The caller's expected selection no longer applies."""


class StoreBusy(SelectionConflict):
    """The store has a conflicting lease."""


def version_identity(name, plugin_id):
    if not isinstance(name, str) or not DIR_NAME.fullmatch(name):
        raise inspector.Rejected("invalid package identity")
    identifier, version, digest = name.rsplit("--", 2)
    if identifier != plugin_id:
        raise inspector.Rejected("package identity belongs to a different plugin")
    inspector.version(version)
    return version, digest


def require_version_capacity(version_fd, plugin_id):
    """Refuse a new version once the store lists as many as the inventory can show."""
    held = 0
    with os.scandir(version_fd) as entries:
        for entry in entries:
            try:
                version_identity(entry.name, plugin_id)
            except inspector.Rejected:
                continue
            held += 1
    if held >= MAX_VERSIONS:
        raise inspector.Rejected("plugin version limit reached; remove an old version first")


def open_directory_no_symlinks(path):
    """Open every absolute path component without following symbolic links."""
    absolute = Path(os.path.abspath(path))
    fd = os.open("/", O_DIR)
    try:
        for part in absolute.parts[1:]:
            next_fd = os.open(part, O_DIR, dir_fd=fd)
            os.close(fd)
            fd = next_fd
        return fd
    except BaseException:
        os.close(fd)
        raise


def require_private_directory(fd):
    info = os.fstat(fd)
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise inspector.Rejected("store must be owned by the current user and private (0700)")


@contextmanager
def locked_store(store, *, exclusive, create=False):
    """Serialize selection with installation. This lock does not authorize cleanup."""
    root_fd = open_directory_no_symlinks(store)
    try:
        require_private_directory(root_fd)
        flags = os.O_RDWR if exclusive else os.O_RDONLY
        if exclusive or create:
            flags |= os.O_CREAT
        lock_fd = os.open(".install.lock", flags | os.O_NOFOLLOW | os.O_CLOEXEC | os.O_NONBLOCK,
                          0o600, dir_fd=root_fd)
        try:
            info = os.fstat(lock_fd)
            if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid()
                    or info.st_mode & 0o077 or info.st_nlink != 1):
                raise inspector.Rejected("unsafe store lock")
            try:
                mode = fcntl.LOCK_EX if exclusive else fcntl.LOCK_SH
                fcntl.flock(lock_fd, mode | fcntl.LOCK_NB)
            except BlockingIOError as exc:
                raise StoreBusy("store is busy") from exc
            current = os.stat(".install.lock", dir_fd=root_fd, follow_symlinks=False)
            if (current.st_dev, current.st_ino) != (info.st_dev, info.st_ino):
                raise inspector.Rejected("store lock changed during acquisition")
            yield Path(f"/proc/self/fd/{root_fd}")
        finally:
            os.close(lock_fd)
    finally:
        os.close(root_fd)


def open_regular(path, *, trusted=False):
    # A hostile FIFO must not block the inspector before fstat rejects it.
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC)
    try:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode):
            raise inspector.Rejected("expected a regular file")
        if trusted and (info.st_uid not in (0, os.geteuid()) or info.st_mode & 0o022):
            raise inspector.Rejected("trusted key must not be writable by group or others")
        return os.fdopen(fd, "rb")
    except BaseException:
        os.close(fd)
        raise


def require_space(path, needed, reserve):
    info = os.statvfs(path)
    available = info.f_bavail * info.f_frsize
    if needed < 0 or reserve < 0 or available < needed + reserve:
        raise inspector.Rejected("insufficient free space for staging and reserve")


def write_all(output, data):
    """Do not silently accept a partial or stalled file write."""
    view = memoryview(data)
    while view:
        written = output.write(view)
        if not isinstance(written, int) or written <= 0 or written > len(view):
            raise OSError("incomplete or invalid file write")
        view = view[written:]


def copy_bounded(source, target, limit, reserve):
    size = 0
    digest = hashlib.sha256()
    with open_regular(source) as inp, target.open("xb") as out:
        estimated = os.fstat(inp.fileno()).st_size
        if not 0 < estimated <= limit:
            raise inspector.Rejected("source file exceeds size limit")
        require_space(target.parent, estimated, reserve)
        for block in iter(lambda: inp.read(1024 * 1024), b""):
            size += len(block)
            if size > estimated:
                raise inspector.Rejected("source file changed during copy")
            digest.update(block)
            write_all(out, block)
        out.flush()
        os.fchmod(out.fileno(), 0o400)
        os.fsync(out.fileno())
    if size != estimated:
        raise inspector.Rejected("source file changed during copy")
    return digest.hexdigest()


def snapshot_key(source, target):
    with open_regular(source, trusted=True) as inp:
        key = inp.read(inspector.MAX_KEY + 1)
    if not 0 < len(key) <= inspector.MAX_KEY:
        raise inspector.Rejected("invalid trusted key size")
    with target.open("xb") as out:
        write_all(out, key)
        out.flush()
        os.fchmod(out.fileno(), 0o400)
        os.fsync(out.fileno())


def verify_archive(archive, key, args):
    options = argparse.Namespace(
        archive=archive, trusted_key=key, core=args.core, abi=args.abi, os=args.os,
        arch=args.arch, schema_sha256=args.schema_sha256, module=args.module, quiet=True,
    )
    doc, files = inspector.inspect(options)
    if doc["id"] != args.id:
        raise inspector.Rejected("plugin id does not match the requested store")
    return doc, files


def extract_verified(archive, destination, files):
    with archive.open("rb") as source:
        members = inspector.raw_members(source, os.fstat(source.fileno()).st_size)
        for name, (expected_size, expected_hash) in files.items():
            member = members[name]
            if member.size != expected_size:
                raise inspector.Rejected("snapshot changed after verification")
            parts = name.split("/")
            directory = destination
            for part in parts[:-1]:
                directory = directory / part
                directory.mkdir(mode=0o700, exist_ok=True)
            target = directory / parts[-1]
            digest = hashlib.sha256()
            remaining = expected_size
            source.seek(member.offset_data)
            with target.open("xb") as out:
                while remaining:
                    block = source.read(min(1024 * 1024, remaining))
                    if not block:
                        raise inspector.Rejected("snapshot truncated during staging")
                    digest.update(block)
                    write_all(out, block)
                    remaining -= len(block)
                out.flush()
                os.fchmod(out.fileno(), 0o400)
                os.fsync(out.fileno())
            if digest.hexdigest() != expected_hash:
                raise inspector.Rejected("snapshot changed during staging")


def read_state(root):
    path = root / "state.json"
    try:
        with open_regular(path) as inp:
            data = inp.read(STATE_LIMIT + 1)
    except FileNotFoundError:
        return None
    if len(data) > STATE_LIMIT:
        raise inspector.Rejected("state is too large")
    try:
        state = json.loads(data, object_pairs_hook=inspector.reject_duplicates)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as exc:
        raise inspector.Rejected("invalid store state") from exc
    inspector.exact_fields(state, ("format", "id", "active", "previous"), "state")
    if type(state["format"]) is not int or state["format"] != 1:
        raise inspector.Rejected("unsupported store state")
    if not isinstance(state["id"], str) or not inspector.NAME.fullmatch(state["id"]):
        raise inspector.Rejected("invalid store id")
    for name in (state["active"], state["previous"]):
        if name is not None:
            version_identity(name, state["id"])
    if state["active"] is None or state["active"] == state["previous"]:
        raise inspector.Rejected("invalid active/previous state")
    return state


def read_plugin_state(root, plugin_id):
    state = read_state(root)
    if state is not None and state["id"] != plugin_id:
        raise inspector.Rejected("store belongs to a different plugin id")
    return state


def sync_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def write_state(root, state):
    payload = (json.dumps(state, sort_keys=True, separators=(",", ":")) + "\n").encode()
    with tempfile.NamedTemporaryFile(dir=root, prefix=".state-", delete=False) as out:
        name = out.name
        try:
            write_all(out, payload)
            out.flush()
            os.fsync(out.fileno())
        except BaseException:
            os.unlink(name)
            raise
    try:
        os.replace(name, root / "state.json")
        try:
            sync_directory(root)
        except OSError as exc:
            raise CommitUncertain("state changed but durability could not be confirmed") from exc
    finally:
        if os.path.exists(name):
            os.unlink(name)


def sync_tree(root):
    """Persist each staged directory before publishing its parent."""
    for current, _, _ in os.walk(root, topdown=False, followlinks=False):
        fd = os.open(current, O_DIR)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)


def inspect_installed(path, expected_name, key, args):
    if path.is_symlink() or not path.is_dir():
        raise inspector.Rejected("installed version is not a real directory")
    archive = path / "package.tar"
    with open_regular(archive) as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    doc, files = verify_archive(archive, key, args)
    actual_name = f"{doc['id']}--{doc['version']}--{digest}"
    if actual_name != expected_name:
        raise inspector.Rejected("installed archive does not match version identity")
    expected = set(files) | {"package.tar"}
    expected_dirs = {"/".join(name.split("/")[:i])
                     for name in files for i in range(1, len(name.split("/")))}
    seen = set()
    for current, dirs, names in os.walk(path, followlinks=False):
        base = Path(current)
        info = os.stat(base, follow_symlinks=False)
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
            raise inspector.Rejected("unsafe installed directory")
        for item in dirs:
            target = base / item
            name = target.relative_to(path).as_posix()
            if target.is_symlink() or name not in expected_dirs:
                raise inspector.Rejected("unexpected or symlinked installed directory")
        for item in names:
            target = base / item
            name = target.relative_to(path).as_posix()
            if name not in expected or name in seen:
                raise inspector.Rejected("unexpected installed file")
            with open_regular(target) as file:
                info = os.fstat(file.fileno())
                if info.st_uid != os.geteuid() or info.st_nlink != 1 or stat.S_IMODE(info.st_mode) != 0o400:
                    raise inspector.Rejected("unsafe installed file ownership, links, or mode")
                if name != "package.tar":
                    size, wanted = files[name]
                    if info.st_size != size or hashlib.file_digest(file, "sha256").hexdigest() != wanted:
                        raise inspector.Rejected("installed payload changed")
            seen.add(name)
    if seen != expected:
        raise inspector.Rejected("installed payload missing")
    return doc, files


def select_version(args, expected, target, *, rollback=False):
    """Verify a staged version and atomically change the selected identity."""
    version_identity(target, args.id)
    if expected is not None:
        version_identity(expected, args.id)
    with locked_store(args.store, exclusive=True) as root:
        state = read_plugin_state(root, args.id)
        active = state["active"] if state is not None else None
        already_selected = active == target
        if not already_selected:
            if active != expected:
                raise SelectionConflict("selected package changed; reload the plugin list")
            if rollback and (state is None or state["previous"] != target):
                raise SelectionConflict("rollback target is no longer the previous version")

        versions = root / "versions"
        version_fd = os.open(versions, O_DIR)
        try:
            require_private_directory(version_fd)
            require_space(root, 1024 * 1024, args.reserve_bytes)
            with tempfile.TemporaryDirectory(prefix=".select-", dir=root) as temp:
                key = Path(temp) / "trusted.pem"
                snapshot_key(args.trusted_key, key)
                inspect_installed(versions / target, target, key, args)
            if not already_selected:
                write_state(root, {"format": 1, "id": args.id, "active": target, "previous": active})
        finally:
            os.close(version_fd)


def run(args, *, report=print):
    if not inspector.NAME.fullmatch(args.id):
        raise inspector.Rejected("invalid requested plugin id")
    stage_only = args.command == "stage"
    with locked_store(args.store, exclusive=not stage_only, create=stage_only) as root:
        state = read_plugin_state(root, args.id)
        require_space(root, 1024 * 1024, args.reserve_bytes)
        versions = root / "versions"
        versions.mkdir(mode=0o700, exist_ok=True)
        version_fd = os.open(versions, O_DIR)
        try:
            require_private_directory(version_fd)
            with tempfile.TemporaryDirectory(prefix=".stage-", dir=root) as stage_name:
                stage = Path(stage_name)
                key = stage / "trusted.pem"
                snapshot_key(args.trusted_key, key)
                if args.command in ("stage", "install"):
                    candidate = stage / "version"
                    candidate.mkdir(mode=0o700)
                    archive = candidate / "package.tar"
                    digest = copy_bounded(args.archive, archive, inspector.MAX_ARCHIVE, args.reserve_bytes)
                    doc, files = verify_archive(archive, key, args)
                    require_space(candidate, sum(size for size, _ in files.values()), args.reserve_bytes)
                    extract_verified(archive, candidate, files)
                    name = f"{doc['id']}--{doc['version']}--{digest}"
                    target = versions / name
                    if not target.exists() and not target.is_symlink():
                        require_version_capacity(version_fd, args.id)
                        sync_tree(candidate)
                        try:
                            os.rename(candidate, target)
                        except OSError as exc:
                            # A peer staging the same immutable version can finish first.
                            if exc.errno not in (errno.EEXIST, errno.ENOTEMPTY):
                                raise
                    inspect_installed(target, name, key, args)
                    os.fsync(version_fd)
                    if stage_only:
                        sync_directory(root)
                        report(f"staged: {name}; selection unchanged")
                        return
                    if state is not None and state["active"] == name:
                        report(f"already installed: {name}")
                        return
                    previous = None if state is None else state["active"]
                    write_state(root, {"format": 1, "id": args.id, "active": name, "previous": previous})
                    report(f"installed and selected: {name}; no native code loaded")
                else:
                    if state is None or state["previous"] is None:
                        raise inspector.Rejected("no previous version to restore")
                    inspect_installed(versions / state["previous"], state["previous"], key, args)
                    old_active = state["active"]
                    state["active"], state["previous"] = state["previous"], old_active
                    write_state(root, state)
                    report(f"rolled back to: {state['active']}; no native code loaded")
        finally:
            os.close(version_fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("stage", "install", "rollback"))
    parser.add_argument("--store", required=True, type=Path)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--trusted-key", required=True, type=Path)
    parser.add_argument("--id", required=True)
    parser.add_argument("--core", required=True)
    parser.add_argument("--abi", required=True, type=int)
    parser.add_argument("--os", required=True)
    parser.add_argument("--arch", required=True)
    parser.add_argument("--schema-sha256", required=True)
    parser.add_argument("--module", action="append", default=[])
    parser.add_argument("--reserve-bytes", type=int, default=512 * 1024 * 1024)
    args = parser.parse_args()
    if args.reserve_bytes < 0:
        parser.error("--reserve-bytes must not be negative")
    if (args.command in ("stage", "install")) != (args.archive is not None):
        parser.error("--archive is required for stage and install, and forbidden for rollback")
    run(args)


if __name__ == "__main__":
    try:
        main()
    except CommitUncertain as exc:
        print(f"UNCERTAIN: {exc}; inspect state before retrying", file=sys.stderr)
        sys.exit(2)
    except (OSError, ValueError, tarfile.TarError) as exc:
        print(f"REJECTED: {exc}", file=sys.stderr)
        sys.exit(1)
