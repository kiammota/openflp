//! Safe binary FLP serialization, lossless round-trip emission, typed editing patcher, and project builder.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::automation::{encode_init_controls, AutomationClip, AutomationPoint, LinkKind};
use crate::channels::{Channel, ChannelAdjust, ChannelParams, ChannelType};
use crate::container::{MAGIC_FLDT, MAGIC_FLHD, STANDARD_HEADER_LEN};
use crate::error::{OpenFlpError, Result};
use crate::events::{EventPayload, KnownEvent, RawEvent};
use crate::mixer::{
    encode_mixer_insert_params, encode_mixer_param_records, encode_mixer_routing, Mixer,
    MixerInsert, MixerParamRecord, MixerSend, MixerSlot, PROJECT_PLACE,
};
use crate::patterns::{encode_pattern_controllers, encode_pattern_notes, Pattern};
use crate::playlist::{
    encode_playlist_items, Arrangement, PlaylistItem, PlaylistTrack, PlaylistView, TimeMarker,
};
use crate::plugins::PluginState;
use crate::project::{Project, ProjectInfo, WorkTime};
use crate::reader::{encode_ansi_string, encode_flp_string, encode_varint_into, StringEncoding};
use crate::versions::{FlVersion, FormatProfile, MixerRoutingLayout, PlaylistItemLayout};

/// Configurable safety and overwrite behavior for FLP serialization.
///
/// Enforces size and count bounds prior to allocation and prevents accidental overwrites by
/// keeping `allow_overwrite` set to `false` by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WriteOptions {
    /// Whether [`Project::write_file_with_options`](crate::Project::write_file_with_options) may replace
    /// an existing destination file (`false` by default).
    ///
    /// When `false`, file creation uses `OpenOptions::create_new(true)` and fails with
    /// `std::io::ErrorKind::AlreadyExists` if the target path already exists.
    /// When `true`, data is staged in a unique sibling temporary file
    /// `.{file_name}.openflp-tmp-{pid}-{seq}`, flushed via `sync_all()`, and atomically renamed into
    /// place (POSIX atomic inode replacement; on Windows, rename returns an I/O sharing error if
    /// another process holds an exclusive handle on the destination).
    pub allow_overwrite: bool,
    /// Maximum total output `.flp` size in bytes (default: 512 MiB).
    pub max_file_bytes: usize,
    /// Maximum `FLdt` chunk payload length in bytes (default: 512 MiB; also capped by `u32::MAX`).
    pub max_data_chunk_bytes: usize,
    /// Maximum single variable-length event payload length in bytes (default: 256 MiB).
    pub max_event_payload_bytes: usize,
    /// Maximum number of events permitted in the output stream (default: `2_000_000`).
    pub max_events: usize,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            allow_overwrite: false,
            max_file_bytes: 512 * 1024 * 1024,
            max_data_chunk_bytes: 512 * 1024 * 1024,
            max_event_payload_bytes: 256 * 1024 * 1024,
            max_events: 2_000_000,
        }
    }
}

/// Top-level entrypoint used by [`Project::to_bytes_with_options`].
pub(crate) fn serialize_project(project: &Project, options: &WriteOptions) -> Result<Vec<u8>> {
    if project.raw_events.is_empty() {
        validate_common_invariants(project)?;
        let events = build_canonical_events(project)?;
        return serialize_stream(
            project,
            project.header.channel_count,
            &events,
            &project.trailing_bytes,
            options,
        );
    }

    let baseline = project.interpret_baseline();
    if is_semantically_identical(project, &baseline) {
        return serialize_stream(
            project,
            project.header.channel_count,
            &project.raw_events,
            &project.trailing_bytes,
            options,
        );
    }

    validate_edit_invariants(project, &baseline)?;
    let patched = patch_raw_events(project, &baseline)?;
    let header_channels = if project.channels.len() != baseline.channels.len()
        && project.header.channel_count == baseline.header.channel_count
    {
        u16::try_from(project.channels.len()).unwrap_or(u16::MAX)
    } else {
        project.header.channel_count
    };

    serialize_stream(
        project,
        header_channels,
        &patched,
        &project.trailing_bytes,
        options,
    )
}

#[inline]
fn f32_bit_eq(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

#[inline]
fn f64_bit_eq(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

#[inline]
fn opt_f32_bit_eq(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x.to_bits() == y.to_bits(),
        (None, None) => true,
        _ => false,
    }
}

#[inline]
fn opt_f64_bit_eq(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x.to_bits() == y.to_bits(),
        (None, None) => true,
        _ => false,
    }
}

fn work_time_eq(a: Option<WorkTime>, b: Option<WorkTime>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            f64_bit_eq(x.started_days, y.started_days) && f64_bit_eq(x.spent_days, y.spent_days)
        }
        (None, None) => true,
        _ => false,
    }
}

fn playlist_view_eq(a: Option<&PlaylistView>, b: Option<&PlaylistView>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.scroll_x == y.scroll_x
                && x.scroll_y == y.scroll_y
                && opt_f64_bit_eq(x.zoom_x, y.zoom_x)
                && x.raw == y.raw
        }
        (None, None) => true,
        _ => false,
    }
}

fn project_info_eq(a: &ProjectInfo, b: &ProjectInfo) -> bool {
    a.title == b.title
        && a.author == b.author
        && a.genre == b.genre
        && a.url == b.url
        && a.comments == b.comments
        && a.comments_rtf == b.comments_rtf
        && a.data_path == b.data_path
        && a.data_folder_mode == b.data_folder_mode
        && a.host_app == b.host_app
        && a.license_key == b.license_key
        && a.build == b.build
        && f64_bit_eq(a.tempo_bpm, b.tempo_bpm)
        && a.time_signature == b.time_signature
        && a.bar_as_signature == b.bar_as_signature
        && a.current_pattern == b.current_pattern
        && a.current_arrangement == b.current_arrangement
        && a.groups == b.groups
        && a.current_group == b.current_group
        && a.loop_active == b.loop_active
        && a.show_info == b.show_info
        && a.shuffle == b.shuffle
        && a.panning_law == b.panning_law
        && a.fast_declick == b.fast_declick
        && a.auto_crossfades == b.auto_crossfades
        && a.performance_mode == b.performance_mode
        && a.main_pitch == b.main_pitch
        && a.master_volume_raw == b.master_volume_raw
        && a.play_truncated_notes == b.play_truncated_notes
        && playlist_view_eq(a.playlist_view.as_ref(), b.playlist_view.as_ref())
        && a.scale_highlight == b.scale_highlight
        && work_time_eq(a.work_time, b.work_time)
        && a.raw_timestamp == b.raw_timestamp
}

fn channel_params_eq(a: &Option<ChannelParams>, b: &Option<ChannelParams>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.remove_dc == y.remove_dc
                && x.echo_ping_pong == y.echo_ping_pong
                && x.echo_fat == y.echo_fat
                && x.follow_main_pitch == y.follow_main_pitch
                && x.arp_direction == y.arp_direction
                && x.arp_range == y.arp_range
                && x.arp_chord == y.arp_chord
                && x.arp_time_raw == y.arp_time_raw
                && x.arp_gate_raw == y.arp_gate_raw
                && x.arp_slide == y.arp_slide
                && x.add_to_key == y.add_to_key
                && x.gate_raw == y.gate_raw
                && x.key_range == y.key_range
                && x.layer_crossfade == y.layer_crossfade
                && x.normalize == y.normalize
                && x.reverse_polarity == y.reverse_polarity
                && x.declick_mode == y.declick_mode
                && x.crossfade == y.crossfade
                && x.trim_threshold == y.trim_threshold
                && x.arp_repeat == y.arp_repeat
                && opt_f32_bit_eq(x.stretch_time_192, y.stretch_time_192)
                && x.stretch_pitch_cents == y.stretch_pitch_cents
                && x.stretch_multiplier_raw == y.stretch_multiplier_raw
                && x.stretch_mode == y.stretch_mode
                && opt_f64_bit_eq(x.sample_start, y.sample_start)
                && opt_f64_bit_eq(x.sample_length, y.sample_length)
                && opt_f64_bit_eq(x.sample_start_offset, y.sample_start_offset)
                && x.loop_follows_reverse == y.loop_follows_reverse
        }
        (None, None) => true,
        _ => false,
    }
}

fn channel_adjust_eq(a: Option<ChannelAdjust>, b: Option<ChannelAdjust>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            f32_bit_eq(x.pan_offset, y.pan_offset)
                && f32_bit_eq(x.volume_offset, y.volume_offset)
                && f32_bit_eq(x.mod_x_offset, y.mod_x_offset)
                && f32_bit_eq(x.mod_y_offset, y.mod_y_offset)
        }
        (None, None) => true,
        _ => false,
    }
}

fn channel_eq(a: &Channel, b: &Channel) -> bool {
    a.index == b.index
        && a.channel_type == b.channel_type
        && a.name == b.name
        && a.enabled == b.enabled
        && a.zipped == b.zipped
        && a.locked == b.locked
        && a.color == b.color
        && a.icon == b.icon
        && a.mixer_track == b.mixer_track
        && a.group_index == b.group_index
        && a.group_name == b.group_name
        && a.raw_volume == b.raw_volume
        && opt_f32_bit_eq(a.volume, b.volume)
        && a.raw_pan == b.raw_pan
        && opt_f32_bit_eq(a.pan, b.pan)
        && a.raw_pitch == b.raw_pitch
        && a.fine_tune_cents == b.fine_tune_cents
        && a.root_note == b.root_note
        && a.pitch_range == b.pitch_range
        && a.time_shift == b.time_shift
        && a.swing_share == b.swing_share
        && a.layer_children == b.layer_children
        && a.loop_points == b.loop_points
        && a.loop_points_i64 == b.loop_points_i64
        && a.sampler_flags == b.sampler_flags
        && a.layer_flags == b.layer_flags
        && a.truncate_swing == b.truncate_swing
        && a.custom_color == b.custom_color
        && a.sample == b.sample
        && a.plugin == b.plugin
        && a.echo == b.echo
        && channel_adjust_eq(a.adjust, b.adjust)
        && a.polyphony == b.polyphony
        && a.tracking_volume == b.tracking_volume
        && a.tracking_key == b.tracking_key
        && a.envelopes == b.envelopes
        && channel_params_eq(&a.params, &b.params)
        && a.raw_params == b.raw_params
        && a.raw_polyphony == b.raw_polyphony
        && a.raw_levels == b.raw_levels
        && a.raw_filter == b.raw_filter
        && a.raw_envelopes == b.raw_envelopes
}

fn playlist_track_eq(a: &PlaylistTrack, b: &PlaylistTrack) -> bool {
    a.index == b.index
        && a.name == b.name
        && a.color == b.color
        && a.icon == b.icon
        && a.enabled == b.enabled
        && opt_f32_bit_eq(a.height, b.height)
        && a.locked_flag == b.locked_flag
        && a.grouped == b.grouped
        && a.locked == b.locked
        && a.collapsed == b.collapsed
        && a.track_link == b.track_link
        && a.performance == b.performance
        && a.raw_info == b.raw_info
}

fn playlist_item_eq(a: &PlaylistItem, b: &PlaylistItem) -> bool {
    a.position == b.position
        && a.pattern_base == b.pattern_base
        && a.raw_item_id == b.raw_item_id
        && a.kind == b.kind
        && a.length == b.length
        && a.raw_track_index == b.raw_track_index
        && a.track_index == b.track_index
        && a.group == b.group
        && a.flags == b.flags
        && f32_bit_eq(a.start_offset, b.start_offset)
        && f32_bit_eq(a.end_offset, b.end_offset)
        && a.unique_id == b.unique_id
        && opt_f32_bit_eq(a.fade_in, b.fade_in)
        && opt_f32_bit_eq(a.fade_in_tension, b.fade_in_tension)
        && opt_f32_bit_eq(a.fade_out, b.fade_out)
        && opt_f32_bit_eq(a.fade_out_tension, b.fade_out_tension)
        && opt_f32_bit_eq(a.gain, b.gain)
        && a.fade_flags == b.fade_flags
        && opt_f64_bit_eq(a.stretch_ratio, b.stretch_ratio)
        && a.crossfade_target == b.crossfade_target
        && a.raw_extended == b.raw_extended
}

fn arrangement_eq(a: &Arrangement, b: &Arrangement) -> bool {
    a.index == b.index
        && a.name == b.name
        && a.tracks.len() == b.tracks.len()
        && a.tracks
            .iter()
            .zip(&b.tracks)
            .all(|(x, y)| playlist_track_eq(x, y))
        && a.items.len() == b.items.len()
        && a.items
            .iter()
            .zip(&b.items)
            .all(|(x, y)| playlist_item_eq(x, y))
        && a.markers == b.markers
        && a.raw_summary == b.raw_summary
}

fn mixer_slot_eq(a: &MixerSlot, b: &MixerSlot) -> bool {
    a.index == b.index
        && a.name == b.name
        && a.color == b.color
        && a.icon == b.icon
        && a.enabled == b.enabled
        && a.mix_raw == b.mix_raw
        && opt_f32_bit_eq(a.mix, b.mix)
        && a.plugin == b.plugin
}

fn mixer_send_eq(a: &MixerSend, b: &MixerSend) -> bool {
    a.target == b.target && a.level_raw == b.level_raw && f32_bit_eq(a.level, b.level)
}

fn mixer_insert_eq(a: &MixerInsert, b: &MixerInsert) -> bool {
    a.index == b.index
        && a.name == b.name
        && a.color == b.color
        && a.icon == b.icon
        && a.input == b.input
        && a.output == b.output
        && a.rec_source == b.rec_source
        && a.monitor_mode == b.monitor_mode
        && a.flags_byte == b.flags_byte
        && a.route_to_master == b.route_to_master
        && a.raw_params == b.raw_params
        && a.param_flags == b.param_flags
        && opt_f32_bit_eq(a.latency_out_ms, b.latency_out_ms)
        && opt_f32_bit_eq(a.latency_in_ms, b.latency_in_ms)
        && a.routed_to == b.routed_to
        && a.raw_routing == b.raw_routing
        && a.slots.len() == b.slots.len()
        && a.slots
            .iter()
            .zip(&b.slots)
            .all(|(x, y)| mixer_slot_eq(x, y))
        && a.volume_raw == b.volume_raw
        && opt_f32_bit_eq(a.volume, b.volume)
        && a.pan_raw == b.pan_raw
        && opt_f32_bit_eq(a.pan, b.pan)
        && a.stereo_separation_raw == b.stereo_separation_raw
        && opt_f32_bit_eq(a.stereo_separation, b.stereo_separation)
        && a.eq_gains_raw == b.eq_gains_raw
        && a.eq_freqs_raw == b.eq_freqs_raw
        && a.eq_bandwidths_raw == b.eq_bandwidths_raw
        && a.sends.len() == b.sends.len()
        && a.sends
            .iter()
            .zip(&b.sends)
            .all(|(x, y)| mixer_send_eq(x, y))
}

fn mixer_eq(a: &Mixer, b: &Mixer) -> bool {
    a.declared_insert_count == b.declared_insert_count
        && a.current_insert == b.current_insert
        && a.inserts.len() == b.inserts.len()
        && a.inserts
            .iter()
            .zip(&b.inserts)
            .all(|(x, y)| mixer_insert_eq(x, y))
        && a.raw_param_records == b.raw_param_records
}

