//! Native and third-party (Fruity Wrapper) plugin identification and opaque state preservation.

use std::sync::Arc;

use crate::reader::decode_ansi_string;

/// High-level classification of an FL Studio generator or effect plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PluginKind {
    /// Built-in Image-Line native plugin (e.g., `FLEX`, `Sytrus`, `Harmor`, `Fruity Limiter`).
    Native,
    /// Third-party plugin hosted via `Fruity Wrapper` (VST2, VST3, CLAP).
    FruityWrapper,
    /// Empty or unnamed plugin slot.
    Unspecified,
}

/// Metadata extracted conservatively from a `Fruity Wrapper` (`eid 213`) TLV container.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FruityWrapperInfo {
    /// Wrapper header version (e.g., `12`).
    pub wrapper_version: u32,
    /// Sub-chunk `54` (`0x36`): wrapped VST2/VST3/CLAP display name, if present.
    pub wrapped_name: Option<String>,
    /// Sub-chunk `55` (`0x37`): wrapped plugin binary path, if present.
    pub wrapped_path: Option<String>,
    /// Sub-chunk `52` (`0x34`): 16-byte plugin identifier / fourCC / GUID bytes, if present.
    pub plugin_uid: Option<[u8; 16]>,
    /// Ordered list of `(chunk_id, byte_len)` observed inside the wrapper payload.
    pub subchunks: Vec<(u32, usize)>,
}

/// Parsed plugin identity and shared zero-duplication state blob.
///
/// The raw `state` buffer is shared directly with the underlying `RawEvent` via `Arc<[u8]>`,
/// avoiding memory duplication for large VST/native preset states.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PluginState {
    /// Internal FL Studio plugin name from event `201` (e.g., `"FLEX"` or `"Fruity Wrapper"`).
    pub name: String,
    /// Classification (`Native`, `FruityWrapper`, or `Unspecified`).
    pub kind: PluginKind,
    /// Optional metadata decoded from `Fruity Wrapper` sub-chunks.
    pub wrapper: Option<FruityWrapperInfo>,
    /// Allow threaded processing (`eid 212` `bytes[16] & 0x40 != 0`), if observed.
    pub cpu_threaded: Option<bool>,
    /// Smart disable (`eid 212` `bytes[16] & 0x20 != 0`), if observed.
    pub cpu_smart_disable: Option<bool>,
    /// Opaque raw state bytes from event `213` (`PluginData`), shared without copying.
    pub state: Option<Arc<[u8]>>,
}

impl PluginState {
    #[inline]
    pub(crate) fn classify_name(name: &str) -> PluginKind {
        if name.is_empty() {
            PluginKind::Unspecified
        } else if name == "Fruity Wrapper" {
            PluginKind::FruityWrapper
        } else {
            PluginKind::Native
        }
    }

    pub(crate) fn set_name_in_place(&mut self, name: String) {
        self.kind = Self::classify_name(&name);
        self.name = name;
        if self.kind == PluginKind::FruityWrapper {
            if self.wrapper.is_none() {
                self.wrapper = self.state.as_deref().and_then(parse_fruity_wrapper_info);
            }
        } else {
            self.wrapper = None;
        }
    }

    pub(crate) fn set_state_in_place(&mut self, state: Arc<[u8]>) {
        self.wrapper = if self.kind == PluginKind::FruityWrapper {
            parse_fruity_wrapper_info(&state)
        } else {
            None
        };
        self.state = Some(state);
    }

    /// Builds a `PluginState` from an optional event `201` name and optional event `213` raw blob.
    pub fn from_raw(name: Option<String>, state: Option<Arc<[u8]>>) -> Self {
        let name_str = name.unwrap_or_default();
        let kind = Self::classify_name(&name_str);

        let wrapper = match (kind, state.as_deref()) {
            (PluginKind::FruityWrapper, Some(bytes)) => parse_fruity_wrapper_info(bytes),
            _ => None,
        };

        Self {
            name: name_str,
            kind,
            wrapper,
            cpu_threaded: None,
            cpu_smart_disable: None,
            state,
        }
    }

