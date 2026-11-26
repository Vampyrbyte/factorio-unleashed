//! The binary decoder must turn the bridge's reference datagram into exactly the messages its
//! JSON gives (see tests/fixtures/README.md).

use serde_json::Value;
use unleashed_protocol::binary::decode_datagram;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn decodes_the_bridge_reference_datagram() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/wire_frames.json")).unwrap();
    let data = hex(fixture["hex"].as_str().unwrap());
    let expected = fixture["messages"].as_array().unwrap();
    let decoded = decode_datagram(&data).expect("the reference datagram decodes");
    let (dg, messages): (Vec<_>, Vec<_>) = decoded.into_iter().partition(|m| m["t"] == "dg");
    assert_eq!(messages.len(), expected.len(), "message count");
    for (i, (got, want)) in messages.iter().zip(expected).enumerate() {
        assert_eq!(got, want, "message {i}");
    }
    if let Some(n) = fixture.get("dg") {
        assert_eq!(dg.len(), 1, "one dg frame ends the datagram");
        assert_eq!(&dg[0]["n"], n, "dg n");
    }
}

#[test]
fn rejects_truncated_datagrams() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/wire_frames.json")).unwrap();
    let data = hex(fixture["hex"].as_str().unwrap());
    for cut in [1, 3, 7, data.len() / 2, data.len() - 1] {
        assert!(decode_datagram(&data[..cut]).is_err(), "cut at {cut} should fail");
    }
}