fn automation_point_eq(a: &AutomationPoint, b: &AutomationPoint) -> bool {
    f64_bit_eq(a.position_delta, b.position_delta)
        && f64_bit_eq(a.value, b.value)
        && f32_bit_eq(a.tension, b.tension)
        && a.mode == b.mode
        && a.flag == b.flag
}

fn automation_clip_eq(a: &AutomationClip, b: &AutomationClip) -> bool {
    a.channel_index == b.channel_index
        && a.name == b.name
        && a.declared_points == b.declared_points
        && a.points.len() == b.points.len()
        && a.points
            .iter()
            .zip(&b.points)
            .all(|(x, y)| automation_point_eq(x, y))
        && a.lfo == b.lfo
        && a.raw_targets == b.raw_targets
        && a.targets == b.targets
        && a.raw_data == b.raw_data
}

fn is_semantically_identical(a: &Project, b: &Project) -> bool {
    a.header == b.header
        && a.version == b.version
        && a.raw_version_string == b.raw_version_string
        && a.profile == b.profile
        && project_info_eq(&a.info, &b.info)
        && a.channels.len() == b.channels.len()
        && a.channels
            .iter()
            .zip(&b.channels)
            .all(|(x, y)| channel_eq(x, y))
        && a.patterns == b.patterns
        && a.arrangements.len() == b.arrangements.len()
        && a.arrangements
            .iter()
            .zip(&b.arrangements)
            .all(|(x, y)| arrangement_eq(x, y))
        && a.markers == b.markers
        && mixer_eq(&a.mixer, &b.mixer)
        && a.automations.len() == b.automations.len()
        && a.automations
            .iter()
            .zip(&b.automations)
            .all(|(x, y)| automation_clip_eq(x, y))
        && a.automation_links == b.automation_links
        && a.remote_links == b.remote_links
        && a.init_controls == b.init_controls
        && a.unknown_events == b.unknown_events
}

fn validate_common_invariants(project: &Project) -> Result<()> {
    if project.header.ppq == 0 {
        return Err(OpenFlpError::InvalidWriteValue {
            field: "header.ppq",
            reason: "PPQ timebase cannot be zero".to_string(),
        });
    }
    if !project.info.tempo_bpm.is_finite() || project.info.tempo_bpm <= 0.0 {
        return Err(OpenFlpError::InvalidWriteValue {
            field: "info.tempo_bpm",
            reason: "tempo_bpm must be positive and finite".to_string(),
        });
    }
    let triplet = project
        .version
        .as_ref()
        .map(|v| v.triplet())
        .unwrap_or((26, 2, 0));
    if project.arrangements.len() > 1 && triplet < (20, 0, 0) {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Multiple Playlist Arrangements",
            reason: "FL < 20.0 supports only one arrangement".to_string(),
        });
    }
    for ins in &project.mixer.inserts {
        for slot in &ins.slots {
            if usize::from(slot.index) >= project.profile.max_mixer_slots {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "MixerSlot index >= profile.max_mixer_slots",
                    reason: format!(
                        "slot index {} exceeds target profile maximum ({})",
                        slot.index, project.profile.max_mixer_slots
                    ),
                });
            }
        }
        for &target in &ins.routed_to {
            match project.profile.mixer_routing_layout {
                MixerRoutingLayout::Fixed105 if target >= 105 => {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "Mixer routing target >= 105",
                        reason: "FL 10 - 12.5 Fixed105 routing only supports 0..104".to_string(),
                    });
                }
                MixerRoutingLayout::Fixed127 if target >= 127 => {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "Mixer routing target >= 127",
                        reason: "FL 12.9 - 24.1 Fixed127 routing only supports 0..126".to_string(),
                    });
                }
                _ => {}
            }
        }
        for send in &ins.sends {
            if project.profile.mixer_place_base == 0x2000 && send.target > 126 {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "MixerSend target > 126",
                    reason: "FL < 24.2 (0x2000 place base) cannot encode send targets > 126"
                        .to_string(),
                });
            } else if send.target > 0x3FF {
                return Err(OpenFlpError::InvalidWriteValue {
                    field: "mixer.inserts[].sends[].target",
                    reason: "send target exceeds 0x3FF maximum".to_string(),
                });
            }
        }
    }
    for pat in &project.patterns {
        if pat.index == 0 {
            return Err(OpenFlpError::InvalidWriteValue {
                field: "patterns[].index",
                reason: "FL Studio pattern indices are 1-based (>= 1)".to_string(),
            });
        }
    }
    Ok(())
}

fn validate_edit_invariants(project: &Project, baseline: &Project) -> Result<()> {
    if project.header.ppq == 0 {
        return Err(OpenFlpError::InvalidWriteValue {
            field: "header.ppq",
            reason: "PPQ timebase cannot be zero".to_string(),
        });
    }
    if !project.info.tempo_bpm.is_finite() || project.info.tempo_bpm <= 0.0 {
        return Err(OpenFlpError::InvalidWriteValue {
            field: "info.tempo_bpm",
            reason: "tempo_bpm must be positive and finite".to_string(),
        });
    }
    let triplet = project
        .version
        .as_ref()
        .map(|v| v.triplet())
        .unwrap_or((26, 2, 0));
    if project.arrangements.len() > baseline.arrangements.len()
        && project.arrangements.len() > 1
        && triplet < (20, 0, 0)
    {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Multiple Playlist Arrangements",
            reason: "FL < 20.0 supports only one arrangement".to_string(),
        });
    }
    if project.unknown_events != baseline.unknown_events {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Direct mutation of unknown_events summary",
            reason: "mutate semantic fields rather than the derived unknown_events index"
                .to_string(),
        });
    }
    if project.remote_links != baseline.remote_links {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Direct mutation of remote_links",
            reason: "remote controller links (eid 226) are preserved read-only in 0.1.0"
                .to_string(),
        });
    }
    if project.init_controls != baseline.init_controls {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Direct mutation of init_controls",
            reason:
                "mutate semantic MixerInsert or Channel levels instead of derived init_controls"
                    .to_string(),
        });
    }
    if project.profile != baseline.profile {
        return Err(OpenFlpError::UnsupportedWrite {
            feature: "Cross-version FormatProfile mutation during edit",
            reason: "use Project::new_for_series for creating a different era layout".to_string(),
        });
    }
    for (idx, ch) in project.channels.iter().enumerate() {
        let base_ch = baseline
            .channels
            .iter()
            .find(|b| b.index == ch.index)
            .or_else(|| baseline.channels.get(idx));
        if let Some(base_ch) = base_ch {
            if ch.plugin.wrapper != base_ch.plugin.wrapper
                && ch.plugin.state == base_ch.plugin.state
            {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "FruityWrapperInfo direct mutation without PluginState::state",
                    reason: "opaque Fruity Wrapper TLV blob cannot be patched partially"
                        .to_string(),
                });
            }
        }
    }
    for (ins_idx, ins) in project.mixer.inserts.iter().enumerate() {
        let base_ins = baseline
            .mixer
            .inserts
            .iter()
            .find(|b| b.index == ins.index)
            .or_else(|| baseline.mixer.inserts.get(ins_idx));
        for (slot_idx, slot) in ins.slots.iter().enumerate() {
            let base_slot = base_ins.and_then(|b| {
                b.slots
                    .iter()
                    .find(|s| s.index == slot.index)
                    .or_else(|| b.slots.get(slot_idx))
            });
            if let Some(bs) = base_slot {
                if slot.plugin.wrapper != bs.plugin.wrapper && slot.plugin.state == bs.plugin.state
                {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature:
                            "MixerSlot FruityWrapperInfo direct mutation without PluginState::state",
                        reason: "opaque Fruity Wrapper TLV blob cannot be patched partially"
                            .to_string(),
                    });
                }
            }
            if base_slot.map_or(true, |b| b.index != slot.index)
                && usize::from(slot.index) >= project.profile.max_mixer_slots
            {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "MixerSlot index >= profile.max_mixer_slots",
                    reason: format!(
                        "slot index {} exceeds target profile maximum ({})",
                        slot.index, project.profile.max_mixer_slots
                    ),
                });
            }
        }
        if base_ins.map_or(true, |b| b.routed_to != ins.routed_to) {
            for &target in &ins.routed_to {
                match project.profile.mixer_routing_layout {
                    MixerRoutingLayout::Fixed105 if target >= 105 => {
                        return Err(OpenFlpError::UnsupportedWrite {
                            feature: "Mixer routing target >= 105",
                            reason: "FL 10 - 12.5 Fixed105 routing only supports 0..104"
                                .to_string(),
                        });
                    }
                    MixerRoutingLayout::Fixed127 if target >= 127 => {
                        return Err(OpenFlpError::UnsupportedWrite {
                            feature: "Mixer routing target >= 127",
                            reason: "FL 12.9 - 24.1 Fixed127 routing only supports 0..126"
                                .to_string(),
                        });
                    }
                    _ => {}
                }
            }
        }
        for send in &ins.sends {
            if base_ins.map_or(true, |b| !b.sends.iter().any(|bs| bs.target == send.target)) {
                if project.profile.mixer_place_base == 0x2000 && send.target > 126 {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "MixerSend target > 126",
                        reason: "FL < 24.2 (0x2000 place base) cannot encode send targets > 126"
                            .to_string(),
                    });
                } else if send.target > 0x3FF {
                    return Err(OpenFlpError::InvalidWriteValue {
                        field: "mixer.inserts[].sends[].target",
                        reason: "send target exceeds 0x3FF maximum".to_string(),
                    });
                }
            }
        }
    }
    for (pat_idx, pat) in project.patterns.iter().enumerate() {
        let base_pat = baseline.patterns.get(pat_idx);
        if base_pat.map_or(true, |b| b.index != pat.index) && pat.index == 0 {
            return Err(OpenFlpError::InvalidWriteValue {
                field: "patterns[].index",
                reason: "FL Studio pattern indices are 1-based (>= 1)".to_string(),
            });
        }
    }
    if project.automation_links == baseline.automation_links {
        for clip in &project.automations {
            if let Some(base_clip) = baseline
                .automations
                .iter()
                .find(|a| a.channel_index == clip.channel_index)
            {
                if clip.targets != base_clip.targets || clip.raw_targets != base_clip.raw_targets {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "AutomationClip::targets direct mutation without automation_links",
                        reason: "use project.link_automation or edit project.automation_links"
                            .to_string(),
                    });
                }
            }
        }
    }
    Ok(())
}

// ---------- Low-level RawEvent helpers ----------

fn ev_byte(id: u8, val: u8) -> RawEvent {
    RawEvent {
        index: 0,
        offset: 0,
        id,
        payload: EventPayload::Byte(val),
        raw_varint: None,
    }
}

fn ev_word(id: u8, val: u16) -> RawEvent {
    RawEvent {
        index: 0,
        offset: 0,
        id,
        payload: EventPayload::Word(val),
        raw_varint: None,
    }
}

fn ev_dword(id: u8, val: u32) -> RawEvent {
    RawEvent {
        index: 0,
        offset: 0,
        id,
        payload: EventPayload::DWord(val),
        raw_varint: None,
    }
}

fn ev_bytes(id: u8, bytes: Vec<u8>) -> RawEvent {
    RawEvent {
        index: 0,
        offset: 0,
        id,
        payload: EventPayload::Bytes(Arc::from(bytes)),
        raw_varint: None,
    }
}

fn ev_text(id: u8, text: &str, enc: StringEncoding) -> RawEvent {
    let encoded = if id == 199 || id == 198 {
        encode_ansi_string(text)
    } else {
        encode_flp_string(text, enc)
    };
    ev_bytes(id, encoded)
}

fn set_u32_payload(ev: &mut RawEvent, val: u32) {
    ev.raw_varint = None;
    match &mut ev.payload {
        EventPayload::Byte(b) => *b = val as u8,
        EventPayload::Word(w) => *w = val as u16,
        EventPayload::ThreeBytes(arr) => {
            let b = val.to_le_bytes();
            *arr = [b[0], b[1], b[2]];
        }
        EventPayload::DWord(d) => *d = val,
        EventPayload::Bytes(arc) => *arc = Arc::from(val.to_le_bytes().to_vec()),
    }
}

fn set_text_payload(ev: &mut RawEvent, text: &str, enc: StringEncoding) {
    ev.raw_varint = None;
    let encoded = if ev.id == 199 || ev.id == 198 {
        encode_ansi_string(text)
    } else {
        encode_flp_string(text, enc)
    };
    ev.payload = EventPayload::Bytes(Arc::from(encoded));
}

fn set_bytes_payload(ev: &mut RawEvent, bytes: Vec<u8>) {
    ev.raw_varint = None;
    ev.payload = EventPayload::Bytes(Arc::from(bytes));
}

// ---------- Value resolution helpers (semantic float vs raw synchronization) ----------

fn resolve_u16_with_float(
    cur_f: Option<f32>,
    base_f: Option<f32>,
    cur_raw: Option<u16>,
    base_raw: Option<u16>,
    scale: f32,
    offset: f32,
    max_val: f32,
) -> Option<u16> {
    if cur_f != base_f {
        cur_f.map(|v| (v * scale + offset).round().clamp(0.0, max_val) as u16)
    } else if cur_raw != base_raw {
        cur_raw
    } else {
        cur_raw.or_else(|| cur_f.map(|v| (v * scale + offset).round().clamp(0.0, max_val) as u16))
    }
}

fn resolve_i32_with_float(
    cur_f: Option<f32>,
    base_f: Option<f32>,
    cur_raw: Option<i32>,
    base_raw: Option<i32>,
    scale: f32,
) -> Option<i32> {
    if cur_f != base_f {
        cur_f.map(|v| (v * scale).round() as i32)
    } else if cur_raw != base_raw {
        cur_raw
    } else {
        cur_raw.or_else(|| cur_f.map(|v| (v * scale).round() as i32))
    }
}

fn build_marker_events(markers: &[TimeMarker], enc: StringEncoding) -> Vec<RawEvent> {
    let mut out = Vec::new();
    for m in markers {
        let raw_148 = (u32::from(m.action.to_u8()) << 24) | (m.position & 0x00FF_FFFF);
        out.push(ev_dword(148, raw_148));
        if let Some(num) = m.numerator {
            out.push(ev_byte(33, num));
        }
        if let Some(den) = m.denominator {
            out.push(ev_byte(34, den));
        }
        if let Some(flag) = m.marker_flag {
            out.push(ev_byte(45, flag));
        }
        if let Some(root) = m.root_note {
            out.push(ev_byte(46, root));
        }
        if let Some(scale) = m.scale_mask {
            out.push(ev_word(101, scale));
        }
        if let Some(scale_idx) = m.scale_index {
            out.push(ev_dword(168, scale_idx as u32));
        }
        out.push(ev_text(205, &m.name, enc));
    }
    out
}

fn is_marker_event(id: u8) -> bool {
    matches!(id, 148 | 33 | 34 | 45 | 46 | 101 | 168 | 205)
}

// ---------- Existing FLP Stream Patcher ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopSection {
    Global,
    Channel(usize),
    Pattern(usize),
    Arrangement(usize),
    MixerInsert(usize),
    End,
}

struct SectionBlocks {
    global_head: Vec<RawEvent>,
    channels: Vec<Vec<RawEvent>>,
    patterns: Vec<Vec<RawEvent>>,
    arrangements: Vec<Vec<RawEvent>>,
    inserts: Vec<Vec<RawEvent>>,
    tail: Vec<RawEvent>,
    /// Tracks top-level section order so unchanged layout sections emit in exact original sequence.
    order: Vec<TopSection>,
}

