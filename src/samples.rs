//! Audio sample references and FL Studio path token helpers.

use std::path::Path;

/// Known FL Studio path macro prefixes used inside `.flp` sample references.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PathMacro {
    /// `%FLStudioFactoryData%`
    FactoryData,
    /// `%FLStudioUserData%`
    UserData,
    /// `%FLStudioData%`
    LegacyData,
    /// `%FLStudioProjectData%`
    ProjectData,
}

/// Reference to an external audio sample used by a Sampler or Audio Clip channel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SampleReference {
    /// Owning channel index in the Channel Rack.
    pub channel_index: u16,
    /// Raw path string stored in event `196` (`SampleFileName`).
    pub raw_path: String,
    /// Detected FL Studio path macro prefix, if present.
    pub macro_prefix: Option<PathMacro>,
}

impl SampleReference {
    /// Builds a `SampleReference` from an event `196` path string.
    pub fn new(channel_index: u16, raw_path: String) -> Self {
        let macro_prefix = if raw_path.starts_with("%FLStudioFactoryData%") {
            Some(PathMacro::FactoryData)
        } else if raw_path.starts_with("%FLStudioUserData%") {
            Some(PathMacro::UserData)
        } else if raw_path.starts_with("%FLStudioData%") {
            Some(PathMacro::LegacyData)
        } else if raw_path.starts_with("%FLStudioProjectData%") {
            Some(PathMacro::ProjectData)
        } else {
            None
        };

        Self {
            channel_index,
            raw_path,
            macro_prefix,
        }
    }

    /// Updates `raw_path` and refreshes the detected FL Studio [`PathMacro`] prefix.
    pub fn set_path(&mut self, path: impl Into<String>) {
        let updated = Self::new(self.channel_index, path.into());
        self.raw_path = updated.raw_path;
        self.macro_prefix = updated.macro_prefix;
    }

    /// Returns the file name portion of `raw_path`, handling both Windows `\` and `/` separators.
    pub fn file_name(&self) -> Option<&str> {
        let normalized = self.raw_path.rsplit(['\\', '/']).next()?;
        if normalized.is_empty() {
            None
        } else {
            Some(normalized)
        }
    }

    /// Returns the leading `%...%` FL Studio path macro token, if `raw_path` begins with one
    /// (for example `"%FLStudioFactoryData%"` or `"%ILSharedData%"`).
    pub fn macro_token(&self) -> Option<&str> {
        let rest = self.raw_path.strip_prefix('%')?;
        let end = rest.find('%')?;
        if end == 0 {
            return None;
        }
        Some(&self.raw_path[..end + 2])
    }

    /// Returns `true` if `raw_path` appears to be an absolute filesystem path (not a macro or relative path).
    pub fn is_absolute_host_path(&self) -> bool {
        if self.macro_prefix.is_some() || self.macro_token().is_some() {
            return false;
        }
        let bytes = self.raw_path.as_bytes();
        let is_win_drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/');
        is_win_drive || self.raw_path.starts_with("\\\\") || Path::new(&self.raw_path).is_absolute()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_macros_and_filenames() {
        let s = SampleReference::new(
            0,
            r"%FLStudioFactoryData%\Data\Patches\Packs\Legacy\Kick.wav".into(),
        );
        assert_eq!(s.macro_prefix, Some(PathMacro::FactoryData));
        assert_eq!(s.file_name(), Some("Kick.wav"));
        assert!(!s.is_absolute_host_path());

        let abs = SampleReference::new(1, r"C:\Samples\snare.wav".into());
        assert!(abs.is_absolute_host_path());
        assert_eq!(abs.file_name(), Some("snare.wav"));
    }
}
