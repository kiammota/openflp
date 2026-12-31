//! Robustness, boundary-safety, unknown-event preservation, and deterministic fuzz tests.

use openflp::{DiagnosticCode, OpenFlpError, ParseLimits, ParseOptions, Project};

fn sample_flp_bytes() -> Vec<u8> {
    let mut events = Vec::new();
    let ver = b"26.1.7.5654\0";
    events.push(199);
    events.push(ver.len() as u8);
    events.extend_from_slice(ver);
    events.extend_from_slice(&[172, 1, 1, 0]);
    events.push(156);
    events.extend_from_slice(&130_000u32.to_le_bytes());
    // Unknown event ID 250 with 5-byte payload
    events.push(250);
    events.push(5);
    events.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0x42]);
    // Channel 0
    events.push(64);
    events.extend_from_slice(&0u16.to_le_bytes());
    // Unknown event ID 62 (1-byte) inside Channel 0
    events.extend_from_slice(&[62, 0x99]);

    let mut out = Vec::new();
    out.extend_from_slice(b"FLhd");
    out.extend_from_slice(&6u32.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&96u16.to_le_bytes());
    out.extend_from_slice(b"FLdt");
    out.extend_from_slice(&(events.len() as u32).to_le_bytes());
    out.extend_from_slice(&events);
    out
}

#[test]
fn preserves_unknown_events_and_trailing_bytes() {
    let mut data = sample_flp_bytes();
    data.extend_from_slice(b"TAIL");

    let proj = Project::from_bytes(&data).unwrap();
    assert_eq!(proj.unknown_events.len(), 2);
    assert_eq!(proj.unknown_events[0].event.id, 250);
    assert_eq!(
        proj.unknown_events[0].event.payload.as_bytes(),
        Some([0xDE, 0xAD, 0xBE, 0xEF, 0x42].as_slice())
    );
    assert_eq!(proj.unknown_events[1].event.id, 62);
    assert!(proj
        .diagnostics()
        .iter()
        .any(|d| d.code == DiagnosticCode::TrailingBytesAfterDataChunk));
}

#[test]
fn never_panics_on_any_prefix_truncation() {
    let full = sample_flp_bytes();
    for cut in 0..full.len() {
        let res = Project::from_bytes(&full[..cut]);
        assert!(res.is_err(), "expected truncation error at cut={cut}");
    }
}

#[test]
fn many_mixer_insert_events_do_not_panic() {
    let mut data = sample_flp_bytes();
    for _ in 0..513 {
        data.extend_from_slice(&[236, 0]);
    }
    let payload_len = (data.len() - 22) as u32;
    data[18..22].copy_from_slice(&payload_len.to_le_bytes());
    let project = Project::from_bytes(&data).unwrap();
    assert_eq!(project.mixer.inserts.len(), 513);
    assert_eq!(project.to_bytes().unwrap(), data);
}

#[test]
fn enforces_event_and_payload_limits() {
    let data = sample_flp_bytes();
    let opts = ParseOptions {
        limits: ParseLimits {
            max_events: 2,
            ..ParseLimits::default()
        },
        version_override: None,
    };
    let err = Project::parse_with_options(&data, &opts).unwrap_err();
    assert!(matches!(
        err,
        OpenFlpError::LimitExceeded {
            limit: "max_events",
            ..
        }
    ));

    // Craft FLdt claiming a 10 MiB event payload while max_event_payload_bytes is 64 bytes
    let mut bomb = Vec::new();
    bomb.extend_from_slice(b"FLhd");
    bomb.extend_from_slice(&6u32.to_le_bytes());
    bomb.extend_from_slice(&0i16.to_le_bytes());
    bomb.extend_from_slice(&0u16.to_le_bytes());
    bomb.extend_from_slice(&96u16.to_le_bytes());
    bomb.extend_from_slice(b"FLdt");
    bomb.extend_from_slice(&6u32.to_le_bytes());
    // Event 250, LEB128 varint for 10_000_000 (0x80 0xAD 0xE2 0x04)
    bomb.extend_from_slice(&[250, 0x80, 0xAD, 0xE2, 0x04, 0x00]);

    let opts_small = ParseOptions {
        limits: ParseLimits {
            max_event_payload_bytes: 64,
            ..ParseLimits::default()
        },
        version_override: None,
    };
    let err2 = Project::parse_with_options(&bomb, &opts_small).unwrap_err();
    assert!(matches!(
        err2,
        OpenFlpError::LimitExceeded {
            limit: "max_event_payload_bytes",
            ..
        }
    ));
}

#[test]
fn deterministic_mutation_fuzz_never_panics() {
    let base = sample_flp_bytes();
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    for _ in 0..500 {
        let mut buf = base.clone();
        let mutations = (next_u64() % 6) + 1;
        for _ in 0..mutations {
            let idx = (next_u64() as usize) % buf.len();
            buf[idx] ^= (next_u64() & 0xFF) as u8;
        }
        // Must either parse cleanly or return a structured Err; never panic.
        let _ = Project::from_bytes(&buf);
    }
}
