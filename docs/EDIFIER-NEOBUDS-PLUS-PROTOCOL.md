# NeoBuds Plus control protocol — captured evidence

Status: experimental offline codec only; no live Edifier driver or APK.

## Transport

The target's manufacturer-assigned address prefix matched Edifier. The user's individual addresses are deliberately omitted. The NeoBuds control packets were carried over Bluetooth Classic RFCOMM DLCI 0x25 (server channel 18). This is an observed channel, not a hardcoded universal endpoint. The advertised service UUID must still be verified from SDP/device service discovery.

## Wire framing

The following independent Edifier-family research corroborates the format and XOR mask:
[HyperEars: Edifier BES protocol](https://github.com/silverpoetry/HyperEars/blob/main/docs/edifier-bes-protocol.md).
Its model-specific semantics and fallback channel are not assumed to apply here. No source code from that project was copied.

| Field | Observation |
|---|---|
| Request header | AA EC |
| Command | 1 byte |
| Length | Two big-endian bytes, payload only |
| Data | XOR each byte with A5 (family convention corroborated by the captured numeric sequence) |
| Checksum | Sum of preceding transmitted bytes modulo 256 |

Related models use BB EC for replies. Actual NeoBuds Plus response captures are still needed.

## Verified request fixture set

The following short control examples contain no device identifiers or personal data.

- AA EC D8 00 00 6E (family capability query)
- AA EC F2 00 00 88 (family TWS state query)
- AA EC CC 00 00 62 (family noise state query)

The capture includes noise-control command C1 with decoded two-byte data slot 0x1F and six distinct values. Every sample has a valid checksum.

| Numeric value (decoded) | Wire payload | Whole captured request |
|---|---|---|
| 1 | BA A4 | AA EC C1 00 02 BA A4 B7 |
| 2 | BA A7 | AA EC C1 00 02 BA A7 BA |
| 3 | BA A6 | AA EC C1 00 02 BA A6 B9 |
| 4 | BA A1 | AA EC C1 00 02 BA A1 B4 |
| 5 | BA A0 | AA EC C1 00 02 BA A0 B3 |
| 6 | BA A3 | AA EC C1 00 02 BA A3 B6 |

Observed order: 1, 2, 3, 4, 5, 6, 1. ConneX presents High, Medium, Low, Ambient Sound, Wind Reduction, Off. **The label-to-value association remains unverified** because the capture contains seven writes rather than the planned eight. Related Edifier models differ in ambient/wind assignment, so obtain explicit action confirmation and readback before mapping any UI controls.

## Remaining evidence

- SDP service UUID and connection setup; do not assume other models' channel fallback.
- C1/CC replies around the mode sequence, including status/readback behavior.
- F2 reply with the displayed battery values; only claim validated fields.
- User confirmation of the exact seven recorded setting transitions.
- Compile and execute Rust unit tests, then integrate a model-scoped driver.

The offline Rust module in core/src/edifier/wire.rs includes fixture and stream-reassembly tests. Its checksum/mask equations were verified against all 16 unique request examples in an independent Python check. Rust tests have not yet executed because the available development environment lacks a Rust compiler.