fn split_into_sections(raw_events: &[RawEvent]) -> SectionBlocks {
    let mut blocks = SectionBlocks {
        global_head: Vec::new(),
        channels: Vec::new(),
        patterns: Vec::new(),
        arrangements: Vec::new(),
        inserts: Vec::new(),
        tail: Vec::new(),
        order: Vec::new(),
    };

    let mut current = TopSection::Global;
    blocks.order.push(TopSection::Global);
    let mut seen_mixer = false;

    for ev in raw_events {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::NewChannel) => {
                let idx = blocks.channels.len();
                blocks.channels.push(vec![ev.clone()]);
                current = TopSection::Channel(idx);
                blocks.order.push(current);
            }
            Some(KnownEvent::NewPattern) => {
                let idx = blocks.patterns.len();
                blocks.patterns.push(vec![ev.clone()]);
                current = TopSection::Pattern(idx);
                blocks.order.push(current);
            }
            Some(KnownEvent::NewArrangement) => {
                let idx = blocks.arrangements.len();
                blocks.arrangements.push(vec![ev.clone()]);
                current = TopSection::Arrangement(idx);
                blocks.order.push(current);
            }
            Some(KnownEvent::MixerInsertParams) => {
                seen_mixer = true;
                let idx = blocks.inserts.len();
                blocks.inserts.push(vec![ev.clone()]);
                current = TopSection::MixerInsert(idx);
                blocks.order.push(current);
            }
            Some(
                KnownEvent::MixerParams
                | KnownEvent::WindowLayoutId
                | KnownEvent::ScaleHighlight
                | KnownEvent::FileEnd,
            ) if seen_mixer => {
                current = TopSection::End;
                blocks.tail.push(ev.clone());
            }
            _ => match current {
                TopSection::Global => blocks.global_head.push(ev.clone()),
                TopSection::Channel(i) => blocks.channels[i].push(ev.clone()),
                TopSection::Pattern(i) => blocks.patterns[i].push(ev.clone()),
                TopSection::Arrangement(i) => blocks.arrangements[i].push(ev.clone()),
                TopSection::MixerInsert(i) => blocks.inserts[i].push(ev.clone()),
                TopSection::End => blocks.tail.push(ev.clone()),
            },
        }
    }

    blocks
}

fn patch_raw_events(project: &Project, baseline: &Project) -> Result<Vec<RawEvent>> {
    let mut blocks = split_into_sections(&project.raw_events);
    let enc = project.profile.string_encoding;

    // 1. Patch global section if info, global markers, groups, init_controls, remote_links, or automation_links changed.
    let global_markers = global_only_markers(project);
    let base_global_markers = global_only_markers(baseline);
    patch_global_head(
        &mut blocks.global_head,
        project,
        baseline,
        &global_markers,
        &base_global_markers,
        enc,
    )?;

    // Ensure arrangements[0] if project created arrangements when original had implicit arrangement 0 only.
    // Build channels (update existing matched by index + append newly added channels).
    let mut new_channels = Vec::with_capacity(project.channels.len());
    for (ci, ch) in project.channels.iter().enumerate() {
        let auto_cur = project
            .automations
            .iter()
            .find(|a| a.channel_index == ch.index);
        let orig_match = baseline
            .channels
            .get(ci)
            .filter(|bc| bc.index == ch.index)
            .map(|_| ci)
            .or_else(|| baseline.channels.iter().position(|bc| bc.index == ch.index))
            .or_else(|| (ci < blocks.channels.len()).then_some(ci))
            .and_then(|orig_i| {
                Some((
                    orig_i,
                    blocks.channels.get(orig_i)?,
                    baseline.channels.get(orig_i)?,
                ))
            });
        if let Some((_orig_i, orig_ev, base_ch)) = orig_match {
            let base_auto = baseline
                .automations
                .iter()
                .find(|a| a.channel_index == base_ch.index);
            let auto_same = match (auto_cur, base_auto) {
                (Some(x), Some(y)) => automation_clip_eq(x, y),
                (None, None) => true,
                _ => false,
            };
            if channel_eq(ch, base_ch) && auto_same {
                new_channels.push(orig_ev.clone());
            } else {
                new_channels.push(patch_channel_events(
                    orig_ev,
                    ch,
                    base_ch,
                    auto_cur,
                    base_auto,
                    &project.profile,
                )?);
            }
        } else {
            new_channels.push(build_channel_events(ch, auto_cur, &project.profile)?);
        }
    }

    // Build patterns.
    let mut new_patterns = Vec::with_capacity(project.patterns.len());
    for (pi, pat) in project.patterns.iter().enumerate() {
        let orig_match = baseline
            .patterns
            .get(pi)
            .filter(|bp| bp.index == pat.index)
            .map(|_| pi)
            .or_else(|| {
                baseline
                    .patterns
                    .iter()
                    .position(|bp| bp.index == pat.index)
            })
            .or_else(|| (pi < blocks.patterns.len()).then_some(pi))
            .and_then(|orig_i| {
                Some((
                    orig_i,
                    blocks.patterns.get(orig_i)?,
                    baseline.patterns.get(orig_i)?,
                ))
            });
        if let Some((_orig_i, orig_ev, base_pat)) = orig_match {
            if pat == base_pat {
                new_patterns.push(orig_ev.clone());
            } else {
                new_patterns.push(patch_pattern_events(orig_ev, pat, base_pat, enc));
            }
        } else {
            new_patterns.push(build_pattern_events(pat, enc));
        }
    }

    // Build arrangements (Note: legacy FL < 20 omits `eid 99`, placing `eid 233/238` inline in stream).
    let legacy_inline_arrangement =
        blocks.arrangements.is_empty() && baseline.arrangements.len() <= 1;
    let mut new_arrangements = Vec::with_capacity(project.arrangements.len());
    if legacy_inline_arrangement {
        if let Some(arr0) = project.arrangements.first() {
            let arr_same = baseline
                .arrangements
                .first()
                .is_some_and(|b0| arrangement_eq(arr0, b0));
            if !arr_same {
                // Patch any inline 233/238/239/43 events inside existing global/pattern/channel blocks.
                let encoded_items = if arr0.items.is_empty() {
                    Some(Vec::new())
                } else {
                    Some(encode_playlist_items(
                        &arr0.items,
                        project.profile.playlist_item_layout,
                        project.profile.default_playlist_tracks,
                    )?)
                };
                if let Some(bytes) = encoded_items {
                    let mut patched_inline = false;
                    for sec_evs in std::iter::once(&mut blocks.global_head)
                        .chain(new_channels.iter_mut())
                        .chain(new_patterns.iter_mut())
                    {
                        for ev in sec_evs.iter_mut() {
                            if ev.id == 233 {
                                set_bytes_payload(ev, bytes.clone());
                                patched_inline = true;
                            }
                        }
                    }
                    if !patched_inline && !arr0.items.is_empty() {
                        new_arrangements.push(build_arrangement_events(arr0, &project.profile)?);
                    }
                }
            }
        }
        for arr in project.arrangements.iter().skip(1) {
            new_arrangements.push(build_arrangement_events(arr, &project.profile)?);
        }
    } else {
        for (ai, arr) in project.arrangements.iter().enumerate() {
            let orig_match = baseline
                .arrangements
                .get(ai)
                .filter(|ba| ba.index == arr.index)
                .map(|_| ai)
                .or_else(|| {
                    baseline
                        .arrangements
                        .iter()
                        .position(|ba| ba.index == arr.index)
                })
                .or_else(|| (ai < blocks.arrangements.len()).then_some(ai))
                .and_then(|orig_i| {
                    Some((
                        orig_i,
                        blocks.arrangements.get(orig_i)?,
                        baseline.arrangements.get(orig_i)?,
                    ))
                });
            if let Some((_orig_i, orig_ev, base_arr)) = orig_match {
                if arrangement_eq(arr, base_arr) {
                    new_arrangements.push(orig_ev.clone());
                } else {
                    new_arrangements.push(patch_arrangement_events(
                        orig_ev,
                        arr,
                        base_arr,
                        &project.profile,
                    )?);
                }
            } else {
                new_arrangements.push(build_arrangement_events(arr, &project.profile)?);
            }
        }
    }

    // Build mixer inserts.
    let pre_12_8 = project
        .version
        .as_ref()
        .is_some_and(|v| (v.major, v.minor) < (12, 8));
    let legacy_slots = project
        .version
        .as_ref()
        .is_some_and(FlVersion::uses_legacy_mixer_slots);
    let uses_eid53 = project
        .version
        .as_ref()
        .is_some_and(FlVersion::uses_dynamic_slot_count);
    let mut new_inserts = Vec::with_capacity(project.mixer.inserts.len());
    for (ii, ins) in project.mixer.inserts.iter().enumerate() {
        if let (Some(orig_ev), Some(base_ins)) =
            (blocks.inserts.get(ii), baseline.mixer.inserts.get(ii))
        {
            if mixer_insert_eq(ins, base_ins) {
                new_inserts.push(orig_ev.clone());
            } else {
                new_inserts.push(patch_mixer_insert_events(
                    orig_ev,
                    ins,
                    base_ins,
                    &project.profile,
                    pre_12_8,
                    legacy_slots,
                )?);
            }
        } else {
            new_inserts.push(build_mixer_insert_events(
                ins,
                &project.profile,
                pre_12_8,
                legacy_slots,
                uses_eid53,
            )?);
        }
    }

    // Patch tail (`eid 225` MixerParams, WindowLayoutId, ScaleHighlight, FileEnd).
    patch_tail_events(&mut blocks.tail, project, baseline)?;

    // Reassemble respecting original top-level section layout, appending newly added items before the next category.
    let mut out = Vec::with_capacity(project.raw_events.len());
    let mut ch_emitted = 0usize;
    let mut pat_emitted = 0usize;
    let mut arr_emitted = 0usize;
    let mut ins_emitted = 0usize;

    let last_ch_pos = blocks
        .order
        .iter()
        .rposition(|s| matches!(s, TopSection::Channel(_)));
    let last_pat_pos = blocks
        .order
        .iter()
        .rposition(|s| matches!(s, TopSection::Pattern(_)));
    let last_arr_pos = blocks
        .order
        .iter()
        .rposition(|s| matches!(s, TopSection::Arrangement(_)));
    let last_ins_pos = blocks
        .order
        .iter()
        .rposition(|s| matches!(s, TopSection::MixerInsert(_)));

    for (pos, sec) in blocks.order.iter().enumerate() {
        match *sec {
            TopSection::Global => {
                out.extend(blocks.global_head.iter().cloned());
                if last_pat_pos.is_none() && last_ch_pos.is_none() {
                    while pat_emitted < new_patterns.len() {
                        out.extend(new_patterns[pat_emitted].iter().cloned());
                        pat_emitted += 1;
                    }
                    while ch_emitted < new_channels.len() {
                        out.extend(new_channels[ch_emitted].iter().cloned());
                        ch_emitted += 1;
                    }
                }
            }
            TopSection::Channel(_) => {
                if ch_emitted < new_channels.len() {
                    out.extend(new_channels[ch_emitted].iter().cloned());
                    ch_emitted += 1;
                }
                if Some(pos) == last_ch_pos {
                    while ch_emitted < new_channels.len() {
                        out.extend(new_channels[ch_emitted].iter().cloned());
                        ch_emitted += 1;
                    }
                    if last_pat_pos.is_none() {
                        while pat_emitted < new_patterns.len() {
                            out.extend(new_patterns[pat_emitted].iter().cloned());
                            pat_emitted += 1;
                        }
                    }
                    if last_arr_pos.is_none() {
                        while arr_emitted < new_arrangements.len() {
                            out.extend(new_arrangements[arr_emitted].iter().cloned());
                            arr_emitted += 1;
                        }
                    }
                }
            }
            TopSection::Pattern(_) => {
                if pat_emitted < new_patterns.len() {
                    out.extend(new_patterns[pat_emitted].iter().cloned());
                    pat_emitted += 1;
                }
                if Some(pos) == last_pat_pos {
                    while pat_emitted < new_patterns.len() {
                        out.extend(new_patterns[pat_emitted].iter().cloned());
                        pat_emitted += 1;
                    }
                    if last_ch_pos.is_none() {
                        while ch_emitted < new_channels.len() {
                            out.extend(new_channels[ch_emitted].iter().cloned());
                            ch_emitted += 1;
                        }
                    }
                }
            }
            TopSection::Arrangement(_) => {
                if arr_emitted < new_arrangements.len() {
                    out.extend(new_arrangements[arr_emitted].iter().cloned());
                    arr_emitted += 1;
                }
                if Some(pos) == last_arr_pos {
                    while arr_emitted < new_arrangements.len() {
                        out.extend(new_arrangements[arr_emitted].iter().cloned());
                        arr_emitted += 1;
                    }
                }
            }
            TopSection::MixerInsert(_) => {
                if ins_emitted < new_inserts.len() {
                    out.extend(new_inserts[ins_emitted].iter().cloned());
                    ins_emitted += 1;
                }
                if Some(pos) == last_ins_pos {
                    while ins_emitted < new_inserts.len() {
                        out.extend(new_inserts[ins_emitted].iter().cloned());
                        ins_emitted += 1;
                    }
                }
            }
            TopSection::End => {}
        }
    }

    // Flush anything not yet emitted (e.g., project originally had no patterns or no mixer).
    while ch_emitted < new_channels.len() {
        out.extend(new_channels[ch_emitted].iter().cloned());
        ch_emitted += 1;
    }
    while pat_emitted < new_patterns.len() {
        out.extend(new_patterns[pat_emitted].iter().cloned());
        pat_emitted += 1;
    }
    while arr_emitted < new_arrangements.len() {
        out.extend(new_arrangements[arr_emitted].iter().cloned());
        arr_emitted += 1;
    }
    while ins_emitted < new_inserts.len() {
        out.extend(new_inserts[ins_emitted].iter().cloned());
        ins_emitted += 1;
    }

    // Also update `eid 103` (MixerInsertCount) & `eid 100` (CurrentArrangementOrMixer) if inserts/current changed.
    if project.mixer.declared_insert_count != baseline.mixer.declared_insert_count
        || project.mixer.inserts.len() != baseline.mixer.inserts.len()
    {
        let count_val = project
            .mixer
            .declared_insert_count
            .unwrap_or(project.mixer.inserts.len() as u16);
        let mut updated = false;
        for ev in out.iter_mut().rev() {
            if ev.id == 103 {
                set_u32_payload(ev, u32::from(count_val));
                updated = true;
                break;
            }
        }
        if !updated && project.profile.mixer_place_base == 0x7000 {
            let insert_pos = out.iter().position(|e| e.id == 236).unwrap_or(out.len());
            out.insert(insert_pos, ev_word(103, count_val));
        }
    }

    out.extend(blocks.tail);
    Ok(out)
}

fn global_only_markers(project: &Project) -> Vec<TimeMarker> {
    let total = project.markers.len();
    let scoped: usize = project
        .patterns
        .iter()
        .map(|p| p.markers.len())
        .sum::<usize>()
        + project
            .arrangements
            .iter()
            .map(|a| a.markers.len())
            .sum::<usize>();
    let global_count = total.saturating_sub(scoped);
    project.markers.iter().take(global_count).cloned().collect()
}

