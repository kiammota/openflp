//! Demonstrates creating a new FL Studio project and editing an existing one.

use openflp::automation::{AutomationCurveMode, AutomationPoint, AutomationTarget};
use openflp::patterns::Note;
use openflp::{Project, WriteOptions};

fn main() -> openflp::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--edit") {
        let in_path = args
            .get(2)
            .expect("usage: write_demo --edit <in.flp> <out.flp>");
        let out_path = args
            .get(3)
            .expect("usage: write_demo --edit <in.flp> <out.flp>");
        let mut project = Project::open(in_path)?;
        project.set_tempo_bpm(136.0)?;
        project.info.title = "OpenFLP Edited Demo".to_string();
        if let Some(ch) = project.channels.first_mut() {
            ch.name = "Edited Sampler".to_string();
            ch.set_volume(0.85);
        }
        project.write_file_with_options(
            out_path,
            &WriteOptions {
                allow_overwrite: true,
                ..WriteOptions::default()
            },
        )?;
        println!(
            "Edited {} -> {} ({} bytes)",
            in_path,
            out_path,
            project.to_bytes()?.len()
        );
        return Ok(());
    }

    let mut project = Project::new();
    project.set_tempo_bpm(132.0)?;
    project.info.title = "OpenFLP Created Demo".to_string();
    project.info.author = "OpenFLP".to_string();

    let kick = project.add_sampler_channel(
        "Kick",
        Some(r"%FLStudioFactoryData%\Data\Patches\Packs\Drums\Kicks\FPC Kick 01.wav".into()),
    );
    project.channels[kick as usize].mixer_track = Some(1);

    let pat = project.add_pattern("Four on the Floor");
    for step in 0..4u32 {
        project.add_note(pat, Note::new(kick, 60, step * 96, 48))?;
    }
    project.add_playlist_pattern_clip(0, pat, 0, 384, 1)?;

    let auto_ch = project.add_automation_clip(
        "Insert 1 Volume",
        vec![
            AutomationPoint {
                position_delta: 0.0,
                value: 0.4,
                tension: 0.0,
                mode: AutomationCurveMode::SingleCurve,
                flag: 0,
            },
            AutomationPoint {
                position_delta: 4.0,
                value: 0.85,
                tension: 0.0,
                mode: AutomationCurveMode::SingleCurve,
                flag: 2,
            },
        ],
    );
    project.link_automation(
        auto_ch,
        AutomationTarget::Mixer {
            insert: 1,
            slot: 0,
            param_id: 0x1fc0,
        },
        None,
    )?;
    project.add_playlist_channel_clip(0, auto_ch, 0, 384, 2)?;
    project.mixer.inserts[1].set_volume(0.8);

    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "openflp_demo_out.flp".to_string());
    project.write_file_with_options(
        &out_path,
        &WriteOptions {
            allow_overwrite: true,
            ..WriteOptions::default()
        },
    )?;
    println!("Wrote {} ({} bytes)", out_path, project.to_bytes()?.len());
    Ok(())
}