    /// Returns the human-friendly plugin name (preferring `wrapped_name` for `Fruity Wrapper`).
    pub fn display_name(&self) -> &str {
        if let Some(ref w) = self.wrapper {
            if let Some(ref wrapped) = w.wrapped_name {
                if !wrapped.is_empty() {
                    return wrapped;
                }
            }
        }
        &self.name
    }

    /// Returns the raw plugin state slice if present.
    pub fn raw_bytes(&self) -> Option<&[u8]> {
        self.state.as_deref()
    }
}

/// Conservatively parses `Fruity Wrapper` TLV sub-chunks (`u32 version` + `(u32 tag, u64 size, data)*`).
///
/// Returns `None` if the layout does not match the observed wrapper chunk framing; never errors out
/// so opaque states remain intact.
pub fn parse_fruity_wrapper_info(bytes: &[u8]) -> Option<FruityWrapperInfo> {
    if bytes.len() < 16 {
        return None;
    }
    let wrapper_version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    // Observed modern Fruity Wrapper format starts with small integer versions (e.g., 1..=32).
    if wrapper_version == 0 || wrapper_version > 64 {
        return None;
    }

    let mut pos = 4usize;
    let mut wrapped_name = None;
    let mut wrapped_path = None;
    let mut plugin_uid = None;
    let mut subchunks = Vec::with_capacity(8);

    while pos + 12 <= bytes.len() {
        let tag = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        let len_u64 = u64::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
            bytes[pos + 8],
            bytes[pos + 9],
            bytes[pos + 10],
            bytes[pos + 11],
        ]);
        pos += 12;
        let len = usize::try_from(len_u64).ok()?;
        if len > bytes.len() - pos {
            break;
        }
        let payload = &bytes[pos..pos + len];
        pos += len;
        subchunks.push((tag, len));

        match tag {
            52 if payload.len() == 16 => {
                let mut uid = [0u8; 16];
                uid.copy_from_slice(payload);
                plugin_uid = Some(uid);
            }
            54 => {
                let (decoded, _) = decode_ansi_string(payload);
                if !decoded.is_empty() {
                    wrapped_name = Some(decoded);
                }
            }
            55 => {
                let (decoded, _) = decode_ansi_string(payload);
                if !decoded.is_empty() {
                    wrapped_path = Some(decoded);
                }
            }
            _ => {}
        }
    }

    if subchunks.is_empty() {
        return None;
    }

    Some(FruityWrapperInfo {
        wrapper_version,
        wrapped_name,
        wrapped_path,
        plugin_uid,
        subchunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_fruity_wrapper_subchunks() {
        let mut blob = Vec::new();
        blob.extend_from_slice(&12u32.to_le_bytes()); // wrapper version 12
                                                      // tag 52 (16 bytes UID)
        blob.extend_from_slice(&52u32.to_le_bytes());
        blob.extend_from_slice(&16u64.to_le_bytes());
        blob.extend_from_slice(b"VSTsMaVsalhallas");
        // tag 54 (name)
        let name = b"ValhallaSupermassive";
        blob.extend_from_slice(&54u32.to_le_bytes());
        blob.extend_from_slice(&(name.len() as u64).to_le_bytes());
        blob.extend_from_slice(name);
        // tag 55 (path)
        let path = br"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3";
        blob.extend_from_slice(&55u32.to_le_bytes());
        blob.extend_from_slice(&(path.len() as u64).to_le_bytes());
        blob.extend_from_slice(path);

        let plugin = PluginState::from_raw(Some("Fruity Wrapper".into()), Some(Arc::from(blob)));
        assert_eq!(plugin.kind, PluginKind::FruityWrapper);
        assert_eq!(plugin.display_name(), "ValhallaSupermassive");
        let w = plugin.wrapper.as_ref().unwrap();
        assert_eq!(w.wrapper_version, 12);
        assert_eq!(
            w.wrapped_path.as_deref(),
            Some(r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3")
        );
    }
}