fn patch_global_head(
    events: &mut Vec<RawEvent>,
    project: &Project,
    baseline: &Project,
    global_markers: &[TimeMarker],
    base_global_markers: &[TimeMarker],
    enc: StringEncoding,
) -> Result<()> {
    let info = &project.info;
    let base = &baseline.info;

    let mut seen_tempo = false;
    let mut seen_title = false;
    let mut seen_author = false;
    let mut seen_genre = false;
    let mut seen_url = false;
    let mut seen_comments = false;
    let mut seen_comments_rtf = false;
    let mut seen_data_path = false;
    let mut seen_num = false;
    let mut seen_den = false;
    let mut seen_loop = false;
    let mut seen_show = false;
    let mut seen_shuffle = false;
    let mut seen_pitch = false;
    let mut seen_cur_pat = false;
    let mut seen_group = false;

    for ev in events.iter_mut() {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::ProjectVersion)
                if project.raw_version_string != baseline.raw_version_string =>
            {
                if let Some(ref s) = project.raw_version_string {
                    set_text_payload(ev, s, StringEncoding::Ansi);
                }
            }
            Some(KnownEvent::ProjectBuild) if info.build != base.build => {
                if let Some(b) = info.build {
                    set_u32_payload(ev, b);
                }
            }
            Some(KnownEvent::TempoMillis) => {
                seen_tempo = true;
                if (info.tempo_bpm - base.tempo_bpm).abs() > 1e-6 {
                    set_u32_payload(ev, (info.tempo_bpm * 1000.0).round() as u32);
                }
            }
            Some(KnownEvent::TempoLegacy) => {
                seen_tempo = true;
                if (info.tempo_bpm - base.tempo_bpm).abs() > 1e-6 {
                    set_u32_payload(ev, info.tempo_bpm.round() as u32);
                }
            }
            Some(KnownEvent::TimeSigNumerator) => {
                seen_num = true;
                if info.time_signature.numerator != base.time_signature.numerator {
                    set_u32_payload(ev, u32::from(info.time_signature.numerator));
                }
            }
            Some(KnownEvent::TimeSigDenominator) => {
                seen_den = true;
                if info.time_signature.denominator != base.time_signature.denominator {
                    set_u32_payload(ev, u32::from(info.time_signature.denominator));
                }
            }
            Some(KnownEvent::BarDisplayMode) if info.bar_as_signature != base.bar_as_signature => {
                if let Some(v) = info.bar_as_signature {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::CurrentPattern) => {
                seen_cur_pat = true;
                if info.current_pattern != base.current_pattern {
                    if let Some(v) = info.current_pattern {
                        set_u32_payload(ev, u32::from(v));
                    }
                }
            }
            Some(KnownEvent::CurrentArrangement)
                if info.current_arrangement != base.current_arrangement =>
            {
                if let Some(v) = info.current_arrangement {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::LoopActive) => {
                seen_loop = true;
                if info.loop_active != base.loop_active {
                    set_u32_payload(ev, u32::from(info.loop_active));
                }
            }
            Some(KnownEvent::ShowInfo) => {
                seen_show = true;
                if info.show_info != base.show_info {
                    set_u32_payload(ev, u32::from(info.show_info));
                }
            }
            Some(KnownEvent::Shuffle) => {
                seen_shuffle = true;
                if info.shuffle != base.shuffle {
                    set_u32_payload(ev, u32::from(info.shuffle));
                }
            }
            Some(KnownEvent::ChannelFxFlag) if info.panning_law != base.panning_law => {
                if let Some(v) = info.panning_law {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::FastDeclick) if info.fast_declick != base.fast_declick => {
                if let Some(v) = info.fast_declick {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::AutoCrossfades) if info.auto_crossfades != base.auto_crossfades => {
                if let Some(v) = info.auto_crossfades {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::PerformanceMode) if info.performance_mode != base.performance_mode => {
                if let Some(v) = info.performance_mode {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::MainPitchCents) => {
                seen_pitch = true;
                if info.main_pitch != base.main_pitch {
                    if let Some(v) = info.main_pitch {
                        set_u32_payload(ev, u32::from(v as u16));
                    }
                }
            }
            Some(KnownEvent::MainPitch) => {
                seen_pitch = true;
                if info.main_pitch != base.main_pitch {
                    if let Some(v) = info.main_pitch {
                        set_u32_payload(ev, u32::from(v as u8));
                    }
                }
            }
            Some(KnownEvent::PlayTruncatedNotesAlt)
                if info.play_truncated_notes != base.play_truncated_notes =>
            {
                if let Some(v) = info.play_truncated_notes {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::ProjectTitle) => {
                seen_title = true;
                if info.title != base.title {
                    set_text_payload(ev, &info.title, enc);
                }
            }
            Some(KnownEvent::ProjectAuthor) => {
                seen_author = true;
                if info.author != base.author {
                    set_text_payload(ev, &info.author, enc);
                }
            }
            Some(KnownEvent::ProjectGenre) => {
                seen_genre = true;
                if info.genre != base.genre {
                    set_text_payload(ev, &info.genre, enc);
                }
            }
            Some(KnownEvent::ProjectUrl) => {
                seen_url = true;
                if info.url != base.url {
                    set_text_payload(ev, &info.url, enc);
                }
            }
            Some(KnownEvent::ProjectComments) => {
                seen_comments = true;
                if info.comments != base.comments {
                    set_text_payload(ev, &info.comments, enc);
                }
            }
            Some(KnownEvent::ProjectCommentsRtf) => {
                seen_comments_rtf = true;
                if info.comments_rtf != base.comments_rtf {
                    set_text_payload(ev, &info.comments_rtf, StringEncoding::Ansi);
                }
            }
            Some(KnownEvent::ProjectDataPath) => {
                seen_data_path = true;
                if info.data_path != base.data_path {
                    set_text_payload(ev, &info.data_path, enc);
                }
            }
            Some(KnownEvent::ProjectDataFolderMode)
                if info.data_folder_mode != base.data_folder_mode =>
            {
                if let Some(v) = info.data_folder_mode {
                    set_u32_payload(ev, v);
                }
            }
            Some(KnownEvent::LegacyChannelNameOrHostApp) if info.host_app != base.host_app => {
                if let Some(ref s) = info.host_app {
                    set_text_payload(ev, s, enc);
                }
            }
            Some(KnownEvent::LicenseKey) if info.license_key != base.license_key => {
                if let Some(ref s) = info.license_key {
                    set_text_payload(ev, s, enc);
                }
            }
            Some(KnownEvent::CurrentGroupIndex) => {
                seen_group = true;
                if info.current_group != base.current_group {
                    set_u32_payload(ev, info.current_group.unwrap_or(u32::MAX));
                }
            }
            Some(KnownEvent::ProjectTimestamp) if info.work_time != base.work_time => {
                if let Some(wt) = info.work_time {
                    let mut buf = Vec::with_capacity(16);
                    buf.extend_from_slice(&wt.started_days.to_le_bytes());
                    buf.extend_from_slice(&wt.spent_days.to_le_bytes());
                    set_bytes_payload(ev, buf);
                }
            }
            Some(KnownEvent::PlaylistView) if info.playlist_view != base.playlist_view => {
                if let Some(ref pv) = info.playlist_view {
                    let mut buf = if pv.raw.len() >= 8 {
                        pv.raw.to_vec()
                    } else {
                        vec![0u8; 28]
                    };
                    buf[0..4].copy_from_slice(&pv.scroll_x.to_le_bytes());
                    buf[4..8].copy_from_slice(&pv.scroll_y.to_le_bytes());
                    if let Some(z) = pv.zoom_x {
                        if buf.len() >= 24 {
                            buf[16..24].copy_from_slice(&z.to_le_bytes());
                        }
                    }
                    set_bytes_payload(ev, buf);
                }
            }
            Some(KnownEvent::ScaleHighlight) if info.scale_highlight != base.scale_highlight => {
                if let Some(sh) = info.scale_highlight {
                    let mut buf = Vec::with_capacity(8);
                    buf.extend_from_slice(&sh.mode.to_le_bytes());
                    buf.extend_from_slice(&sh.root.to_le_bytes());
                    set_bytes_payload(ev, buf);
                }
            }
            _ => {}
        }
    }

    // Insert missing global properties that were newly edited.
    let anchor = events
        .iter()
        .position(|e| matches!(e.id, 146 | 216 | 226 | 227))
        .unwrap_or(events.len());
    let mut extras = Vec::new();
    if !seen_tempo && (info.tempo_bpm - base.tempo_bpm).abs() > 1e-6 {
        if project
            .version
            .as_ref()
            .is_some_and(FlVersion::uses_legacy_tempo)
        {
            extras.push(ev_word(
                66,
                info.tempo_bpm.round().clamp(10.0, 999.0) as u16,
            ));
        } else {
            extras.push(ev_dword(156, (info.tempo_bpm * 1000.0).round() as u32));
        }
    }
    if !seen_num && info.time_signature.numerator != base.time_signature.numerator {
        extras.push(ev_byte(17, info.time_signature.numerator));
    }
    if !seen_den && info.time_signature.denominator != base.time_signature.denominator {
        extras.push(ev_byte(18, info.time_signature.denominator));
    }
    if !seen_loop && info.loop_active != base.loop_active {
        extras.push(ev_byte(9, u8::from(info.loop_active)));
    }
    if !seen_show && info.show_info != base.show_info {
        extras.push(ev_byte(10, u8::from(info.show_info)));
    }
    if !seen_shuffle && info.shuffle != base.shuffle {
        extras.push(ev_byte(11, info.shuffle));
    }
    if !seen_cur_pat && info.current_pattern != base.current_pattern {
        if let Some(v) = info.current_pattern {
            extras.push(ev_word(67, v));
        }
    }
    if !seen_pitch && info.main_pitch != base.main_pitch {
        if let Some(v) = info.main_pitch {
            extras.push(ev_word(80, v as u16));
        }
    }
    if !seen_title && !info.title.is_empty() && info.title != base.title {
        extras.push(ev_text(194, &info.title, enc));
    }
    if !seen_author && !info.author.is_empty() && info.author != base.author {
        extras.push(ev_text(207, &info.author, enc));
    }
    if !seen_genre && !info.genre.is_empty() && info.genre != base.genre {
        extras.push(ev_text(206, &info.genre, enc));
    }
    if !seen_url && !info.url.is_empty() && info.url != base.url {
        extras.push(ev_text(197, &info.url, enc));
    }
    if !seen_comments && !info.comments.is_empty() && info.comments != base.comments {
        extras.push(ev_text(195, &info.comments, enc));
    }
    if !seen_comments_rtf && !info.comments_rtf.is_empty() && info.comments_rtf != base.comments_rtf
    {
        extras.push(ev_text(198, &info.comments_rtf, StringEncoding::Ansi));
    }
    if !seen_data_path && !info.data_path.is_empty() && info.data_path != base.data_path {
        extras.push(ev_text(202, &info.data_path, enc));
    }
    if !seen_group && info.current_group != base.current_group {
        extras.push(ev_dword(146, info.current_group.unwrap_or(u32::MAX)));
    }
    if !extras.is_empty() {
        events.splice(anchor..anchor, extras);
    }

    // Channel Rack groups (`eid 231`).
    if info.groups != base.groups {
        let first_pos = events
            .iter()
            .position(|e| e.id == 231)
            .or_else(|| events.iter().position(|e| e.id == 146))
            .unwrap_or(events.len());
        events.retain(|e| e.id != 231);
        let group_events: Vec<RawEvent> =
            info.groups.iter().map(|g| ev_text(231, g, enc)).collect();
        let insert_at = first_pos.min(events.len());
        events.splice(insert_at..insert_at, group_events);
    }

    // Global markers.
    if global_markers != base_global_markers {
        events.retain(|e| !is_marker_event(e.id));
        let marker_events = build_marker_events(global_markers, enc);
        events.extend(marker_events);
    }

    // InitControlValues (`eid 216`).
    if project.init_controls != baseline.init_controls {
        let pos = events
            .iter()
            .position(|e| e.id == 216)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 216);
        let encoded =
            encode_init_controls(&project.init_controls, project.profile.mixer_place_base);
        events.insert(pos.min(events.len()), ev_bytes(216, encoded));
    }

    // RemoteControllerLinks (`eid 226`).
    if project.remote_links != baseline.remote_links {
        let pos = events
            .iter()
            .position(|e| e.id == 226)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 226);
        let link_evs: Vec<RawEvent> = project
            .remote_links
            .iter()
            .map(|l| {
                let mut raw = if l.raw.len() >= 16 {
                    l.raw.to_vec()
                } else {
                    vec![0u8; 20]
                };
                if let Some(src) = l.source_id {
                    raw[0..4].copy_from_slice(&src.to_le_bytes());
                }
                if let Some(pid) = l.parameter_id {
                    raw[8..12].copy_from_slice(&pid.to_le_bytes());
                }
                if let Some(dst) = l.destination {
                    raw[12..16].copy_from_slice(&dst.to_le_bytes());
                }
                ev_bytes(226, raw)
            })
            .collect();
        events.splice(pos.min(events.len())..pos.min(events.len()), link_evs);
    }

    // AutomationLinks (`eid 227` + optional `eid 230`).
    if project.automation_links != baseline.automation_links {
        let pos = events
            .iter()
            .position(|e| e.id == 227 || e.id == 230)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 227 && e.id != 230);
        let mut link_evs = Vec::new();
        for link in &project.automation_links {
            link_evs.push(ev_bytes(
                227,
                link.to_bytes_with_base(project.profile.mixer_place_base),
            ));
            if let Some(ref formula) = link.formula {
                link_evs.push(ev_text(230, formula, enc));
            }
        }
        events.splice(pos.min(events.len())..pos.min(events.len()), link_evs);
    }

    Ok(())
}

fn patch_channel_events(
    orig: &[RawEvent],
    ch: &Channel,
    base: &Channel,
    auto: Option<&AutomationClip>,
    base_auto: Option<&AutomationClip>,
    profile: &FormatProfile,
) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut events = orig.to_vec();

    let pan_raw = resolve_u16_with_float(
        ch.pan,
        base.pan,
        ch.raw_pan,
        base.raw_pan,
        6400.0,
        6400.0,
        12800.0,
    );
    let vol_raw = resolve_u16_with_float(
        ch.volume,
        base.volume,
        ch.raw_volume,
        base.raw_volume,
        12800.0,
        0.0,
        25600.0,
    );
    let pitch_raw = ch.raw_pitch;

    let mut env_idx = 0usize;
    let mut tracking_idx = 0usize;
    let mut seen_name = false;
    let mut seen_mixer = false;
    let mut seen_levels = false;
    let mut seen_sample = false;
    let mut seen_params = false;
    let mut seen_auto = false;
    let mut seen_plugin_name = false;
    let mut seen_plugin_data = false;
    let mut seen_enabled = false;
    let mut seen_zipped = false;
    let mut seen_locked = false;
    let mut seen_color = false;
    let mut seen_loop_pts = false;

    for ev in events.iter_mut() {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::NewChannel) => set_u32_payload(ev, u32::from(ch.index)),
            Some(KnownEvent::ChannelType) => {
                set_u32_payload(ev, u32::from(ch.channel_type.to_u8()))
            }
            Some(KnownEvent::ChannelEnabled) => {
                seen_enabled = true;
                set_u32_payload(ev, u32::from(ch.enabled));
            }
            Some(KnownEvent::ChannelZipped) => {
                seen_zipped = true;
                set_u32_payload(ev, u32::from(ch.zipped));
            }
            Some(KnownEvent::ChannelLockedOrVolByte) => {
                seen_locked = true;
                set_u32_payload(ev, u32::from(ch.locked));
            }
            Some(KnownEvent::ObjectName | KnownEvent::LegacyChannelNameOrHostApp) => {
                seen_name = true;
                if ch.name != base.name {
                    set_text_payload(ev, &ch.name, enc);
                }
            }
            Some(KnownEvent::ChannelColor) => {
                seen_color = true;
                if let Some(c) = ch.color {
                    if ch.color != base.color {
                        set_u32_payload(ev, c.raw);
                    }
                }
            }
            Some(KnownEvent::ObjectIcon) => {
                if let Some(i) = ch.icon {
                    if ch.icon != base.icon {
                        set_u32_payload(ev, i);
                    }
                }
            }
            Some(KnownEvent::ChannelTargetMixerTrack) => {
                seen_mixer = true;
                if let Some(mt) = ch.mixer_track {
                    set_u32_payload(ev, u32::from(mt));
                }
            }
            Some(KnownEvent::ChannelPan) if profile.mixer_place_base == 0x2000 => {
                seen_mixer = true;
                if let Some(mt) = ch.mixer_track {
                    if ch.mixer_track != base.mixer_track {
                        if mt > 127 {
                            return Err(OpenFlpError::UnsupportedWrite {
                                feature: "Channel::mixer_track > 127",
                                reason: "FL < 24.2 legacy eid 22 only supports mixer track <= 127"
                                    .to_string(),
                            });
                        }
                        set_u32_payload(ev, u32::from(mt));
                    }
                }
            }
            Some(KnownEvent::ChannelLevels) => {
                seen_levels = true;
                if pan_raw != base.raw_pan
                    || vol_raw != base.raw_volume
                    || pitch_raw != base.raw_pitch
                    || ch.raw_levels != base.raw_levels
                    || ch.pan != base.pan
                    || ch.volume != base.volume
                {
                    let bytes = ch.encode_levels_bytes(
                        pan_raw.unwrap_or(6400),
                        vol_raw.unwrap_or(10000),
                        pitch_raw.unwrap_or(0),
                    );
                    set_bytes_payload(ev, bytes);
                }
            }
            Some(KnownEvent::ChannelPanWord) => {
                if let Some(p) = pan_raw {
                    if ch.pan != base.pan || ch.raw_pan != base.raw_pan {
                        set_u32_payload(ev, u32::from(p));
                    }
                }
            }
            Some(KnownEvent::ChannelVolumeWord) => {
                if let Some(v) = vol_raw {
                    if ch.volume != base.volume || ch.raw_volume != base.raw_volume {
                        set_u32_payload(ev, u32::from(v));
                    }
                }
            }
            Some(KnownEvent::ChannelPitchWord) => {
                if let Some(p) = pitch_raw {
                    if ch.raw_pitch != base.raw_pitch {
                        set_u32_payload(ev, u32::from(p as u16));
                    }
                }
            }
            Some(KnownEvent::ChannelRootNote) => {
                if let Some(r) = ch.root_note {
                    set_u32_payload(ev, u32::from(r));
                }
            }
            Some(KnownEvent::ChannelFineTuneCents) => {
                if let Some(ft) = ch.fine_tune_cents {
                    set_u32_payload(ev, ft as u32);
                }
            }
            Some(KnownEvent::ChannelTimeShift) => {
                if let Some(ts) = ch.time_shift {
                    set_u32_payload(ev, u32::from(ts));
                }
            }
            Some(KnownEvent::ChannelShift) => {
                if let Some(ss) = ch.swing_share {
                    set_u32_payload(ev, u32::from(ss));
                }
            }
            Some(KnownEvent::ChannelSamplerFlags) => {
                if let Some(sf) = ch.sampler_flags {
                    set_u32_payload(ev, sf);
                }
            }
            Some(KnownEvent::ChannelLayerFlags) => {
                if let Some(lf) = ch.layer_flags {
                    set_u32_payload(ev, lf);
                }
            }
            Some(KnownEvent::ChannelGroupIndex) => {
                if let Some(gi) = ch.group_index {
                    set_u32_payload(ev, gi);
                }
            }
            Some(KnownEvent::ChannelFxDelayFlag) => {
                if let Some(ts) = ch.truncate_swing {
                    set_u32_payload(ev, u32::from(ts));
                }
            }
            Some(KnownEvent::ChannelClipUseLoopPoints) => {
                if let Some(cc) = ch.custom_color {
                    set_u32_payload(ev, u32::from(cc));
                }
            }
            Some(KnownEvent::SampleFileName) => {
                seen_sample = true;
                if let Some(ref s) = ch.sample {
                    if ch.sample != base.sample {
                        set_text_payload(ev, &s.raw_path, enc);
                    }
                }
            }
            Some(KnownEvent::ChannelLoopPoints) => {
                seen_loop_pts = true;
                if let Some((start, end)) = ch.loop_points_i64 {
                    if let Some(b) = ev.payload.as_bytes() {
                        if b.len() >= 20 {
                            let mut buf = b.to_vec();
                            buf[4..12].copy_from_slice(&start.to_le_bytes());
                            buf[12..20].copy_from_slice(&end.to_le_bytes());
                            set_bytes_payload(ev, buf);
                        } else if b.len() >= 8 {
                            let (s32, e32) = ch.loop_points.unwrap_or((start as u32, end as u32));
                            let mut buf = Vec::with_capacity(8);
                            buf.extend_from_slice(&s32.to_le_bytes());
                            buf.extend_from_slice(&e32.to_le_bytes());
                            set_bytes_payload(ev, buf);
                        }
                    }
                }
            }
            Some(KnownEvent::ChannelParams) => {
                seen_params = true;
                if ch.params != base.params || ch.raw_params != base.raw_params {
                    let bytes = if let Some(ref p) = ch.params {
                        p.to_bytes(ch.raw_params.as_deref())
                    } else if let Some(ref raw) = ch.raw_params {
                        raw.to_vec()
                    } else {
                        Vec::new()
                    };
                    if !bytes.is_empty() {
                        set_bytes_payload(ev, bytes);
                    }
                }
            }
            Some(KnownEvent::ChannelEcho) => {
                if let Some(ref echo) = ch.echo {
                    if ch.echo != base.echo {
                        set_bytes_payload(ev, echo.to_bytes(ch.raw_polyphony.as_deref()));
                    }
                }
            }
            Some(KnownEvent::ChannelEchoMod) => {
                if let Some(ref echo) = ch.echo {
                    if ch.echo != base.echo {
                        if let (Some(mx), Some(my)) = (echo.mod_x, echo.mod_y) {
                            set_u32_payload(ev, (u32::from(mx) << 16) | u32::from(my));
                        }
                    }
                }
            }
            Some(KnownEvent::ChannelAdjust) => {
                if let Some(ref adj) = ch.adjust {
                    if ch.adjust != base.adjust {
                        set_bytes_payload(ev, adj.to_bytes());
                    }
                }
            }
            Some(KnownEvent::ChannelPolyphony) => {
                if let Some(ref poly) = ch.polyphony {
                    if ch.polyphony != base.polyphony {
                        set_bytes_payload(ev, poly.to_bytes(ch.raw_filter.as_deref()));
                    }
                }
            }
            Some(KnownEvent::ChannelCutGroups) => {
                if let Some(ref poly) = ch.polyphony {
                    if let (Some(cg), Some(cb)) = (poly.cut_group, poly.cut_by) {
                        set_u32_payload(ev, (u32::from(cb) << 16) | u32::from(cg));
                    }
                }
            }
            Some(KnownEvent::ChannelTracking) => {
                let target = if tracking_idx == 0 {
                    &ch.tracking_volume
                } else {
                    &ch.tracking_key
                };
                if let Some(trk) = target {
                    set_bytes_payload(ev, trk.to_bytes());
                }
                tracking_idx += 1;
            }
            Some(KnownEvent::ChannelEnvelope) => {
                if let Some(env) = ch.envelopes.get(env_idx) {
                    if base.envelopes.get(env_idx) != Some(env) {
                        set_bytes_payload(ev, env.to_bytes());
                    }
                }
                env_idx += 1;
            }
            Some(KnownEvent::PluginName) => {
                seen_plugin_name = true;
                if ch.plugin.name != base.plugin.name {
                    set_text_payload(ev, &ch.plugin.name, enc);
                }
            }
            Some(KnownEvent::PluginData) => {
                seen_plugin_data = true;
                if ch.plugin.state != base.plugin.state {
                    if let Some(ref state) = ch.plugin.state {
                        set_bytes_payload(ev, state.to_vec());
                    }
                }
            }
            Some(KnownEvent::WindowPositions) => {
                if ch.plugin.cpu_threaded != base.plugin.cpu_threaded
                    || ch.plugin.cpu_smart_disable != base.plugin.cpu_smart_disable
                {
                    if let Some(b) = ev.payload.as_bytes() {
                        if b.len() > 16 {
                            let mut buf = b.to_vec();
                            if let Some(t) = ch.plugin.cpu_threaded {
                                if t {
                                    buf[16] |= 0x40;
                                } else {
                                    buf[16] &= !0x40;
                                }
                            }
                            if let Some(sd) = ch.plugin.cpu_smart_disable {
                                if sd {
                                    buf[16] |= 0x20;
                                } else {
                                    buf[16] &= !0x20;
                                }
                            }
                            set_bytes_payload(ev, buf);
                        }
                    }
                }
            }
            Some(KnownEvent::AutomationData) => {
                seen_auto = true;
                if let Some(clip) = auto {
                    if Some(clip) != base_auto {
                        set_bytes_payload(ev, clip.to_bytes());
                    }
                }
            }
            _ => {}
        }
    }

    // Handle layer_children changes (`eid 94`) cleanly.
    if ch.layer_children != base.layer_children {
        let pos = events
            .iter()
            .position(|e| e.id == 94)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 94);
        let child_evs: Vec<RawEvent> = ch.layer_children.iter().map(|&c| ev_word(94, c)).collect();
        events.splice(pos.min(events.len())..pos.min(events.len()), child_evs);
    }

    // Handle added/removed sample or newly added properties.
    if ch.sample.is_none() && seen_sample {
        events.retain(|e| e.id != 196);
    } else if let Some(ref s) = ch.sample {
        if !seen_sample {
            events.push(ev_text(196, &s.raw_path, enc));
        }
    }

    if !seen_name && !ch.name.is_empty() {
        let name_id = if enc == StringEncoding::Ansi {
            192
        } else {
            203
        };
        events.insert(2.min(events.len()), ev_text(name_id, &ch.name, enc));
    }
    if !seen_enabled && !ch.enabled {
        events.push(ev_byte(0, 0));
    }
    if !seen_zipped && ch.zipped {
        events.push(ev_byte(15, 1));
    }
    if !seen_locked && ch.locked {
        events.push(ev_byte(32, 1));
    }
    if !seen_color {
        if let Some(c) = ch.color {
            events.push(ev_dword(128, c.raw));
        }
    }
    if !seen_mixer {
        if let Some(mt) = ch.mixer_track {
            let id = if profile.mixer_place_base == 0x2000 {
                if mt > 127 {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "Channel::mixer_track > 127",
                        reason: "FL < 24.2 legacy eid 22 only supports mixer track <= 127"
                            .to_string(),
                    });
                }
                ev_byte(22, mt as u8)
            } else {
                ev_word(104, mt)
            };
            events.push(id);
        }
    }
    if !seen_levels && (pan_raw.is_some() || vol_raw.is_some() || pitch_raw.is_some()) {
        events.push(ev_bytes(
            219,
            ch.encode_levels_bytes(
                pan_raw.unwrap_or(6400),
                vol_raw.unwrap_or(10000),
                pitch_raw.unwrap_or(0),
            ),
        ));
    }
    if !seen_loop_pts {
        if let Some((start, end)) = ch.loop_points_i64 {
            let mut buf = vec![0u8; 43];
            buf[4..12].copy_from_slice(&start.to_le_bytes());
            buf[12..20].copy_from_slice(&end.to_le_bytes());
            events.push(ev_bytes(251, buf));
        }
    }
    if !seen_params {
        if let Some(ref p) = ch.params {
            events.push(ev_bytes(215, p.to_bytes(ch.raw_params.as_deref())));
        }
    }
    if !seen_plugin_name && !ch.plugin.name.is_empty() {
        events.push(ev_text(201, &ch.plugin.name, enc));
    }
    if !seen_plugin_data {
        if let Some(ref state) = ch.plugin.state {
            events.push(ev_bytes(213, state.to_vec()));
        }
    }
    if !seen_auto {
        if let Some(clip) = auto {
            events.push(ev_bytes(234, clip.to_bytes()));
        }
    }

    Ok(events)
}

