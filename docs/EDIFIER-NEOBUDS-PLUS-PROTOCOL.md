# NeoBuds Plus control protocol — captured evidence

Status: experimental Android driver integrated for EDF200165; compilation and on-device validation pending.

## Transport

The NeoBuds Plus control packets were carried over Bluetooth Classic RFCOMM DLCI 0x25 (server channel 18). SDP records 1480 and 1486 identify the control service named `edif`, UUID `EDF00000-EDFE-DFED-FEDF-EDFEDFEDFEDF`, channel 18. Android connects by this UUID, not by a raw channel. The UUID may be shared by other Edifier models, so the driver requires the exact NeoBuds Plus Bluetooth name (with or without the EDIFIER prefix). Individual device addresses are deliberately omitted.

## Wire framing

| Field | Verified observation |
|---|---|
| Request header | AA EC |
| Response header | BB EC |
| Command | 1 byte |
| Length | Two big-endian bytes, payload only |
| Data | XOR each byte with A5 |
| Checksum | Sum of preceding transmitted bytes modulo 256 |

Related [Edifier-family research](https://github.com/silverpoetry/HyperEars/blob/main/docs/edifier-bes-protocol.md) corroborates the framing; no source code was copied.

## Noise control

Request C1 sets decoded payload `1F <mode>`; request CC with empty payload reads state. Both C1 and CC replies report the selected mode. The owner confirmed the exact capture sequence High → Medium → Low → Ambient Sound → Wind Reduction → Off → High.

| Mode | Decoded value | Captured request | Captured CC readback |
|---|---|---|---|
| High | 01 | AA EC C1 00 02 BA A4 B7 | BB EC CC 00 02 BA A4 D3 |
| Medium | 02 | AA EC C1 00 02 BA A7 BA | BB EC CC 00 02 BA A7 D6 |
| Low | 03 | AA EC C1 00 02 BA A6 B9 | BB EC CC 00 02 BA A6 D5 |
| Ambient Sound | 04 | AA EC C1 00 02 BA A1 B4 | BB EC CC 00 03 BA A1 A3 74 |
| Wind Reduction | 05 | AA EC C1 00 02 BA A0 B3 | BB EC CC 00 02 BA A0 CF |
| Off | 06 | AA EC C1 00 02 BA A3 B6 | BB EC CC 00 02 BA A3 D2 |

Ambient replies have a third data byte (decoded 06 in the capture). Its meaning is unconfirmed; no ambient gain control is offered. The ANC read request is AA EC CC 00 00 62.

## Battery

Read request AA EC F2 00 00 88. Example response BB EC F2 00 06 A6 C1 C7 A5 A6 B4 CC yields decoded payload 03 64 62 00 03 11, consistent with 100% left and 98% right in the manufacturer's app. Other replies show right dropping from 100% to 95%. The driver decodes positive percentages up to 100 for left and right, treats 0 and out-of-range values as unknown, and omits case battery and charging status until evidence is available.

## Implementation and test plan

- The original Rust driver in `core/src/edifier/driver.rs` uses the existing QuickBuds effect interface and stream decoder. It polls battery and noise, and allows writes only after receiving a valid noise report from the named model.
- Android uses UUID discovery, existing battery rings, ANC strength picker, Transparency, Wind Reduction, and Off. No unsupported feature rows are enabled.
- Desktop detection remains unchanged. Other Edifier models are intentionally excluded.
- Tests cover captured requests/readbacks, split packets, checksums, model restrictions, and failed write timeouts.

Still required: compile and run Rust/Android tests, then install a test APK and verify real battery, each mode, reconnect behavior, and the other two brands. Close the manufacturer app before testing; do not unpair the Pixel Watch or other devices. Case battery, charging, EQ, gestures, sound modes, LEDs and multipoint settings remain outside the scope of this first build.
