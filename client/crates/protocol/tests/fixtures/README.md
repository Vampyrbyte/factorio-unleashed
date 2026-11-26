`wire_frames.json` is copied from unleashed-bridge `tests/fixtures/wire_frames.json` (bridge 0.1.0,
based on Zenith 0.3.0; GPL-3.0). It is a binary datagram made by the bridge's reference encoder
(`tools/protocol.py`) plus the JSON messages it stands for. When the bridge's wire format changes,
regenerate it there (`tests/test_binary.py --write-fixture`) and copy it here.