fn patch_pattern_events(
    orig: &[RawEvent],
    pat: &Pattern,
    base: &Pattern,
    enc: StringEncoding,
) -> Vec<RawEvent> {
    let mut events = orig.to_vec();
    let mut seen_name = false;
    let mut seen_color = false;
    let mut seen_len = false;
    let mut seen_notes = false;
    let mut seen_ctrls = false;

    for ev in events.iter_mut() {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::NewPattern) => set_u32_payload(ev, u32::from(pat.index)),
            Some(KnownEvent::PatternName) => {
                seen_name = true;
                if pat.name != base.name {
                    set_text_payload(ev, &pat.name, enc);
                }
            }
            Some(KnownEvent::PatternColor) => {
                seen_color = true;
                if let Some(c) = pat.color {
                    if pat.color != base.color {
                        set_u32_payload(ev, c.raw);
                    }
                }
            }
            Some(KnownEvent::PatternLength) => {
                seen_len = true;
                if pat.length != base.length {
                    set_u32_payload(ev, pat.length.unwrap_or(0));
                }
            }
            Some(KnownEvent::PatternLoopType) if pat.loop_mode != base.loop_mode => {
                if let Some(m) = pat.loop_mode {
                    set_u32_payload(ev, m);
                }
            }
            _ => {}
        }
    }

    if pat.notes != base.notes {
        let pos = events
            .iter()
            .position(|e| e.id == 224)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 224);
        if !pat.notes.is_empty() {
            seen_notes = true;
            events.insert(
                pos.min(events.len()),
                ev_bytes(224, encode_pattern_notes(&pat.notes)),
            );
        } else {
            seen_notes = true;
        }
    }
    if pat.controllers != base.controllers || pat.raw_controllers != base.raw_controllers {
        let pos = events
            .iter()
            .position(|e| e.id == 223)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 223);
        if !pat.controllers.is_empty() {
            seen_ctrls = true;
            events.insert(
                pos.min(events.len()),
                ev_bytes(223, encode_pattern_controllers(&pat.controllers)),
            );
        } else {
            seen_ctrls = true;
        }
    }
    if pat.channel_loops != base.channel_loops {
        let pos = events
            .iter()
            .position(|e| e.id == 160 || e.id == 161)
            .unwrap_or(events.len());
        events.retain(|e| e.id != 160 && e.id != 161);
        let mut loop_evs = Vec::new();
        for &(ch_idx, steps) in &pat.channel_loops {
            loop_evs.push(ev_dword(160, u32::from(ch_idx)));
            loop_evs.push(ev_dword(161, steps));
        }
        events.splice(pos.min(events.len())..pos.min(events.len()), loop_evs);
    }
    if pat.markers != base.markers {
        events.retain(|e| !is_marker_event(e.id));
        events.extend(build_marker_events(&pat.markers, enc));
    }

    if !seen_name && !pat.name.is_empty() {
        events.insert(1.min(events.len()), ev_text(193, &pat.name, enc));
    }
    if !seen_color {
        if let Some(c) = pat.color {
            events.push(ev_dword(150, c.raw));
        }
    }
    if !seen_len {
        if let Some(l) = pat.length {
            events.push(ev_dword(164, l));
        }
    }
    if !seen_notes && !pat.notes.is_empty() && !events.iter().any(|e| e.id == 224) {
        events.push(ev_bytes(224, encode_pattern_notes(&pat.notes)));
    }
    if !seen_ctrls && !pat.controllers.is_empty() && !events.iter().any(|e| e.id == 223) {
        events.push(ev_bytes(223, encode_pattern_controllers(&pat.controllers)));
    }

    events
}

