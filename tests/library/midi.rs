//! Exercise the same file reader the browser uses when opening notes.mid.
use performous::midi;
use tempfile::tempdir;

const TEMPO_120: &[u8] = &[0, 0xff, 0x51, 3, 0x07, 0xa1, 0x20];

fn load(data: &[u8]) -> Result<midi::types::File, &'static str> {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.mid");
    std::fs::write(&path, data).unwrap();
    midi::load(path.as_os_str().as_encoded_bytes())
}

fn track(division: u16, events: &[u8]) -> Result<midi::types::File, &'static str> {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    bytes.extend(division.to_be_bytes());
    bytes.extend(b"MTrk");
    bytes.extend((events.len() as u32 + 4).to_be_bytes());
    bytes.extend(events);
    bytes.extend([0, 0xff, 0x2f, 0]);
    load(&bytes)
}

#[test]
fn minimal_file() {
    let file = track(480, TEMPO_120).unwrap();
    assert_eq!(file.tracks.len(), 1);
    assert_eq!(file.tempochanges.len(), 1);
    assert_eq!(file.tempochanges[0].value, 500_000);
}

#[test]
fn lyric_after_a_removed_vocal_note_is_ignored() {
    let mut events = TEMPO_120.to_vec();
    events.extend(b"\0\xff\x03\x0bPART VOCALS");
    events.extend([0, 0x90, 60, 64, 16, 0x80, 60, 0]);
    // The first note ended without a lyric. A second note-off has no target.
    events.extend(b"\0\xff\x05\x02la");
    events.extend([0, 0x80, 60, 0]);
    let file = track(480, &events).unwrap();
    assert_eq!(file.tracks.len(), 1);
    assert!(file.tracks[0].lyrics.is_empty());
}

#[test]
fn chunk_larger_than_file_is_rejected() {
    let result = load(b"MThd\xff\xff\xff\xff\0\x01\0\x02\x01\xe0");
    assert_eq!(result.err(), Some("Read past the end of RIFF chunk"));
}

#[test]
fn zero_division_is_rejected() {
    assert_eq!(
        track(0, TEMPO_120).err(),
        Some("Invalid MIDI division (zero ticks per quarter note)")
    );
}

#[test]
fn missing_tempo_defaults_to_120_bpm() {
    let file = track(480, &[0, 0x90, 60, 64, 0x83, 0x60, 0x80, 60, 0]).unwrap();
    assert_eq!(file.tempochanges.len(), 1);
    assert_eq!(file.tempochanges[0].value, 500_000);
    assert_eq!(file.seconds(480), 0.5);
}

#[test]
fn first_beat_keeps_default_tempo_before_a_late_change() {
    let file = track(480, &[0x83, 0x60, 0xff, 0x51, 3, 0x0f, 0x42, 0x40]).unwrap();
    assert_eq!(file.tempochanges.len(), 2);
    assert_eq!(file.seconds(480), 0.5);
    assert_eq!(file.seconds(960), 1.5);
}
