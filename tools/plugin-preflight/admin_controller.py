#!/usr/bin/env python3
"""Provide a bounded JSON interface to the signed plugin store for Crucible Admin."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tarfile
import tempfile
import traceback

import inspect_package as inspector
import install_package as installer


MAX_CONFIG = 64 * 1024
MAX_RESPONSE = 256 * 1024
MAX_SLOTS = 8
MAX_LISTING = 256
MAX_ARCHIVES = 32
MAX_VERSIONS = installer.MAX_VERSIONS
MAX_PANEL = 8 * 1024
DEFAULT_RESERVE = 512 * 1024 * 1024
ARCHIVE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,119}\.tar\Z")
PANEL_PATH = "payload/admin/panel.json"
PANEL_SOURCES = {
    "literal", "package.version", "package.sha256",
    "host.round_phase", "host.round_number", "host.player_count",
}
SLOT_FIELDS = {
    "id", "store", "inbox", "trusted_key", "core", "abi", "os", "arch", "schema_sha256", "modules",
}
PUBLIC_ERRORS = (
    OSError, ValueError, tarfile.TarError, OverflowError, RecursionError,
)


class InvalidConfiguration(inspector.Rejected):
    """The trusted operator configuration is invalid."""


class UnsupportedPanel(inspector.Rejected):
    """The verified package requests an unsupported panel schema."""


def absolute_path(value):
    if not isinstance(value, str) or "\x00" in value:
        raise InvalidConfiguration("invalid path")
    path = Path(value)
    if path.anchor != "/" or len(path.parts) < 2 or ".." in path.parts:
        raise InvalidConfiguration("expected a normalized absolute path")
    return path


def load_configuration(path):
    def read_settings():
        with installer.open_regular(absolute_path(path), trusted=True) as source:
            data = source.read(MAX_CONFIG + 1)
        if len(data) > MAX_CONFIG:
            raise InvalidConfiguration("configuration exceeds size limit")
        return json.loads(data.decode("utf-8"), object_pairs_hook=inspector.reject_duplicates)

    try:
        settings = read_settings()
        inspector.exact_fields(settings, ("format", "plugins"), "configuration")
        if type(settings["format"]) is not int or settings["format"] != 1:
            raise InvalidConfiguration("unsupported configuration format")
        entries = settings["plugins"]
        if not isinstance(entries, list) or len(entries) > MAX_SLOTS:
            raise InvalidConfiguration("invalid plugin slots")
        slots = {}
        stores = set()
        for entry in entries:
            if not isinstance(entry, dict) or set(entry) - {"reserve_bytes"} != SLOT_FIELDS:
                raise InvalidConfiguration("invalid plugin slot fields")
            for name in ("id", "os", "arch"):
                if not isinstance(entry[name], str) or not inspector.NAME.fullmatch(entry[name]):
                    raise InvalidConfiguration("invalid plugin slot identity or platform")
            inspector.version(entry["core"])
            inspector.sha(entry["schema_sha256"])
            if type(entry["abi"]) is not int or not 1 <= entry["abi"] <= 2**32 - 1:
                raise InvalidConfiguration("invalid ABI")
            module = entry["modules"]
            if (not isinstance(module, list) or len(module) > 128
                    or any(not isinstance(name, str) or not inspector.NAME.fullmatch(name) for name in module)
                    or len(module) != len(set(module))):
                raise InvalidConfiguration("invalid host modules")
            reserve = entry.get("reserve_bytes", DEFAULT_RESERVE)
            if type(reserve) is not int or not 0 <= reserve <= 2**63 - 1:
                raise InvalidConfiguration("invalid disk reserve")
            path_values = {name: absolute_path(entry[name]) for name in ("store", "inbox", "trusted_key")}
            slot = argparse.Namespace(
                id=entry["id"], core=entry["core"], abi=entry["abi"], os=entry["os"], arch=entry["arch"],
                schema_sha256=entry["schema_sha256"], module=module, reserve_bytes=reserve, **path_values,
            )
            if slot.id in slots or slot.store in stores or slot.store == slot.inbox:
                raise InvalidConfiguration("duplicate or overlapping plugin slots")
            slots[slot.id] = slot
            stores.add(slot.store)
        return slots
    except PUBLIC_ERRORS as exc:
        raise InvalidConfiguration("invalid plugin configuration") from exc


@contextmanager
def open_inbox(path):
    descriptor = installer.open_directory_no_symlinks(path)
    try:
        installer.require_private_directory(descriptor)
        yield Path(f"/proc/self/fd/{descriptor}")
    finally:
        os.close(descriptor)


def list_entries(directory, matches, bound):
    matches_found = []
    with os.scandir(directory) as entries:
        for index, entry in enumerate(entries):
            if index >= MAX_LISTING:
                raise inspector.Rejected("plugin inventory exceeds directory limits")
            if matches(entry):
                matches_found.append(entry.name)
                if len(matches_found) > bound:
                    raise inspector.Rejected("plugin inventory exceeds listing limits")
    return sorted(matches_found)


def validate_panel_text(value, limit):
    if not isinstance(value, str) or not 1 <= len(value) <= limit or not value.isprintable():
        raise inspector.Rejected("invalid panel text")


def read_panel(path, signed_files):
    if PANEL_PATH not in signed_files:
        return None
    size, digest = signed_files[PANEL_PATH]
    if size > MAX_PANEL:
        raise inspector.Rejected("panel exceeds size limit")
    with installer.open_regular(path / PANEL_PATH) as source:
        data = source.read(MAX_PANEL + 1)
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        raise inspector.Rejected("panel changed after verification")
    panel = json.loads(data.decode("utf-8"), object_pairs_hook=inspector.reject_duplicates)
    inspector.exact_fields(panel, ("schema", "title", "description", "fields"), "panel")
    if panel["schema"] != "admin.panel.v1":
        raise UnsupportedPanel("unsupported panel schema")
    validate_panel_text(panel["title"], 96)
    validate_panel_text(panel["description"], 240)
    fields = panel["fields"]
    if not isinstance(fields, list) or len(fields) > 8:
        raise inspector.Rejected("invalid panel fields")
    for field in fields:
        if not isinstance(field, dict) or not isinstance(field.get("source"), str):
            raise inspector.Rejected("invalid panel field")
        source = field["source"]
        if source not in PANEL_SOURCES:
            raise inspector.Rejected("unsupported panel field source")
        expected = ("label", "source", "value") if source == "literal" else ("label", "source")
        inspector.exact_fields(field, expected, "panel field")
        validate_panel_text(field["label"], 60)
        if source == "literal":
            validate_panel_text(field["value"], 128)
    return {"title": panel["title"], "description": panel["description"], "fields": fields}


def version_item(root, identity, key, slot):
    version, digest = installer.version_identity(identity, slot.id)
    result = {"identity": identity, "version": version, "sha256": digest, "verified": False, "panel": None}
    path = root / identity
    try:
        _, files = installer.inspect_installed(path, identity, key, slot)
    except PUBLIC_ERRORS:
        return result
    result["verified"] = True
    try:
        result["panel"] = read_panel(path, files)
    except UnsupportedPanel:
        result["panel_error"] = "The signed package uses an unsupported admin panel schema."
    except PUBLIC_ERRORS:
        result["panel_error"] = "The signed package contains an invalid admin panel."
    return result


def read_versions(root, state, slot):
    def version_name(entry):
        try:
            installer.version_identity(entry.name, slot.id)
        except inspector.Rejected:
            return False
        return True

    versions = root / "versions"
    listed = []
    try:
        descriptor = os.open(versions, installer.O_DIR)
    except FileNotFoundError:
        if state is not None:
            raise inspector.Rejected("selected version directory is missing") from None
        return []
    try:
        installer.require_private_directory(descriptor)
        listed = list_entries(descriptor, version_name, MAX_VERSIONS)
        if state is not None:
            listed = sorted(set(listed) | {name for name in (state["active"], state["previous"]) if name})
        with tempfile.TemporaryDirectory(prefix="crucible-plugin-inventory-") as temp:
            key = Path(temp) / "trusted.pem"
            installer.snapshot_key(slot.trusted_key, key)
            return [version_item(versions, name, key, slot) for name in listed]
    finally:
        os.close(descriptor)


def slot_item(slot):
    result = {"id": slot.id, "selected": None, "previous": None, "archives": [], "versions": []}
    try:
        with open_inbox(slot.inbox) as inbox:
            result["archives"] = list_entries(
                inbox, lambda entry: ARCHIVE_NAME.fullmatch(entry.name) and entry.is_file(follow_symlinks=False),
                MAX_ARCHIVES,
            )
    except PUBLIC_ERRORS:
        result["error"] = "The plugin inbox is unavailable or has too many entries."
    try:
        with installer.locked_store(slot.store, exclusive=False, create=True) as root:
            state = installer.read_plugin_state(root, slot.id)
            if state is not None:
                result["selected"], result["previous"] = state["active"], state["previous"]
            result["versions"] = read_versions(root, state, slot)
    except installer.StoreBusy:
        result["error"] = "The plugin store is busy. Refresh the plugin list."
    except PUBLIC_ERRORS:
        result["error"] = "The plugin store is unavailable or has too many entries."
    return result


class JsonArgumentParser(argparse.ArgumentParser):
    def error(self, _message):
        raise inspector.Rejected("invalid controller arguments")


def read_args():
    parser = JsonArgumentParser(description=__doc__)
    parser.add_argument("--config", required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list")
    stage = commands.add_parser("stage")
    stage.add_argument("slot")
    stage.add_argument("archive")
    for name in ("select", "rollback"):
        action = commands.add_parser(name)
        action.add_argument("slot")
        action.add_argument("expected")
        action.add_argument("target")
    return parser.parse_args()


def run(args):
    slots = load_configuration(args.config)
    if args.command == "list":
        return {"plugins": [slot_item(slot) for slot in slots.values()]}
    slot = slots.get(args.slot)
    if slot is None:
        raise inspector.Rejected("unknown plugin slot")
    if args.command == "stage":
        if not ARCHIVE_NAME.fullmatch(args.archive):
            raise inspector.Rejected("invalid archive name")
        with open_inbox(slot.inbox) as inbox:
            slot.command = "stage"
            slot.archive = inbox / args.archive
            installer.run(slot, report=lambda _message: None)
    else:
        expected = None if args.expected == "none" else args.expected
        installer.select_version(slot, expected, args.target, rollback=args.command == "rollback")
    return {"ok": True}


def main():
    status = 0
    try:
        result = run(read_args())
    except InvalidConfiguration:
        result, status = {"error": "The plugin controller configuration is invalid or unavailable."}, 1
    except installer.CommitUncertain:
        result, status = {"error": "The selection may have changed. Refresh the plugin list before retrying."}, 2
    except installer.StoreBusy:
        result, status = {"error": "The plugin store is busy. Stop the host before changing selection."}, 1
    except installer.SelectionConflict:
        result, status = {"error": "The plugin selection changed. Refresh the plugin list."}, 1
    except PUBLIC_ERRORS:
        result, status = {"error": "The plugin operation failed. Check the package, trust settings and store."}, 1
    except Exception:  # Always answer the console with JSON; keep the details in the service log.
        traceback.print_exc(file=sys.stderr)
        result, status = {"error": "The plugin controller failed unexpectedly. Check the service log."}, 1
    content = json.dumps(result, separators=(",", ":"))
    if len(content) + 1 > MAX_RESPONSE:
        content, status = '{"error":"The plugin inventory exceeds the response limit."}', 1
    print(content)
    return status


if __name__ == "__main__":
    sys.exit(main())