fn patch_arrangement_events(
    orig: &[RawEvent],
    arr: &Arrangement,
    base: &Arrangement,
    profile: &FormatProfile,
) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut events = orig.to_vec();
    let mut seen_name = false;
    let mut seen_items = false;

    for ev in events.iter_mut() {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::NewArrangement) => set_u32_payload(ev, u32::from(arr.index)),
            Some(KnownEvent::ArrangementName) => {
                seen_name = true;
                if arr.name != base.name {
                    set_text_payload(ev, &arr.name, enc);
                }
            }
            Some(KnownEvent::PlaylistItems) => {
                seen_items = true;
                if arr.items != base.items {
                    let encoded = encode_playlist_items(
                        &arr.items,
                        profile.playlist_item_layout,
                        profile.default_playlist_tracks,
                    )?;
                    set_bytes_payload(ev, encoded);
                }
            }
            _ => {}
        }
    }

    if arr.tracks != base.tracks {
        let pos = events
            .iter()
            .position(|e| matches!(e.id, 238 | 239 | 43))
            .unwrap_or(events.len());
        events.retain(|e| !matches!(e.id, 238 | 239 | 43));
        let mut track_evs = Vec::new();
        for trk in &arr.tracks {
            track_evs.push(ev_bytes(238, trk.to_bytes(profile.playlist_track_bytes)?));
            if let Some(ref name) = trk.name {
                track_evs.push(ev_text(239, name, enc));
            }
            if let Some(lf) = trk.locked_flag {
                track_evs.push(ev_byte(43, lf));
            }
        }
        events.splice(pos.min(events.len())..pos.min(events.len()), track_evs);
    }

    if arr.markers != base.markers {
        events.retain(|e| !is_marker_event(e.id));
        events.extend(build_marker_events(&arr.markers, enc));
    }

    if !seen_name && !arr.name.is_empty() {
        events.insert(1.min(events.len()), ev_text(241, &arr.name, enc));
    }
    if !seen_items && !arr.items.is_empty() {
        let encoded = encode_playlist_items(
            &arr.items,
            profile.playlist_item_layout,
            profile.default_playlist_tracks,
        )?;
        let pos = events
            .iter()
            .position(|e| e.id == 238)
            .unwrap_or(events.len());
        events.insert(pos, ev_bytes(233, encoded));
    }

    Ok(events)
}

fn push_mixer_slot_events(
    out: &mut Vec<RawEvent>,
    insert_idx: usize,
    slot: &MixerSlot,
    enc: StringEncoding,
    include_window_pos: bool,
) {
    if !slot.plugin.name.is_empty() {
        out.push(ev_text(201, &slot.plugin.name, enc));
    }
    if include_window_pos {
        out.push(ev_bytes(
            212,
            legacy_slot_window_positions(insert_idx, slot.index, &slot.plugin),
        ));
    }
    if let Some(ref state) = slot.plugin.state {
        out.push(ev_bytes(213, state.to_vec()));
    }
    if let Some(ref n) = slot.name {
        out.push(ev_text(203, n, enc));
    }
    if let Some(c) = slot.color {
        out.push(ev_dword(128, c.raw));
    }
    if let Some(i) = slot.icon {
        out.push(ev_dword(155, i));
    }
}

fn legacy_slot_window_positions(insert_idx: usize, slot_idx: u16, plugin: &PluginState) -> Vec<u8> {
    let mut buf = vec![0u8; 52];
    buf[0..4].copy_from_slice(&(insert_idx as u32).to_le_bytes());
    buf[4..8].copy_from_slice(&u32::from(slot_idx).to_le_bytes());
    buf[8..12].copy_from_slice(&2u32.to_le_bytes());
    let mut flags = 0x01u8;
    if plugin.cpu_threaded.unwrap_or(true) {
        flags |= 0x40;
    }
    if plugin.cpu_smart_disable.unwrap_or(false) {
        flags |= 0x20;
    }
    buf[16] = flags;
    buf
}

