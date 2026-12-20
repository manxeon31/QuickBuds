#!/usr/bin/env python3
"""Local, read-only helpers for investigating NeoBuds Plus Bluetooth control.

No device communication, network access, uploads, or command replay.
Requires Python 3.9+; inspect/export additionally require Wireshark's tshark.
Output may still contain identifying bytes inside proprietary payloads. Review it
before sharing; never commit the raw Android report or HCI capture.
"""

import argparse
from collections import Counter
from decimal import Decimal
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile


def number(text):
    """Accept decimal or 0x-prefixed hexadecimal integers."""
    return int(text, 16 if text.lower().startswith("0x") else 10)


def extract(report, output, previous=False):
    name = "btsnoop_hci.log" + (".last" if previous else "")
    suffix = "/data/misc/bluetooth/logs/" + name
    with zipfile.ZipFile(report) as archive:
        matches = [entry for entry in archive.infolist()
                   if not entry.is_dir() and ("/" + entry.filename.lstrip("/")).endswith(suffix)]
        if len(matches) != 1:
            raise ValueError(f"Expected exactly one {name}; found {len(matches)}. "
                             "Check Full snoop logging or use --previous.")
        entry = matches[0]
        if entry.file_size > 128 * 1024 * 1024:
            raise ValueError("Capture exceeds 128 MiB; inspect it locally in Wireshark instead.")
        with archive.open(entry) as source:
            magic = source.read(8)
            if magic != b"btsnoop\x00":
                raise ValueError("File does not have a btsnoop header.")
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open("xb") as dest:
                dest.write(magic)
                shutil.copyfileobj(source, dest)
    return output


def find_tshark(explicit=None):
    if explicit:
        return explicit
    found = shutil.which("tshark")
    if found:
        return found
    for var in ("ProgramFiles", "ProgramW6432"):
        candidate = Path(os.environ.get(var, "C:/Program Files")) / "Wireshark" / "tshark.exe"
        if candidate.is_file():
            return str(candidate)
    raise ValueError("tshark not found. Install Wireshark with TShark or specify --tshark PATH.")


def read_fields(tshark, capture, display_filter, fields):
    cmd = [tshark, "-r", str(capture), "-Y", display_filter, "-T", "fields",
           "-E", "separator=/t", "-E", "occurrence=f"]
    for field in fields:
        cmd += ["-e", field]
    result = subprocess.run(cmd, check=True, capture_output=True, text=True,
                            encoding="utf-8", errors="replace")
    for line in result.stdout.splitlines():
        cells = line.split("\t")
        if len(cells) != len(fields):
            raise ValueError("Unexpected tshark output; check the local Wireshark version.")
        yield cells


def summarize(rows):
    """Return handle, transport, selector, count and frame interval (metadata only)."""
    counts = Counter()
    ranges = {}
    for frame, handle, opcode, attribute, dlci in rows:
        if not handle:
            continue
        transport = "att" if opcode else "rfcomm" if dlci else "unknown"
        selector = attribute if transport == "att" else dlci
        key = (handle, transport, selector or "-")
        frame_num = number(frame)
        counts[key] += 1
        old = ranges.get(key, (frame_num, frame_num))
        ranges[key] = min(old[0], frame_num), max(old[1], frame_num)
    return [(key, counts[key], ranges[key]) for key in sorted(counts)]


def build_filter(handle, first, last, transport, selector=None):
    if not (0 <= handle <= 0x0FFF and 1 <= first <= last):
        raise ValueError("Invalid ACL handle or frame range.")
    if transport not in ("att", "rfcomm"):
        raise ValueError("Transport must be att or rfcomm.")
    if selector is not None and not (0 <= selector <= (0xFFFF if transport == "att" else 63)):
        raise ValueError("Invalid attribute handle or RFCOMM DLCI.")
    terms = [f"bthci_acl.chandle == {handle}", f"frame.number >= {first}",
             f"frame.number <= {last}", "btatt" if transport == "att" else "btrfcomm"]
    if selector is not None:
        terms.append(f"{'btatt.handle' if transport == 'att' else 'btrfcomm.dlci'} == {selector}")
    return " && ".join(terms)


