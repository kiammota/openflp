# Plugin States and Safety Limits

## 1. Plugin State Representation

FL Studio stores instrument and effect plugin data inside event `201` (`PluginName`) followed by event `213` (`PluginData`).

### Native Plugins
Plugins such as `FLEX`, `Sytrus`, `Harmor`, `BooBass`, `MIDI Out`, and `Fruity Limiter` serialize proprietary binary or zlib-compressed blobs in event `213`. Because Image-Line does not publish per-plugin state schemas, `openflp`:
- Identifies the plugin cleanly via `PluginKind::Native` and `plugin.name`.
- Preserves the complete binary state in `plugin.state: Option<Arc<[u8]>>` **without copying** (`Arc<[u8]>` is shared directly with the raw event stream).
- Does **not** fabricate or guess internal plugin parameters.

### Third-Party Plugins (`Fruity Wrapper`)
When `PluginName == "Fruity Wrapper"`, event `213` wraps VST2, VST3, or CLAP state inside a TLV sub-chunk structure (`u32 wrapper_version` followed by `(u32 tag, u64 size, payload)*`):
- Tag `52` (`0x34`): 16-byte plugin identifier / FourCC / GUID (`plugin_uid`).
- Tag `54` (`0x36`): Wrapped plugin display name (`wrapped_name`, e.g., `"ValhallaSupermassive"`).
- Tag `55` (`0x37`): Wrapped binary filesystem path (`wrapped_path`).
- All sub-chunk tags/sizes are recorded in `wrapper.subchunks`, and the full opaque `Arc<[u8]>` blob remains intact for downstream consumers or future wrapper decoders.

---

## 2. Resource & Memory Safety Limits

To guard against truncated, malformed, or adversarial `.flp` inputs, `ParseLimits` enforces bounds **before** allocating buffers:

- `max_file_bytes` (default `512 MiB`)
- `max_data_chunk_bytes` (default `512 MiB`)
- `max_event_payload_bytes` (default `256 MiB`)
- `max_events` (default `2_000_000`)
- `max_records_per_event` (default `2_000_000`)

Varint decoding (`read_varint`) rejects encodings longer than 5 bytes or overflowing `u32`/`usize`, and `#![forbid(unsafe_code)]` is enforced crate-wide.

---

## 3. Write Limits & Overwrite Protection (`WriteOptions`)

`WriteOptions` enforces resource bounds and file safety when serializing `.flp` files:

- `allow_overwrite` (`false` by default — `Project::write_file` refuses to overwrite existing files via `create_new(true)`; enabling `allow_overwrite: true` uses atomic temp-file write + `sync_all` + `rename`)
- `max_file_bytes` (default `512 MiB`)
- `max_data_chunk_bytes` (default `512 MiB`, also bounded by `u32::MAX` chunk headers)
- `max_event_payload_bytes` (default `256 MiB`)
- `max_events` (default `2_000_000`)

Direct partial mutation of opaque plugin blobs (`PluginState::state`) or parsed `FruityWrapperInfo` without updating `state` is rejected with `OpenFlpError::UnsupportedWrite`.
