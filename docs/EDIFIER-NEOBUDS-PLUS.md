# Edifier NeoBuds Plus (EDF200165): protocol investigation

Status: **discovery only / no Edifier device support yet**. The upstream Soundcore and OnePlus drivers and `main` branch are unchanged. The goal is one Android APK providing daily controls across supported devices, with no guessed writes or firmware operations.

## Progress

- Baseline: upstream QuickBuds installed; successful initial operation reported on the Soundcore and OnePlus targets. Individual feature-by-feature results are not yet recorded.
- Edifier: capture and transport identification pending. Prioritize battery and ANC, off and transparency modes before EQ.

## Acceptance criteria

| Milestone | Exit condition |
| --- | --- |
| Baseline | Confirm connection, battery, ANC, transparency and EQ on Liberty Air 2 Pro (A3951) and OnePlus Buds Pro 3 using an upstream release. |
| Transport | Identify the NeoBuds Plus control connection (BLE ATT/GATT, Classic RFCOMM, or another observed transport), service, direction, framing and initialization. |
| Phase 1 | Repeatable read-only device state and battery reporting; no unauthenticated guesses or arbitrary writes. |
| Phase 2 | Confirm ANC/off/transparency query and set messages from controlled captures, read back after each change, and verify with real earbuds. |
| Phase 3 | EQ presets and additional settings only as verified on-device; leave unsupported controls hidden. |
| Release | Regression-test the two existing models; compile a separately signed test APK, then verify with all three devices. |

Never attempt OTA, bootloader, reset, factory calibration, pairing-key or undocumented raw writes during development. Preserve upstream licensing and attribution. No actual Edifier service or command identifiers are assumed at this stage.

## A. Test the existing app first

Install the upstream [QuickBuds release](https://github.com/spizganed/QuickBuds/releases/latest), pair the earbuds normally in Android's Bluetooth settings and allow Nearby Devices. Test one pair at a time. Record which controls work. The original vendor apps should remain installed until all necessary features are validated. If desired, disable the optional install count in QuickBuds settings.

## B. Capture a short Edifier session

1. The user should own the earbuds and phone. Keep recordings in a private local folder. Do not use audio playback, calls, account sign-in, reset, pairing or firmware updates during the capture.
2. Ensure the NeoBuds Plus is already paired and disconnect unrelated Bluetooth devices (watch, car, other earbuds). Force-stop Edifier ConneX before starting and stop other earbud control apps, including QuickBuds, so they will not reconnect.
3. Pixel: Settings > About phone > tap Build number seven times to enable Developer options. Settings > System > Developer options > Bluetooth HCI snoop log > Enabled/Full (wording varies). Toggle Bluetooth off/on so that the new setting takes effect.
4. Connect only NeoBuds Plus, open Edifier ConneX and wait for battery and settings to load. Write down current mode and settings; note the time of each action, rounded to seconds **locally**.
5. Run this short sequence, waiting 5 seconds between actions. Repeat the ANC sequence once if possible:

   | Step | Action |
   | --- | --- |
   | 1 | Open ConneX and wait; note battery and current mode. |
   | 2 | Switch ANC off / normal mode. |
   | 3 | Switch ANC on. |
   | 4 | Switch to transparency. |
   | 5 | Switch ANC off again. |
   | 6 | Select EQ preset A, then B, then A if available. |
   | 7 | Restore original ANC and EQ settings. |

6. Developer options > Take bug report. Wait for the notification and save the report ZIP to your own computer privately (USB file transfer or `adb bugreport` from an authorized computer). Do not attach or upload this complete report. It contains unrelated device diagnostics. Disable Bluetooth HCI snoop logging promptly and toggle Bluetooth to stop full packet logging.

## C. Inspect locally on Windows, macOS or Linux

Install Python 3.9+ and Wireshark with TShark. Open a terminal in the QuickBuds development checkout. On Windows `py` can replace `python3`. The local helper has no network capability and never writes to the earbuds.

```sh
python3 scripts/edifier_capture.py extract /path/to/bugreport.zip
python3 scripts/edifier_capture.py inspect local/edifier/btsnoop_hci.log
```

The extract command copies only the Bluetooth snoop file into the ignored `local/edifier/` folder; if Bluetooth restarted, `--previous --output local/edifier/previous.log` selects the preceding file. It does not unpack the entire bug report. The inspect command uses TShark to list ACL handles, parsed ATT attribute handles or RFCOMM DLCIs, and frame ranges. It outputs no payloads or addresses. If TShark is missing, install it or use `--tshark PATH` before the subcommand.

Open `local/edifier/btsnoop_hci.log` locally in Wireshark to confirm that the selected ACL handle and frame range belong only to the NeoBuds Plus control session. Look for `btatt` or `btrfcomm` during the control actions; inspect the connection/SDP or GATT setup to identify the transport and service. If neither is decoded, retain the capture locally: transport discovery is still required. Do not replay unknown frames.

After confirming the connection, export a narrow window. The following values are EXAMPLES only; use your actual handle/range/transport:

```sh
python3 scripts/edifier_capture.py export local/edifier/btsnoop_hci.log --handle 0x0001 --first-frame 100 --last-frame 250 --transport att
```

For RFCOMM instead, specify `--transport rfcomm`. Add `--selector` for a known ATT handle or RFCOMM DLCI if needed, understanding that selecting an ATT handle may omit responses that do not contain one. The resulting TSV contains relative times, direction, protocol-specific control metadata and decoded payload hex; it excludes the full packet and address columns. Some fields can be absent depending on TShark's decoding. The tool has been unit-tested with synthetic data; a real capture and installed TShark are still needed to validate decoding.

**Privacy:** proprietary payloads can contain serial numbers, account tokens, or other device identifiers. Review the output and redact any such fields before sharing. Never commit the raw report, raw HCI file, or unreviewed export to a public GitHub repository. Share only necessary, reviewed control rows and corresponding relative action labels in a private conversation. If unsure, share only the `inspect` metadata and ask how to narrow the selection. The helper performs no automatic uploads.

## D. Integration design (after transport discovery)

- `core/src/driver.rs`: introduce a distinct Edifier brand with a narrowly scoped device/service detection rule and initialization; avoid the existing OPPO fallback for a recognized target.
- `core/src/edifier/`: independent parser and command encoder, state model and `BudsDriver` implementation. Tests must use reviewed, minimized protocol fixtures or synthetic payloads; validate lengths, checksums if present, and state changes before permitting safe writes.
- `core/src/lib.rs` and Android JNI/brand selection: expose the Edifier implementation through the common state contract. If the device uses BLE GATT, verify whether the shell needs a dedicated GATT transport; do not assume the existing RFCOMM socket is sufficient.
- Reuse existing Android battery and noise-control UI where possible; advertise only features with proven read/write support. Add settings and EQ pages as warranted.
- Keep Edifier disabled until command and transport behavior are demonstrated; avoid regressions in upstream models. Build from a dedicated branch using the upstream build documentation. A custom APK uses a different signing key and may require a separate package identity for side-by-side installation.

References: upstream [Core API](CORE-API.md), [packet capture](PACKET-CAPTURE.md), [privacy](PRIVACY.md); [Wireshark ATT fields](https://www.wireshark.org/docs/dfref/b/btatt.html), [RFCOMM fields](https://www.wireshark.org/docs/dfref/b/btrfcomm.html), [ACL handle fields](https://www.wireshark.org/docs/dfref/b/bthci_acl.html); [Android bug reports](https://developer.android.com/studio/debug/bug-report).