fn insert_uses_post_slot_98(orig: &[RawEvent]) -> bool {
    let mut seen_98 = false;
    let mut has_any_98 = false;
    let mut saw_201_before_98 = false;
    let mut prev_98: Option<u16> = None;
    let mut pending_201 = false;
    for ev in orig {
        if matches!(
            ev.id,
            235 | 165 | 166 | 49 | 154 | 147 | 42 | 204 | 149 | 95
        ) {
            break;
        }
        match ev.id {
            98 => {
                has_any_98 = true;
                if pending_201 && !seen_98 {
                    return true;
                }
                seen_98 = true;
                pending_201 = false;
                prev_98 = ev.payload.as_u32().map(|v| v as u16);
            }
            201 => {
                if !seen_98 {
                    saw_201_before_98 = true;
                }
                pending_201 = true;
            }
            212 if pending_201 => {
                if let (Some(p98), Some(b)) = (prev_98, ev.payload.as_bytes()) {
                    if b.len() >= 8 {
                        let win_slot = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as u16;
                        if win_slot != p98 {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    has_any_98 && saw_201_before_98
}

fn patch_mixer_insert_events(
    orig: &[RawEvent],
    ins: &MixerInsert,
    base: &MixerInsert,
    profile: &FormatProfile,
    pre_12_8: bool,
    legacy_slots: bool,
) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut events = Vec::new();
    let mut header_part = Vec::new();
    let mut footer_part = Vec::new();
    let mut slot_groups: BTreeMap<u16, Vec<RawEvent>> = BTreeMap::new();
    let uses_eid_98 = orig.iter().any(|e| e.id == 98);
    let post_slot_98 = uses_eid_98 && insert_uses_post_slot_98(orig);

    if post_slot_98 {
        let mut cur_slot_evs: Vec<RawEvent> = Vec::new();
        let mut seen_first_slot = false;
        let mut in_footer = false;
        for ev in orig {
            if !in_footer
                && matches!(
                    ev.id,
                    235 | 165 | 166 | 49 | 154 | 147 | 42 | 204 | 149 | 95
                )
            {
                in_footer = true;
            }
            if in_footer {
                footer_part.push(ev.clone());
            } else if !seen_first_slot && matches!(ev.id, 236 | 53) {
                header_part.push(ev.clone());
            } else {
                seen_first_slot = true;
                cur_slot_evs.push(ev.clone());
                if ev.id == 98 {
                    let s_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                    slot_groups.insert(s_idx, std::mem::take(&mut cur_slot_evs));
                }
            }
        }
        if !cur_slot_evs.is_empty() {
            let s_idx = cur_slot_evs
                .iter()
                .find(|e| e.id == 212)
                .and_then(|e| e.payload.as_bytes())
                .filter(|b| b.len() >= 8)
                .map(|b| u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as u16)
                .unwrap_or(slot_groups.len() as u16);
            slot_groups.insert(s_idx, cur_slot_evs);
        }
    } else if uses_eid_98 {
        let mut cur_slot: Option<u16> = None;
        for ev in orig {
            if ev.id == 98 {
                let s_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                cur_slot = Some(s_idx);
                slot_groups.entry(s_idx).or_default().push(ev.clone());
            } else if matches!(
                ev.id,
                235 | 165 | 166 | 49 | 154 | 147 | 42 | 204 | 149 | 95
            ) {
                cur_slot = None;
                footer_part.push(ev.clone());
            } else if let Some(si) = cur_slot {
                slot_groups.entry(si).or_default().push(ev.clone());
            } else {
                header_part.push(ev.clone());
            }
        }
    } else {
        let mut cur_run: Vec<RawEvent> = Vec::new();
        let mut in_slot = false;
        let mut next_fallback = 0u16;
        let flush_run = |run: &mut Vec<RawEvent>,
                         groups: &mut BTreeMap<u16, Vec<RawEvent>>,
                         fallback: &mut u16| {
            if run.is_empty() {
                return;
            }
            let slot_idx = run
                .iter()
                .find(|e| e.id == 212)
                .and_then(|e| e.payload.as_bytes())
                .filter(|b| b.len() >= 8)
                .map(|b| u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as u16)
                .unwrap_or_else(|| {
                    let v = *fallback;
                    *fallback = fallback.saturating_add(1);
                    v
                });
            groups.insert(slot_idx, std::mem::take(run));
        };
        for ev in orig {
            if matches!(
                ev.id,
                235 | 165 | 166 | 49 | 154 | 147 | 42 | 204 | 149 | 95 | 27
            ) {
                flush_run(&mut cur_run, &mut slot_groups, &mut next_fallback);
                in_slot = false;
                footer_part.push(ev.clone());
            } else if ev.id == 201 {
                flush_run(&mut cur_run, &mut slot_groups, &mut next_fallback);
                in_slot = true;
                cur_run.push(ev.clone());
            } else if in_slot {
                cur_run.push(ev.clone());
            } else {
                header_part.push(ev.clone());
            }
        }
        flush_run(&mut cur_run, &mut slot_groups, &mut next_fallback);
    }

    // Patch insert params (`eid 236`) and dynamic slot count (`eid 53`) in header_part.
    let needed_slots = ins
        .slots
        .iter()
        .map(|s| usize::from(s.index) + 1)
        .max()
        .unwrap_or(0)
        .min(profile.max_mixer_slots);
    for ev in &mut header_part {
        if ev.id == 236
            && (ins.raw_params != base.raw_params
                || ins.param_flags != base.param_flags
                || ins.latency_in_ms != base.latency_in_ms
                || ins.latency_out_ms != base.latency_out_ms)
        {
            set_bytes_payload(
                ev,
                encode_mixer_insert_params(ins, profile.mixer_params_bytes, pre_12_8),
            );
        } else if ev.id == 53 {
            let cur = ev.payload.as_u32().unwrap_or(10) as usize;
            if needed_slots > cur {
                ev.payload = EventPayload::Byte(needed_slots as u8);
            }
        }
    }

    // Patch footer insert metadata (`235`, `204`, `149`, `95`/`155`, `154`, `147`, `165`, `166`, `42`, `49`).
    let mut seen_routing = false;
    let mut seen_name = false;
    let mut seen_color = false;
    let mut seen_input = false;
    let mut seen_output = false;
    for ev in &mut footer_part {
        match KnownEvent::from_u8(ev.id) {
            Some(KnownEvent::MixerRouting) => {
                seen_routing = true;
                if ins.routed_to != base.routed_to || ins.raw_routing != base.raw_routing {
                    let encoded =
                        encode_mixer_routing(&ins.routed_to, profile.mixer_routing_layout)?;
                    set_bytes_payload(ev, encoded);
                }
            }
            Some(KnownEvent::MixerInsertName) => {
                seen_name = true;
                if let Some(ref n) = ins.name {
                    if ins.name != base.name {
                        set_text_payload(ev, n, enc);
                    }
                }
            }
            Some(KnownEvent::MixerInsertColor) => {
                seen_color = true;
                if let Some(c) = ins.color {
                    if ins.color != base.color {
                        set_u32_payload(ev, c.raw);
                    }
                }
            }
            Some(KnownEvent::MixerInsertIcon) => {
                if let Some(i) = ins.icon {
                    set_u32_payload(ev, i);
                }
            }
            Some(KnownEvent::MixerInsertInput) => {
                seen_input = true;
                set_u32_payload(ev, ins.input.unwrap_or(-1) as u32);
            }
            Some(KnownEvent::MixerInsertOutput) => {
                seen_output = true;
                set_u32_payload(ev, ins.output.unwrap_or(-1) as u32);
            }
            Some(KnownEvent::MixerInsertRecSource) => {
                if let Some(v) = ins.rec_source {
                    set_u32_payload(ev, v as u32);
                }
            }
            Some(KnownEvent::MixerInsertMonitor) => {
                if let Some(v) = ins.monitor_mode {
                    set_u32_payload(ev, v as u32);
                }
            }
            Some(KnownEvent::MixerInsertFlags) => {
                if let Some(v) = ins.flags_byte {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            Some(KnownEvent::MixerInsertRouteToMaster) => {
                if let Some(v) = ins.route_to_master {
                    set_u32_payload(ev, u32::from(v));
                }
            }
            _ => {}
        }
    }
    if !seen_routing && !ins.routed_to.is_empty() {
        let encoded = encode_mixer_routing(&ins.routed_to, profile.mixer_routing_layout)?;
        footer_part.insert(0, ev_bytes(235, encoded));
    }
    if !seen_name {
        if let Some(ref n) = ins.name {
            footer_part.push(ev_text(204, n, enc));
        }
    }
    if !seen_color {
        if let Some(c) = ins.color {
            footer_part.push(ev_dword(149, c.raw));
        }
    }
    if !seen_input {
        if let Some(v) = ins.input {
            footer_part.push(ev_dword(154, v as u32));
        }
    }
    if !seen_output {
        if let Some(v) = ins.output {
            footer_part.push(ev_dword(147, v as u32));
        }
    }

    // Reconstruct slots preserving existing unknown events inside unmodified/modified slots.
    let mut patched_slots = Vec::new();
    for slot in &ins.slots {
        let base_slot = base.slots.iter().find(|s| s.index == slot.index);
        if let Some(orig_slot) = slot_groups.remove(&slot.index) {
            if base_slot == Some(slot) {
                patched_slots.extend(orig_slot);
            } else {
                let mut s_evs = orig_slot;
                let mut seen_s_name = false;
                let mut seen_s_color = false;
                let mut seen_p_name = false;
                let mut seen_p_data = false;
                for ev in &mut s_evs {
                    match KnownEvent::from_u8(ev.id) {
                        Some(KnownEvent::ObjectName) => {
                            seen_s_name = true;
                            if let Some(ref n) = slot.name {
                                set_text_payload(ev, n, enc);
                            }
                        }
                        Some(KnownEvent::ChannelColor) => {
                            seen_s_color = true;
                            if let Some(c) = slot.color {
                                set_u32_payload(ev, c.raw);
                            }
                        }
                        Some(KnownEvent::ObjectIcon) => {
                            if let Some(i) = slot.icon {
                                set_u32_payload(ev, i);
                            }
                        }
                        Some(KnownEvent::PluginName) => {
                            seen_p_name = true;
                            set_text_payload(ev, &slot.plugin.name, enc);
                        }
                        Some(KnownEvent::PluginData) => {
                            seen_p_data = true;
                            if let Some(ref state) = slot.plugin.state {
                                set_bytes_payload(ev, state.to_vec());
                            }
                        }
                        Some(KnownEvent::WindowPositions) => {
                            if let Some(b) = ev.payload.as_bytes() {
                                if b.len() > 16 {
                                    let mut buf = b.to_vec();
                                    if let Some(t) = slot.plugin.cpu_threaded {
                                        if t {
                                            buf[16] |= 0x40;
                                        } else {
                                            buf[16] &= !0x40;
                                        }
                                    }
                                    if let Some(sd) = slot.plugin.cpu_smart_disable {
                                        if sd {
                                            buf[16] |= 0x20;
                                        } else {
                                            buf[16] &= !0x20;
                                        }
                                    }
                                    set_bytes_payload(ev, buf);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let mut ins_pos = if post_slot_98 {
                    s_evs
                        .iter()
                        .rposition(|e| e.id == 98)
                        .unwrap_or(s_evs.len())
                } else {
                    s_evs.len()
                };
                if !seen_p_name && !slot.plugin.name.is_empty() {
                    s_evs.insert(ins_pos, ev_text(201, &slot.plugin.name, enc));
                    ins_pos += 1;
                }
                if !seen_p_data {
                    if let Some(ref state) = slot.plugin.state {
                        s_evs.insert(ins_pos, ev_bytes(213, state.to_vec()));
                        ins_pos += 1;
                    }
                }
                if !seen_s_name {
                    if let Some(ref n) = slot.name {
                        s_evs.insert(ins_pos, ev_text(203, n, enc));
                        ins_pos += 1;
                    }
                }
                if !seen_s_color {
                    if let Some(c) = slot.color {
                        s_evs.insert(ins_pos, ev_dword(128, c.raw));
                    }
                }
                patched_slots.extend(s_evs);
            }
        } else if legacy_slots || !uses_eid_98 {
            if !slot.plugin.name.is_empty()
                || slot.plugin.state.is_some()
                || slot.name.is_some()
                || slot.color.is_some()
                || slot.icon.is_some()
            {
                push_mixer_slot_events(&mut patched_slots, ins.index, slot, enc, true);
            }
        } else if post_slot_98 {
            push_mixer_slot_events(&mut patched_slots, ins.index, slot, enc, true);
            patched_slots.push(ev_word(98, slot.index));
        } else {
            patched_slots.push(ev_word(98, slot.index));
            push_mixer_slot_events(&mut patched_slots, ins.index, slot, enc, false);
        }
    }

    events.extend(header_part);
    events.extend(patched_slots);
    events.extend(footer_part);
    Ok(events)
}

fn patch_tail_events(
    tail: &mut Vec<RawEvent>,
    project: &Project,
    baseline: &Project,
) -> Result<()> {
    let params_changed = project.mixer != baseline.mixer
        || project.info.master_volume_raw != baseline.info.master_volume_raw;
    if params_changed {
        let records = build_patched_mixer_param_records(
            &project.mixer,
            &baseline.mixer,
            project.info.master_volume_raw,
            baseline.info.master_volume_raw,
            project.profile.mixer_place_base,
        );
        let encoded = encode_mixer_param_records(&records);
        let mut updated = false;
        for ev in tail.iter_mut() {
            if ev.id == 225 {
                set_bytes_payload(ev, encoded.clone());
                updated = true;
                break;
            }
        }
        if !updated && !records.is_empty() {
            tail.insert(0, ev_bytes(225, encoded));
        }
    }

    if project.info.scale_highlight != baseline.info.scale_highlight {
        if let Some(sh) = project.info.scale_highlight {
            let mut buf = Vec::with_capacity(8);
            buf.extend_from_slice(&sh.mode.to_le_bytes());
            buf.extend_from_slice(&sh.root.to_le_bytes());
            let mut updated = false;
            for ev in tail.iter_mut() {
                if ev.id == 243 {
                    set_bytes_payload(ev, buf.clone());
                    updated = true;
                    break;
                }
            }
            if !updated {
                let pos = tail.iter().position(|e| e.id == 47).unwrap_or(tail.len());
                tail.insert(pos, ev_bytes(243, buf));
            }
        }
    }
    Ok(())
}

fn build_patched_mixer_param_records(
    mixer: &Mixer,
    base_mixer: &Mixer,
    master_vol: Option<u16>,
    base_master_vol: Option<u16>,
    place_base: u32,
) -> Vec<MixerParamRecord> {
    if mixer.raw_param_records != base_mixer.raw_param_records
        && !mixer.raw_param_records.is_empty()
    {
        return mixer.raw_param_records.clone();
    }

    let is_legacy = place_base == 0x2000;
    let mut recs: Vec<MixerParamRecord> = mixer.raw_param_records.clone();

    let mut upsert = |place: u32, param_id: u32, value: i32| {
        let target = (place << 16) | (param_id & 0xFFFF);
        if let Some(existing) = recs.iter_mut().find(|r| r.target == target) {
            existing.value = value;
        } else {
            recs.push(MixerParamRecord {
                head: 0,
                target,
                value,
            });
        }
    };

    if master_vol != base_master_vol {
        if let Some(mv) = master_vol {
            upsert(PROJECT_PLACE, 0, i32::from(mv));
        }
    }

    for (idx, ins) in mixer.inserts.iter().enumerate() {
        let base_ins = base_mixer.inserts.get(idx);
        let ins_place = place_base + ((idx as u32) << 6);

        let cur_vol = resolve_i32_with_float(
            ins.volume,
            base_ins.and_then(|b| b.volume),
            ins.volume_raw,
            base_ins.and_then(|b| b.volume_raw),
            12800.0,
        );
        if let Some(v) = cur_vol {
            if base_ins.and_then(|b| b.volume_raw) != Some(v)
                || base_ins.and_then(|b| b.volume) != ins.volume
            {
                upsert(ins_place, 0x1fc0, v);
            }
        }

        let cur_pan = resolve_i32_with_float(
            ins.pan,
            base_ins.and_then(|b| b.pan),
            ins.pan_raw,
            base_ins.and_then(|b| b.pan_raw),
            6400.0,
        );
        if let Some(v) = cur_pan {
            if base_ins.and_then(|b| b.pan_raw) != Some(v)
                || base_ins.and_then(|b| b.pan) != ins.pan
            {
                upsert(ins_place, 0x1fc1, v);
            }
        }

        let cur_sep = resolve_i32_with_float(
            ins.stereo_separation,
            base_ins.and_then(|b| b.stereo_separation),
            ins.stereo_separation_raw,
            base_ins.and_then(|b| b.stereo_separation_raw),
            64.0,
        );
        if let Some(v) = cur_sep {
            if base_ins.and_then(|b| b.stereo_separation_raw) != Some(v)
                || base_ins.and_then(|b| b.stereo_separation) != ins.stereo_separation
            {
                upsert(ins_place, 0x1fc2, v);
            }
        }

        for band in 0..3 {
            if let Some(v) = ins.eq_gains_raw[band] {
                if base_ins.and_then(|b| b.eq_gains_raw[band]) != Some(v) {
                    upsert(ins_place, 0x1fd0 + band as u32, v);
                }
            }
            if let Some(v) = ins.eq_freqs_raw[band] {
                if base_ins.and_then(|b| b.eq_freqs_raw[band]) != Some(v) {
                    upsert(ins_place, 0x1fd8 + band as u32, v);
                }
            }
            if let Some(v) = ins.eq_bandwidths_raw[band] {
                if base_ins.and_then(|b| b.eq_bandwidths_raw[band]) != Some(v) {
                    upsert(ins_place, 0x1fe0 + band as u32, v);
                }
            }
        }

        for send in &ins.sends {
            let base_send = base_ins.and_then(|b| b.sends.iter().find(|s| s.target == send.target));
            let val = resolve_i32_with_float(
                Some(send.level),
                base_send.map(|s| s.level),
                Some(send.level_raw),
                base_send.map(|s| s.level_raw),
                12800.0,
            )
            .unwrap_or(send.level_raw);
            let pid = if is_legacy {
                0x1f40 + send.target as u32
            } else {
                0x2000 + send.target as u32
            };
            upsert(ins_place, pid, val);
        }

        for slot in &ins.slots {
            let base_slot = base_ins.and_then(|b| b.slots.iter().find(|s| s.index == slot.index));
            let slot_place = ins_place + u32::from(slot.index & 0x3F);
            if let Some(en) = slot.enabled {
                if base_slot.and_then(|b| b.enabled) != Some(en) {
                    upsert(slot_place, 0x1f00, i32::from(en));
                }
            }
            let cur_mix = resolve_i32_with_float(
                slot.mix,
                base_slot.and_then(|b| b.mix),
                slot.mix_raw,
                base_slot.and_then(|b| b.mix_raw),
                12800.0,
            );
            if let Some(m) = cur_mix {
                if base_slot.and_then(|b| b.mix_raw) != Some(m)
                    || base_slot.and_then(|b| b.mix) != slot.mix
                {
                    upsert(slot_place, 0x1f01, m);
                }
            }
        }
    }

    recs
}

// ---------- Canonical Project / Section Synthesis (Project::new / appended items) ----------

fn build_channel_events(
    ch: &Channel,
    auto: Option<&AutomationClip>,
    profile: &FormatProfile,
) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut evs = Vec::new();
    evs.push(ev_word(64, ch.index));
    evs.push(ev_byte(21, ch.channel_type.to_u8()));
    if !ch.plugin.name.is_empty() {
        evs.push(ev_text(201, &ch.plugin.name, enc));
    }
    if let Some(ref state) = ch.plugin.state {
        evs.push(ev_bytes(213, state.to_vec()));
    }
    let name_ev = if enc == StringEncoding::Ansi {
        192
    } else {
        203
    };
    if !ch.name.is_empty() {
        evs.push(ev_text(name_ev, &ch.name, enc));
    } else {
        evs.push(ev_text(name_ev, "Sampler", enc));
    }
    if !ch.enabled {
        evs.push(ev_byte(0, 0));
    } else {
        evs.push(ev_byte(0, 1));
    }
    if ch.zipped {
        evs.push(ev_byte(15, 1));
    }
    if ch.locked {
        evs.push(ev_byte(32, 1));
    }
    if let Some(c) = ch.color {
        evs.push(ev_dword(128, c.raw));
    }
    if let Some(icon) = ch.icon {
        evs.push(ev_dword(155, icon));
    }
    if let Some(ref s) = ch.sample {
        evs.push(ev_text(196, &s.raw_path, enc));
    }
    if let Some(mt) = ch.mixer_track {
        if profile.mixer_place_base == 0x2000 {
            if mt > 127 {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "Channel::mixer_track > 127",
                    reason: "FL < 24.2 legacy eid 22 only supports mixer track <= 127".to_string(),
                });
            }
            evs.push(ev_byte(22, mt as u8));
        } else {
            evs.push(ev_word(104, mt));
        }
    }
    let pan_raw = resolve_u16_with_float(ch.pan, None, ch.raw_pan, None, 6400.0, 6400.0, 12800.0)
        .unwrap_or(6400);
    let vol_raw =
        resolve_u16_with_float(ch.volume, None, ch.raw_volume, None, 12800.0, 0.0, 25600.0)
            .unwrap_or(10000);
    let pitch_raw = ch.raw_pitch.unwrap_or(0);
    evs.push(ev_bytes(
        219,
        ch.encode_levels_bytes(pan_raw, vol_raw, pitch_raw),
    ));

    if let Some(rn) = ch.root_note {
        evs.push(ev_dword(135, u32::from(rn)));
    }
    if let Some(ft) = ch.fine_tune_cents {
        evs.push(ev_dword(142, ft as u32));
    }
    if let Some(ts) = ch.time_shift {
        evs.push(ev_word(89, ts));
    }
    if let Some(ss) = ch.swing_share {
        evs.push(ev_word(97, ss));
    }
    if let Some(sf) = ch.sampler_flags {
        evs.push(ev_dword(143, sf));
    }
    if let Some(lf) = ch.layer_flags {
        evs.push(ev_dword(144, lf));
    }
    for &child in &ch.layer_children {
        evs.push(ev_word(94, child));
    }
    if let Some(gi) = ch.group_index {
        evs.push(ev_dword(145, gi));
    }
    if let Some((s, e)) = ch.loop_points_i64 {
        let mut buf = vec![0u8; 43];
        buf[4..12].copy_from_slice(&s.to_le_bytes());
        buf[12..20].copy_from_slice(&e.to_le_bytes());
        evs.push(ev_bytes(251, buf));
    }
    if let Some(ref p) = ch.params {
        evs.push(ev_bytes(215, p.to_bytes(ch.raw_params.as_deref())));
    }
    if let Some(ref echo) = ch.echo {
        evs.push(ev_bytes(209, echo.to_bytes(ch.raw_polyphony.as_deref())));
    }
    if let Some(ref adj) = ch.adjust {
        evs.push(ev_bytes(229, adj.to_bytes()));
    }
    if let Some(ref poly) = ch.polyphony {
        evs.push(ev_bytes(221, poly.to_bytes(ch.raw_filter.as_deref())));
        if let (Some(cg), Some(cb)) = (poly.cut_group, poly.cut_by) {
            evs.push(ev_dword(132, (u32::from(cb) << 16) | u32::from(cg)));
        }
    }
    if let Some(ref trk) = ch.tracking_volume {
        evs.push(ev_bytes(228, trk.to_bytes()));
    }
    if let Some(ref trk) = ch.tracking_key {
        evs.push(ev_bytes(228, trk.to_bytes()));
    }
    for env in &ch.envelopes {
        evs.push(ev_bytes(218, env.to_bytes()));
    }
    if ch.channel_type == ChannelType::AutomationClip {
        if let Some(clip) = auto {
            evs.push(ev_bytes(234, clip.to_bytes()));
        }
    }
    Ok(evs)
}

fn build_pattern_events(pat: &Pattern, enc: StringEncoding) -> Vec<RawEvent> {
    let mut evs = Vec::new();
    evs.push(ev_word(65, pat.index));
    if !pat.name.is_empty() {
        evs.push(ev_text(193, &pat.name, enc));
    }
    if let Some(c) = pat.color {
        evs.push(ev_dword(150, c.raw));
    }
    if let Some(len) = pat.length {
        evs.push(ev_dword(164, len));
    }
    if let Some(lm) = pat.loop_mode {
        evs.push(ev_dword(162, lm));
    }
    for &(ch_idx, steps) in &pat.channel_loops {
        evs.push(ev_dword(160, u32::from(ch_idx)));
        evs.push(ev_dword(161, steps));
    }
    if !pat.notes.is_empty() {
        evs.push(ev_bytes(224, encode_pattern_notes(&pat.notes)));
    }
    if !pat.controllers.is_empty() {
        evs.push(ev_bytes(223, encode_pattern_controllers(&pat.controllers)));
    }
    evs.extend(build_marker_events(&pat.markers, enc));
    evs
}

fn build_arrangement_events(arr: &Arrangement, profile: &FormatProfile) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut evs = Vec::new();
    evs.push(ev_word(99, arr.index));
    let arr_name = if arr.name.is_empty() {
        "Arrangement"
    } else {
        &arr.name
    };
    evs.push(ev_text(241, arr_name, enc));
    let items_bytes = if arr.items.is_empty() {
        Vec::new()
    } else {
        encode_playlist_items(
            &arr.items,
            profile.playlist_item_layout,
            profile.default_playlist_tracks,
        )?
    };
    evs.push(ev_bytes(233, items_bytes));
    for trk in &arr.tracks {
        evs.push(ev_bytes(238, trk.to_bytes(profile.playlist_track_bytes)?));
        if let Some(ref n) = trk.name {
            evs.push(ev_text(239, n, enc));
        }
        if let Some(lf) = trk.locked_flag {
            evs.push(ev_byte(43, lf));
        }
    }
    evs.extend(build_marker_events(&arr.markers, enc));
    Ok(evs)
}

fn build_mixer_insert_events(
    ins: &MixerInsert,
    profile: &FormatProfile,
    pre_12_8: bool,
    legacy_slots: bool,
    uses_eid53: bool,
) -> Result<Vec<RawEvent>> {
    let enc = profile.string_encoding;
    let mut evs = Vec::new();
    evs.push(ev_bytes(
        236,
        encode_mixer_insert_params(ins, profile.mixer_params_bytes, pre_12_8),
    ));
    if legacy_slots {
        let mut sorted_slots: Vec<&_> = ins
            .slots
            .iter()
            .filter(|s| {
                !s.plugin.name.is_empty()
                    || s.plugin.state.is_some()
                    || s.name.is_some()
                    || s.color.is_some()
                    || s.icon.is_some()
            })
            .collect();
        sorted_slots.sort_by_key(|s| s.index);
        for slot in sorted_slots {
            push_mixer_slot_events(&mut evs, ins.index, slot, enc, true);
        }
    } else {
        let slot_count = profile.max_mixer_slots.min(10).max(
            ins.slots
                .iter()
                .map(|s| usize::from(s.index) + 1)
                .max()
                .unwrap_or(0),
        );
        if uses_eid53 {
            evs.push(ev_byte(53, slot_count as u8));
        }
        let slot_map: HashMap<u16, &_> = ins.slots.iter().map(|s| (s.index, s)).collect();
        for si in 0..slot_count as u16 {
            if let Some(slot) = slot_map.get(&si) {
                if !slot.plugin.name.is_empty()
                    || slot.plugin.state.is_some()
                    || slot.name.is_some()
                    || slot.color.is_some()
                    || slot.icon.is_some()
                {
                    push_mixer_slot_events(&mut evs, ins.index, slot, enc, true);
                }
            }
            evs.push(ev_word(98, si));
        }
    }
    if !ins.routed_to.is_empty()
        || profile.mixer_routing_layout != MixerRoutingLayout::DynamicTrimmed
    {
        let routing_bytes = encode_mixer_routing(&ins.routed_to, profile.mixer_routing_layout)?;
        if !routing_bytes.is_empty() {
            evs.push(ev_bytes(235, routing_bytes));
        }
    }
    if let Some(ref n) = ins.name {
        evs.push(ev_text(204, n, enc));
    }
    if let Some(c) = ins.color {
        evs.push(ev_dword(149, c.raw));
    }
    if let Some(i) = ins.icon {
        evs.push(ev_word(95, i as u16));
    }
    evs.push(ev_dword(165, ins.rec_source.unwrap_or(3) as u32));
    evs.push(ev_dword(166, ins.monitor_mode.unwrap_or(1) as u32));
    evs.push(ev_byte(49, u8::from(ins.route_to_master.unwrap_or(false))));
    evs.push(ev_dword(154, ins.input.unwrap_or(-1) as u32));
    evs.push(ev_dword(147, ins.output.unwrap_or(-1) as u32));
    if let Some(fb) = ins.flags_byte {
        evs.push(ev_byte(42, fb));
    }
    Ok(evs)
}

fn build_canonical_events(project: &Project) -> Result<Vec<RawEvent>> {
    let profile = &project.profile;
    let enc = profile.string_encoding;
    let triplet = project
        .version
        .as_ref()
        .map(|v| v.triplet())
        .unwrap_or((26, 2, 0));
    let pre_12_8 = triplet < (12, 8, 0);

    let mut evs = Vec::new();
    let ver_str = project
        .raw_version_string
        .as_deref()
        .or_else(|| project.version.as_ref().map(|v| v.raw.as_str()))
        .unwrap_or("26.2.0");
    evs.push(ev_text(199, ver_str, StringEncoding::Ansi));
    if let Some(build) = project.info.build {
        evs.push(ev_dword(159, build));
    }
    evs.push(ev_dword(169, 7));
    evs.push(ev_byte(28, 1));
    if let Some(ref host) = project.info.host_app {
        evs.push(ev_text(192, host, enc));
    }
    if project
        .version
        .as_ref()
        .is_some_and(FlVersion::uses_legacy_tempo)
    {
        evs.push(ev_word(
            66,
            project.info.tempo_bpm.round().clamp(10.0, 999.0) as u16,
        ));
    } else {
        evs.push(ev_dword(
            156,
            (project.info.tempo_bpm * 1000.0).round() as u32,
        ));
    }
    evs.push(ev_word(67, project.info.current_pattern.unwrap_or(1)));
    evs.push(ev_byte(9, u8::from(project.info.loop_active)));
    evs.push(ev_byte(11, project.info.shuffle));
    evs.push(ev_word(80, project.info.main_pitch.unwrap_or(0) as u16));
    evs.push(ev_byte(17, project.info.time_signature.numerator));
    evs.push(ev_byte(18, project.info.time_signature.denominator));
    evs.push(ev_byte(
        35,
        u8::from(project.info.bar_as_signature.unwrap_or(true)),
    ));
    evs.push(ev_byte(23, project.info.panning_law.unwrap_or(0)));
    evs.push(ev_byte(
        44,
        u8::from(project.info.auto_crossfades.unwrap_or(true)),
    ));
    evs.push(ev_byte(
        30,
        u8::from(project.info.play_truncated_notes.unwrap_or(true)),
    ));
    evs.push(ev_byte(10, u8::from(project.info.show_info)));
    evs.push(ev_text(194, &project.info.title, enc));
    evs.push(ev_text(206, &project.info.genre, enc));
    evs.push(ev_text(207, &project.info.author, enc));
    evs.push(ev_text(202, &project.info.data_path, enc));
    evs.push(ev_text(195, &project.info.comments, enc));
    if !project.info.url.is_empty() {
        evs.push(ev_text(197, &project.info.url, enc));
    }
    if !project.info.comments_rtf.is_empty() {
        evs.push(ev_text(
            198,
            &project.info.comments_rtf,
            StringEncoding::Ansi,
        ));
    }
    if let Some(wt) = project.info.work_time {
        let mut buf = Vec::with_capacity(16);
        buf.extend_from_slice(&wt.started_days.to_le_bytes());
        buf.extend_from_slice(&wt.spent_days.to_le_bytes());
        evs.push(ev_bytes(237, buf));
    }

    let groups = if project.info.groups.is_empty() {
        vec!["Unsorted".to_string()]
    } else {
        project.info.groups.clone()
    };
    for g in &groups {
        evs.push(ev_text(231, g, enc));
    }
    evs.push(ev_dword(
        146,
        project.info.current_group.unwrap_or(u32::MAX),
    ));

    evs.push(ev_bytes(
        216,
        encode_init_controls(&project.init_controls, profile.mixer_place_base),
    ));

    for link in &project.remote_links {
        let mut raw = if link.raw.len() >= 16 {
            link.raw.to_vec()
        } else {
            vec![0u8; 20]
        };
        if let Some(s) = link.source_id {
            raw[0..4].copy_from_slice(&s.to_le_bytes());
        }
        if let Some(p) = link.parameter_id {
            raw[8..12].copy_from_slice(&p.to_le_bytes());
        }
        if let Some(d) = link.destination {
            raw[12..16].copy_from_slice(&d.to_le_bytes());
        }
        evs.push(ev_bytes(226, raw));
    }
    for link in &project.automation_links {
        evs.push(ev_bytes(
            227,
            link.to_bytes_with_base(profile.mixer_place_base),
        ));
        if let Some(ref f) = link.formula {
            evs.push(ev_text(230, f, enc));
        }
    }

    let global_markers = global_only_markers(project);
    evs.extend(build_marker_events(&global_markers, enc));

    for ch in &project.channels {
        let auto = project
            .automations
            .iter()
            .find(|a| a.channel_index == ch.index);
        evs.extend(build_channel_events(ch, auto, profile)?);
    }

    for pat in &project.patterns {
        evs.extend(build_pattern_events(pat, enc));
    }

    for arr in &project.arrangements {
        evs.extend(build_arrangement_events(arr, profile)?);
    }
    if triplet >= (20, 0, 0) {
        evs.push(ev_byte(
            36,
            project.info.current_arrangement.unwrap_or(0) as u8,
        ));
    }

    if triplet >= (24, 2, 0) {
        let ins_count = project
            .mixer
            .declared_insert_count
            .unwrap_or(project.mixer.inserts.len() as u16);
        evs.push(ev_word(103, ins_count));
    }
    let legacy_slots = project
        .version
        .as_ref()
        .is_some_and(FlVersion::uses_legacy_mixer_slots);
    let uses_eid53 = project
        .version
        .as_ref()
        .is_some_and(FlVersion::uses_dynamic_slot_count);
    for ins in &project.mixer.inserts {
        evs.extend(build_mixer_insert_events(
            ins,
            profile,
            pre_12_8,
            legacy_slots,
            uses_eid53,
        )?);
    }

    let empty_mixer = Mixer::default();
    let param_recs = build_patched_mixer_param_records(
        &project.mixer,
        &empty_mixer,
        project.info.master_volume_raw,
        None,
        profile.mixer_place_base,
    );
    if !param_recs.is_empty() {
        evs.push(ev_bytes(225, encode_mixer_param_records(&param_recs)));
    }
    evs.push(ev_dword(133, 158));
    if let Some(sh) = project.info.scale_highlight {
        let mut buf = Vec::with_capacity(8);
        buf.extend_from_slice(&sh.mode.to_le_bytes());
        buf.extend_from_slice(&sh.root.to_le_bytes());
        evs.push(ev_bytes(243, buf));
    }
    evs.push(ev_byte(47, 0));

    let _ = PlaylistItemLayout::V32;
    let _ = LinkKind::AutomationClip;
    Ok(evs)
}

fn encoded_varint_len(mut len: usize) -> usize {
    let mut bytes = 1usize;
    while len >= 0x80 {
        len >>= 7;
        bytes += 1;
    }
    bytes
}

/// Serializes an `FlHeader`, raw ordered event stream, and optional trailing bytes into `.flp` bytes.
pub(crate) fn serialize_stream(
    project: &Project,
    channel_count: u16,
    events: &[RawEvent],
    trailing: &[u8],
    options: &WriteOptions,
) -> Result<Vec<u8>> {
    if project.header.ppq == 0 {
        return Err(OpenFlpError::InvalidWriteValue {
            field: "header.ppq",
            reason: "PPQ timebase cannot be zero".to_string(),
        });
    }
    if events.len() > options.max_events {
        return Err(OpenFlpError::WriteLimitExceeded {
            limit: "max_events",
            actual: events.len(),
            max: options.max_events,
        });
    }

    let hd_size = STANDARD_HEADER_LEN
        .checked_add(project.header.extra_bytes.len())
        .ok_or(OpenFlpError::WriteLimitExceeded {
            limit: "max_file_bytes",
            actual: usize::MAX,
            max: options.max_file_bytes,
        })?;
    if hd_size > u32::MAX as usize {
        return Err(OpenFlpError::WriteLimitExceeded {
            limit: "FLhd u32 chunk size",
            actual: hd_size,
            max: u32::MAX as usize,
        });
    }

    // Compute exact FLdt size up front before allocating so serialization uses a single output buffer.
    let mut dt_len = 0usize;
    for ev in events {
        let ev_size = match &ev.payload {
            EventPayload::Byte(_) => 2,
            EventPayload::Word(_) => 3,
            EventPayload::ThreeBytes(_) => 4,
            EventPayload::DWord(_) => 5,
            EventPayload::Bytes(b) => {
                if b.len() > options.max_event_payload_bytes {
                    return Err(OpenFlpError::WriteLimitExceeded {
                        limit: "max_event_payload_bytes",
                        actual: b.len(),
                        max: options.max_event_payload_bytes,
                    });
                }
                let vi_len = ev
                    .raw_varint
                    .as_deref()
                    .map_or_else(|| encoded_varint_len(b.len()), <[u8]>::len);
                1usize.saturating_add(vi_len).saturating_add(b.len())
            }
        };
        dt_len = dt_len.saturating_add(ev_size);
        if dt_len > options.max_data_chunk_bytes {
            return Err(OpenFlpError::WriteLimitExceeded {
                limit: "max_data_chunk_bytes",
                actual: dt_len,
                max: options.max_data_chunk_bytes,
            });
        }
    }

    if dt_len > u32::MAX as usize {
        return Err(OpenFlpError::WriteLimitExceeded {
            limit: "FLdt u32 chunk size",
            actual: dt_len,
            max: u32::MAX as usize,
        });
    }

    let total_size = 8usize
        .saturating_add(hd_size)
        .saturating_add(8)
        .saturating_add(dt_len)
        .saturating_add(trailing.len());
    if total_size > options.max_file_bytes {
        return Err(OpenFlpError::WriteLimitExceeded {
            limit: "max_file_bytes",
            actual: total_size,
            max: options.max_file_bytes,
        });
    }

    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(MAGIC_FLHD);
    out.extend_from_slice(&(hd_size as u32).to_le_bytes());
    out.extend_from_slice(&project.header.format.to_le_bytes());
    out.extend_from_slice(&channel_count.to_le_bytes());
    out.extend_from_slice(&project.header.ppq.to_le_bytes());
    out.extend_from_slice(&project.header.extra_bytes);

    out.extend_from_slice(MAGIC_FLDT);
    out.extend_from_slice(&(dt_len as u32).to_le_bytes());
    for ev in events {
        out.push(ev.id);
        match &ev.payload {
            EventPayload::Byte(v) => out.push(*v),
            EventPayload::Word(v) => out.extend_from_slice(&v.to_le_bytes()),
            EventPayload::ThreeBytes(v) => out.extend_from_slice(v),
            EventPayload::DWord(v) => out.extend_from_slice(&v.to_le_bytes()),
            EventPayload::Bytes(b) => {
                if let Some(raw_vi) = &ev.raw_varint {
                    out.extend_from_slice(raw_vi);
                } else {
                    encode_varint_into(b.len(), &mut out);
                }
                out.extend_from_slice(b);
            }
        }
    }
    out.extend_from_slice(trailing);
    Ok(out)
}

/// Writes `bytes` to `path`, refusing to overwrite unless `allow_overwrite` is enabled.
pub(crate) fn write_bytes_to_path(path: &Path, bytes: &[u8], allow_overwrite: bool) -> Result<()> {
    if !allow_overwrite {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(bytes)?;
        file.flush()?;
        return Ok(());
    }

    static TMP_FILE_SEQ: AtomicUsize = AtomicUsize::new(0);

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project.flp".to_string());

    let mut tmp_path = parent.join(format!(
        ".{file_name}.openflp-tmp-{}-{}",
        std::process::id(),
        TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut tmp_file = None;
    for _ in 0..16 {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(f) => {
                tmp_file = Some(f);
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp_path = parent.join(format!(
                    ".{file_name}.openflp-tmp-{}-{}",
                    std::process::id(),
                    TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
                ));
            }
            Err(err) => return Err(OpenFlpError::Io(err)),
        }
    }
    let mut file = tmp_file.ok_or_else(|| {
        OpenFlpError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to allocate unique temporary file name",
        ))
    })?;

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(OpenFlpError::Io(err));
    }

    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        OpenFlpError::Io(err)
    })
}
