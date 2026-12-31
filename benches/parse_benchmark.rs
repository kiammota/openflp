//! Zero-dependency benchmark measuring FLP read, lossless write, edited write, creation, and round-trip throughput.

use std::time::Instant;

use openflp::patterns::Note;
use openflp::{parse_event_stream, EventIter, FlpContainer, ParseLimits, Project};

fn build_benchmark_flp(channel_count: u16, note_count: usize, playlist_items: usize) -> Vec<u8> {
    let mut events = Vec::new();
    let ver = b"26.1.7.5654\0";
    events.push(199);
    events.push(ver.len() as u8);
    events.extend_from_slice(ver);
    events.extend_from_slice(&[172, 1, 1, 0]);
    events.push(156);
    events.extend_from_slice(&130_000u32.to_le_bytes());

    let name_u16: Vec<u8> = "Benchmark Channel\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for ch in 0..channel_count {
        events.push(64);
        events.extend_from_slice(&ch.to_le_bytes());
        events.extend_from_slice(&[21, 0]);
        events.push(203);
        events.push(name_u16.len() as u8);
        events.extend_from_slice(&name_u16);
    }

    events.push(65);
    events.extend_from_slice(&1u16.to_le_bytes());
    let mut notes = Vec::with_capacity(note_count * 24);
    for i in 0..note_count {
        notes.extend_from_slice(&((i as u32) * 24).to_le_bytes());
        notes.extend_from_slice(&0x4000u16.to_le_bytes());
        notes.extend_from_slice(&0u16.to_le_bytes());
        notes.extend_from_slice(&24u32.to_le_bytes());
        notes.extend_from_slice(&60i32.to_le_bytes());
        notes.extend_from_slice(&120u16.to_le_bytes());
        notes.extend_from_slice(&[64, 0, 64, 100, 128, 128]);
    }
    push_var_event(&mut events, 224, &notes);

    let mut pl = vec![0u8; playlist_items * 88];
    for i in 0..playlist_items {
        let base = i * 88;
        pl[base..base + 4].copy_from_slice(&((i as i32) * 96).to_le_bytes());
        pl[base + 4..base + 6].copy_from_slice(&0x5000u16.to_le_bytes());
        pl[base + 6..base + 8].copy_from_slice(&0x5001u16.to_le_bytes());
        pl[base + 8..base + 12].copy_from_slice(&96u32.to_le_bytes());
        pl[base + 12..base + 16].copy_from_slice(&499i32.to_le_bytes());
    }
    push_var_event(&mut events, 233, &pl);

    let mut out = Vec::new();
    out.extend_from_slice(b"FLhd");
    out.extend_from_slice(&6u32.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&channel_count.to_le_bytes());
    out.extend_from_slice(&96u16.to_le_bytes());
    out.extend_from_slice(b"FLdt");
    out.extend_from_slice(&(events.len() as u32).to_le_bytes());
    out.extend_from_slice(&events);
    out
}

fn push_var_event(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    let mut len = payload.len();
    loop {
        let mut b = (len & 0x7F) as u8;
        len >>= 7;
        if len != 0 {
            b |= 0x80;
        }
        out.push(b);
        if len == 0 {
            break;
        }
    }
    out.extend_from_slice(payload);
}

fn bench_case(
    label: &str,
    bytes: &[u8],
    ch_cnt: u16,
    note_cnt: usize,
    pl_cnt: usize,
    iters: usize,
) {
    let limits = ParseLimits::default();
    // Warm up allocator and CPU frequency before timing.
    for _ in 0..4 {
        let p = Project::from_bytes(bytes).unwrap();
        std::hint::black_box(p.to_bytes().unwrap().len());
    }

    let t_iter = Instant::now();
    for _ in 0..iters {
        let c = FlpContainer::parse(bytes, &limits).unwrap();
        let mut count = 0usize;
        for ev in EventIter::new(c.data_payload, c.data_offset, None) {
            count += ev.unwrap().id as usize;
        }
        std::hint::black_box(count);
    }
    let dt_iter = t_iter.elapsed();

    let t0 = Instant::now();
    for _ in 0..iters {
        let c = FlpContainer::parse(bytes, &limits).unwrap();
        let s = parse_event_stream(c.data_payload, c.data_offset, &limits, None).unwrap();
        std::hint::black_box(s.events.len());
    }
    let dt_raw = t0.elapsed();

    let t1 = Instant::now();
    for _ in 0..iters {
        let p = Project::from_bytes(bytes).unwrap();
        std::hint::black_box(p.channels.len());
    }
    let dt_sem = t1.elapsed();

    let parsed = Project::from_bytes(bytes).unwrap();
    let t2 = Instant::now();
    for _ in 0..iters {
        let out = parsed.to_bytes().unwrap();
        std::hint::black_box(out.len());
    }
    let dt_lossless = t2.elapsed();

    let mut edited = Project::from_bytes(bytes).unwrap();
    edited.set_tempo_bpm(136.0).unwrap();
    let t3 = Instant::now();
    for _ in 0..iters {
        let out = edited.to_bytes().unwrap();
        std::hint::black_box(out.len());
    }
    let dt_edited = t3.elapsed();

    let t4 = Instant::now();
    for _ in 0..iters {
        let p = Project::from_bytes(bytes).unwrap();
        let out = p.to_bytes().unwrap();
        std::hint::black_box(out.len());
    }
    let dt_rt = t4.elapsed();

    let mut created = Project::new();
    for i in 0..ch_cnt {
        created.add_sampler_channel(format!("Ch {i}"), None);
    }
    let pat = created.add_pattern("Main");
    for i in 0..note_cnt {
        created
            .add_note(pat, Note::new(0, 60, (i as u32) * 24, 24))
            .unwrap();
    }
    for i in 0..pl_cnt {
        created
            .add_playlist_pattern_clip(0, pat, (i as i32) * 96, 96, 1)
            .unwrap();
    }
    let t5 = Instant::now();
    for _ in 0..iters {
        let out = created.to_bytes().unwrap();
        std::hint::black_box(out.len());
    }
    let dt_created = t5.elapsed();

    let mb_total = (bytes.len() * iters) as f64 / (1024.0 * 1024.0);
    println!(
        "{label:18} | size={:7} B | iters={iters:4} | iter={:8.1} MiB/s | raw={:7.1} MiB/s | read={:6.1} MiB/s | lossless_w={:6.1} MiB/s | edit_w={:6.1} MiB/s | rt={:6.1} MiB/s | create_w={:7.3} ms",
        bytes.len(),
        mb_total / dt_iter.as_secs_f64(),
        mb_total / dt_raw.as_secs_f64(),
        mb_total / dt_sem.as_secs_f64(),
        mb_total / dt_lossless.as_secs_f64(),
        mb_total / dt_edited.as_secs_f64(),
        mb_total / dt_rt.as_secs_f64(),
        dt_created.as_secs_f64() * 1000.0,
    );
}

fn main() {
    let small = build_benchmark_flp(8, 64, 16);
    let medium = build_benchmark_flp(64, 2000, 500);
    let large = build_benchmark_flp(256, 20_000, 3_000);

    bench_case("small (64 notes)", &small, 8, 64, 16, 250);
    bench_case("medium (2k notes)", &medium, 64, 2000, 500, 50);
    bench_case("large (20k notes)", &large, 256, 20_000, 3_000, 15);
}