def clean_payload(value):
    """Normalize a hex byte field only; do not export raw packet or address fields."""
    if not value:
        return ""
    return bytes.fromhex(value.replace(":", "")).hex(" ")


def export_rows(rows, output, transport):
    """Write relative time, direction, control metadata and selected payload bytes."""
    output.parent.mkdir(parents=True, exist_ok=True)
    start = None
    count = 0
    with output.open("x", encoding="utf-8", newline="\n") as dest:
        dest.write("frame\tseconds\tdirection\ttransport\topcode_or_frame_type\tselector\tpayload_hex\n")
        for frame, relative, direction, opcode, selector, payload in rows:
            when = Decimal(relative)
            if start is None:
                start = when
            way = {"0": "phone_to_buds", "1": "buds_to_phone"}.get(str(number(direction)), "unknown") if direction else "unknown"
            # Parse numeric metadata rather than writing arbitrary text from the input.
            code = f"0x{number(opcode):02x}" if opcode else "-"
            sel = f"0x{number(selector):x}" if selector else "-"
            dest.write(f"{number(frame)}\t{when-start:.6f}\t{way}\t{transport}\t{code}\t{sel}\t{clean_payload(payload)}\n")
            count += 1
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tshark", help="Optional path to tshark executable")
    sub = parser.add_subparsers(dest="command", required=True)
    local = Path("local/edifier")
    x = sub.add_parser("extract", help="Copy only the snoop log out of a bugreport ZIP")
    x.add_argument("report", type=Path)
    x.add_argument("--output", type=Path, default=local / "btsnoop_hci.log")
    x.add_argument("--previous", action="store_true", help="Use previous .last log")
    i = sub.add_parser("inspect", help="Show ATT/RFCOMM connection and frame ranges, without payloads")
    i.add_argument("capture", type=Path)
    e = sub.add_parser("export", help="Export a deliberately selected connection and frame range")
    e.add_argument("capture", type=Path)
    e.add_argument("--handle", type=number, required=True, help="Bluetooth ACL connection handle")
    e.add_argument("--first-frame", type=number, required=True)
    e.add_argument("--last-frame", type=number, required=True)
    e.add_argument("--transport", choices=("att", "rfcomm"), required=True)
    e.add_argument("--selector", type=number, help="Optional ATT attribute handle or RFCOMM DLCI")
    e.add_argument("--output", type=Path, default=local / "frames.tsv")
    args = parser.parse_args()
    try:
        if args.command == "extract":
            print(f"Private capture saved locally: {extract(args.report, args.output, args.previous)}")
            return 0
        tshark = find_tshark(args.tshark)
        if args.command == "inspect":
            rows = read_fields(tshark, args.capture,
                               "bthci_acl.chandle && (btatt || btrfcomm)",
                               ["frame.number", "bthci_acl.chandle", "btatt.opcode", "btatt.handle", "btrfcomm.dlci"])
            print("ACL handle\ttransport\tselector\tpackets\tframe range")
            for (handle, transport, selector), count, (first, last) in summarize(rows):
                print(f"{handle}\t{transport}\t{selector}\t{count}\t{first}-{last}")
            return 0
        display = build_filter(args.handle, args.first_frame, args.last_frame, args.transport, args.selector)
        fields = ["frame.number", "frame.time_relative", "hci_h4.direction"]
        if args.transport == "att":
            fields += ["btatt.opcode", "btatt.handle", "btatt.value"]
        else:
            fields += ["btrfcomm.frame_type", "btrfcomm.dlci", "data.data"]
        count = export_rows(read_fields(tshark, args.capture, display, fields), args.output, args.transport)
        print(f"Exported {count} selected rows locally. Review for identifiers before sharing: {args.output}")
        if not count:
            print("No matching frames. Check the connection handle, frame range and transport in Wireshark.")
        return 0
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.CalledProcessError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        if isinstance(exc, subprocess.CalledProcessError) and exc.stderr:
            print(exc.stderr, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
