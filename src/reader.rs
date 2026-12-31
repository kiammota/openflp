//! Bounds-checked, zero-panic binary reader and string decoding helpers.

use crate::error::{OpenFlpError, Result};

/// Maximum number of continuation bytes allowed in an FLP varint (fits `u32`/`usize`).
const MAX_VARINT_BYTES: usize = 5;

/// Cursor over an immutable byte slice with explicit offset tracking.
#[derive(Debug, Clone, Copy)]
pub struct BinaryReader<'a> {
    data: &'a [u8],
    pos: usize,
    base_offset: usize,
}

impl<'a> BinaryReader<'a> {
    /// Creates a new reader over `data` starting at stream offset `0`.
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            base_offset: 0,
        }
    }

    /// Creates a new reader over `data` whose `0` index corresponds to `base_offset` in the outer file.
    #[inline]
    pub const fn with_base_offset(data: &'a [u8], base_offset: usize) -> Self {
        Self {
            data,
            pos: 0,
            base_offset,
        }
    }

    /// Returns the absolute byte offset in the outer stream.
    #[inline]
    pub const fn offset(&self) -> usize {
        self.base_offset + self.pos
    }

    /// Returns the local position within this slice.
    #[inline]
    pub const fn position(&self) -> usize {
        self.pos
    }

    /// Returns the total length of this slice.
    #[inline]
    pub const fn len(&self) -> usize {
        self.data.len()
    }

    /// Returns `true` if the slice is empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Returns the number of unread bytes remaining.
    #[inline]
    pub const fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    /// Returns `true` when all bytes in the slice have been consumed.
    #[inline]
    pub const fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// Returns the unread tail of the slice without advancing.
    #[inline]
    pub fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    /// Reads an exact-length byte slice and advances the cursor.
    #[inline]
    pub fn read_bytes(&mut self, len: usize, context: &'static str) -> Result<&'a [u8]> {
        let available = self.remaining();
        if available < len {
            return Err(OpenFlpError::UnexpectedEof {
                context,
                offset: self.offset(),
                needed: len,
                available,
            });
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.data[start..self.pos])
    }

    /// Reads a fixed-size byte array `[u8; N]`.
    #[inline]
    pub fn read_array<const N: usize>(&mut self, context: &'static str) -> Result<[u8; N]> {
        let slice = self.read_bytes(N, context)?;
        let mut arr = [0u8; N];
        arr.copy_from_slice(slice);
        Ok(arr)
    }

    /// Reads an unsigned 8-bit integer.
    #[inline]
    pub fn read_u8(&mut self, context: &'static str) -> Result<u8> {
        let [b] = self.read_array::<1>(context)?;
        Ok(b)
    }

    /// Reads a little-endian unsigned 16-bit integer.
    #[inline]
    pub fn read_u16_le(&mut self, context: &'static str) -> Result<u16> {
        Ok(u16::from_le_bytes(self.read_array::<2>(context)?))
    }

    /// Reads a little-endian signed 16-bit integer.
    #[inline]
    pub fn read_i16_le(&mut self, context: &'static str) -> Result<i16> {
        Ok(i16::from_le_bytes(self.read_array::<2>(context)?))
    }

    /// Reads a little-endian unsigned 32-bit integer.
    #[inline]
    pub fn read_u32_le(&mut self, context: &'static str) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read_array::<4>(context)?))
    }

    /// Reads a little-endian signed 32-bit integer.
    #[inline]
    pub fn read_i32_le(&mut self, context: &'static str) -> Result<i32> {
        Ok(i32::from_le_bytes(self.read_array::<4>(context)?))
    }

    /// Reads a little-endian 32-bit IEEE-754 float.
    #[inline]
    pub fn read_f32_le(&mut self, context: &'static str) -> Result<f32> {
        Ok(f32::from_le_bytes(self.read_array::<4>(context)?))
    }

    /// Reads a little-endian 64-bit IEEE-754 float.
    #[inline]
    pub fn read_f64_le(&mut self, context: &'static str) -> Result<f64> {
        Ok(f64::from_le_bytes(self.read_array::<8>(context)?))
    }

    /// Reads an unsigned LEB128 varint used for FLP variable-length event sizes.
    ///
    /// Rejects encodings exceeding 5 bytes or overflowing `u32` so malformed files
    /// cannot cause shift overflow or unbounded length calculations.
    #[inline]
    pub fn read_varint(&mut self) -> Result<usize> {
        let (value, _) = self.read_varint_with_raw()?;
        Ok(value)
    }

    /// Reads an LEB128 varint and preserves its exact bytes only when non-minimally encoded.
    #[inline]
    pub fn read_varint_with_raw(&mut self) -> Result<(usize, Option<Box<[u8]>>)> {
        let start_offset = self.offset();
        let data = self.data;
        let start_pos = self.pos;
        if start_pos < data.len() {
            let first = data[start_pos];
            if first < 0x80 {
                self.pos = start_pos + 1;
                return Ok((usize::from(first), None));
            }
        } else {
            return Err(OpenFlpError::UnexpectedEof {
                context: "varint length",
                offset: start_offset,
                needed: 1,
                available: 0,
            });
        }

        let mut value: u64 = 0;
        let mut shift = 0u32;

        for i in 0..MAX_VARINT_BYTES {
            let byte = self.read_u8("varint length")?;
            let low = u64::from(byte & 0x7F);
            if i == MAX_VARINT_BYTES - 1 && (byte & 0xF0) != 0 {
                return Err(OpenFlpError::InvalidVarint {
                    offset: start_offset,
                });
            }
            value |= low << shift;
            if (byte & 0x80) == 0 {
                let len = usize::try_from(value).map_err(|_| OpenFlpError::InvalidVarint {
                    offset: start_offset,
                })?;
                let consumed = self.pos - start_pos;
                let minimal = minimal_varint_len(len);
                let raw = if consumed != minimal {
                    Some(Box::from(&self.data[start_pos..self.pos]))
                } else {
                    None
                };
                return Ok((len, raw));
            }
            shift += 7;
        }

        Err(OpenFlpError::InvalidVarint {
            offset: start_offset,
        })
    }
}

/// Returns the byte length of the minimal LEB128 encoding for `value`.
#[inline]
pub const fn minimal_varint_len(mut value: usize) -> usize {
    let mut len = 1;
    while value >= 0x80 {
        value >>= 7;
        len += 1;
    }
    len
}

/// Appends an unsigned LEB128 varint onto `out`.
#[inline]
pub fn encode_varint_into(mut value: usize, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

/// Encodes a null-terminated FLP text string using the target `StringEncoding`.
pub fn encode_flp_string(text: &str, encoding: StringEncoding) -> Vec<u8> {
    match encoding {
        StringEncoding::Ansi => encode_ansi_string(text),
        StringEncoding::Utf16Le => encode_utf16_string(text),
    }
}

/// Encodes text as null-terminated single-byte Windows-1252 (replacing unmapped codepoints with `?`).
pub fn encode_ansi_string(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    for ch in text.chars() {
        out.push(char_to_cp1252(ch));
    }
    out.push(0);
    out
}

/// Encodes text as null-terminated little-endian UTF-16.
pub fn encode_utf16_string(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const fn char_to_cp1252(ch: char) -> u8 {
    match ch {
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        c if (c as u32) <= 0xFF => c as u8,
        _ => b'?',
    }
}

/// String encoding used by FLP text events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StringEncoding {
    /// Legacy single-byte ASCII / Windows-1252 (FL Studio <= 11.1.x).
    Ansi,
    /// Little-endian UTF-16 (FL Studio >= 11.5 / 12.0).
    Utf16Le,
}

/// Decodes a null-terminated FLP string using the expected `encoding`, returning `(text, had_lossy)`.
pub fn decode_flp_string(bytes: &[u8], encoding: StringEncoding) -> (String, bool) {
    match encoding {
        StringEncoding::Ansi => decode_ansi_string(bytes),
        StringEncoding::Utf16Le => decode_utf16_or_fallback(bytes),
    }
}

/// Decodes an ASCII/Windows-1252 null-terminated string.
pub fn decode_ansi_string(bytes: &[u8]) -> (String, bool) {
    // Single-pass 16-byte vectorizable scan for either NUL (0x00) or non-ASCII (>= 0x80).
    let mut pos = 0usize;
    let mut all_ascii = true;
    while pos + 16 <= bytes.len() {
        let blk = &bytes[pos..pos + 16];
        let mut ok = true;
        for &b in blk {
            ok &= b.wrapping_sub(1) < 0x7F;
        }
        if !ok {
            break;
        }
        pos += 16;
    }
    while pos < bytes.len() {
        let b = bytes[pos];
        if b == 0 {
            break;
        }
        if b >= 0x80 {
            all_ascii = false;
            break;
        }
        pos += 1;
    }

    if all_ascii {
        if pos == 0 {
            return (String::new(), false);
        }
        return (
            String::from_utf8(bytes[..pos].to_vec()).unwrap_or_default(),
            false,
        );
    }

    let end = match bytes[pos..].iter().position(|&b| b == 0) {
        Some(rel) => pos + rel,
        None => bytes.len(),
    };
    let trimmed = &bytes[..end];
    // Windows-1252 / Latin-1 fallback preserving characters cleanly without panicking.
    let mut out = String::with_capacity(trimmed.len());
    let mut lossy = false;
    for &b in trimmed {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(cp1252_to_char(b, &mut lossy));
        }
    }
    (out, lossy)
}

/// Decodes a UTF-16LE null-terminated string, falling back cleanly on odd lengths or lone surrogates.
pub fn decode_utf16_or_fallback(bytes: &[u8]) -> (String, bool) {
    if bytes.is_empty() {
        return (String::new(), false);
    }
    let even_len = bytes.len() & !1;
    let lossy_odd = even_len != bytes.len();
    let even = &bytes[..even_len];

    // 16-byte (8 code unit) SIMD-friendly scan: unit is non-zero ASCII iff `u.wrapping_sub(1) < 0x007F`.
    let mut pos = 0usize;
    let mut all_ascii = true;
    while pos + 16 <= even_len {
        let blk = &even[pos..pos + 16];
        let mut ok = true;
        let mut j = 0;
        while j < 16 {
            let u = u16::from_le_bytes([blk[j], blk[j + 1]]);
            ok &= u.wrapping_sub(1) < 0x007F;
            j += 2;
        }
        if !ok {
            break;
        }
        pos += 16;
    }
    while pos < even_len {
        let u = u16::from_le_bytes([even[pos], even[pos + 1]]);
        if u == 0 {
            break;
        }
        if u >= 0x80 {
            all_ascii = false;
            break;
        }
        pos += 2;
    }

    if all_ascii {
        let char_len = pos / 2;
        if char_len == 0 {
            return (String::new(), lossy_odd);
        }
        let ascii_bytes = &even[..pos];
        let mut buf = vec![0u8; char_len];
        for (dst, src) in buf.chunks_exact_mut(8).zip(ascii_bytes.chunks_exact(16)) {
            dst[0] = src[0];
            dst[1] = src[2];
            dst[2] = src[4];
            dst[3] = src[6];
            dst[4] = src[8];
            dst[5] = src[10];
            dst[6] = src[12];
            dst[7] = src[14];
        }
        let tail_dst = &mut buf[char_len & !7..];
        let tail_src = &ascii_bytes[ascii_bytes.len() & !15..];
        for (d, s) in tail_dst.iter_mut().zip(tail_src.chunks_exact(2)) {
            *d = s[0];
        }
        return (String::from_utf8(buf).unwrap_or_default(), lossy_odd);
    }

    // Unicode fallback directly over chunks_exact(2), avoiding any intermediate Vec<u16>.
    let mut end = pos;
    while end < even_len {
        if even[end] == 0 && even[end + 1] == 0 {
            break;
        }
        end += 2;
    }
    let mut out = String::with_capacity(end / 2);
    let mut lossy = lossy_odd;
    let units = even[..end]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]));
    for res in char::decode_utf16(units) {
        match res {
            Ok(ch) => out.push(ch),
            Err(_) => {
                lossy = true;
                out.push('\u{FFFD}');
            }
        }
    }
    (out, lossy)
}

fn cp1252_to_char(byte: u8, lossy: &mut bool) -> char {
    match byte {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        0x81 | 0x8D | 0x8F | 0x90 | 0x9D => {
            *lossy = true;
            '\u{FFFD}'
        }
        _ => byte as char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_decodes_single_and_multi_byte() {
        let mut r = BinaryReader::new(&[0x00, 0x7f, 0x80, 0x01, 0xac, 0x02]);
        assert_eq!(r.read_varint().unwrap(), 0);
        assert_eq!(r.read_varint().unwrap(), 127);
        assert_eq!(r.read_varint().unwrap(), 128);
        assert_eq!(r.read_varint().unwrap(), 300);
    }

    #[test]
    fn varint_rejects_overflow_or_eof() {
        let mut r = BinaryReader::new(&[0x80, 0x80, 0x80, 0x80, 0x80]);
        assert!(matches!(
            r.read_varint(),
            Err(OpenFlpError::InvalidVarint { offset: 0 })
        ));

        let mut eof = BinaryReader::new(&[0x80]);
        assert!(matches!(
            eof.read_varint(),
            Err(OpenFlpError::UnexpectedEof { offset: 1, .. })
        ));
    }

    #[test]
    fn string_decoding_handles_ansi_and_utf16() {
        let (s1, lossy1) = decode_flp_string(b"Kick\x00extra", StringEncoding::Ansi);
        assert_eq!(s1, "Kick");
        assert!(!lossy1);

        let utf16: Vec<u8> = "Sérum"
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let (s2, lossy2) = decode_flp_string(&utf16, StringEncoding::Utf16Le);
        assert_eq!(s2, "Sérum");
        assert!(!lossy2);
    }

    #[test]
    fn simd_string_decoders_match_scalar_across_lengths_and_boundaries() {
        let ref_ansi = |bytes: &[u8]| -> (String, bool) {
            let trimmed = match bytes.iter().position(|&b| b == 0) {
                Some(idx) => &bytes[..idx],
                None => bytes,
            };
            let mut out = String::with_capacity(trimmed.len());
            let mut lossy = false;
            for &b in trimmed {
                if b < 0x80 {
                    out.push(b as char);
                } else {
                    out.push(cp1252_to_char(b, &mut lossy));
                }
            }
            (out, lossy)
        };

        let ref_utf16 = |bytes: &[u8]| -> (String, bool) {
            if bytes.is_empty() {
                return (String::new(), false);
            }
            let even_len = bytes.len() & !1;
            let mut lossy = even_len != bytes.len();
            let mut units = Vec::with_capacity(even_len / 2);
            for c in bytes[..even_len].chunks_exact(2) {
                let u = u16::from_le_bytes([c[0], c[1]]);
                if u == 0 {
                    break;
                }
                units.push(u);
            }
            let mut out = String::new();
            for r in char::decode_utf16(units) {
                match r {
                    Ok(ch) => out.push(ch),
                    Err(_) => {
                        lossy = true;
                        out.push('\u{FFFD}');
                    }
                }
            }
            (out, lossy)
        };

        // Sweep lengths 0..=48 across pure ASCII, embedded NUL, CP1252, Unicode, surrogates, and odd tails.
        for len in 0..=48usize {
            let mut ascii_nul: Vec<u8> = (0..len).map(|i| b'a' + (i as u8 % 26)).collect();
            assert_eq!(decode_ansi_string(&ascii_nul), ref_ansi(&ascii_nul));
            ascii_nul.push(0);
            ascii_nul.extend_from_slice(b"ignored_tail");
            assert_eq!(decode_ansi_string(&ascii_nul), ref_ansi(&ascii_nul));

            let mut cp1252 = ascii_nul.clone();
            if len > 0 {
                cp1252[len - 1] = 0x80; // Euro sign
            }
            assert_eq!(decode_ansi_string(&cp1252), ref_ansi(&cp1252));
            if len > 0 {
                cp1252[len - 1] = 0x81; // Unmapped CP1252 (lossy)
                assert_eq!(decode_ansi_string(&cp1252), ref_ansi(&cp1252));
            }
        }

        for chars in 0..=40usize {
            let mut u16_ascii = Vec::with_capacity((chars + 2) * 2);
            for i in 0..chars {
                u16_ascii.extend_from_slice(&(u16::from(b'A') + (i as u16 % 26)).to_le_bytes());
            }
            assert_eq!(decode_utf16_or_fallback(&u16_ascii), ref_utf16(&u16_ascii));

            let mut with_nul = u16_ascii.clone();
            with_nul.extend_from_slice(&[0, 0, b'Z', 0]);
            assert_eq!(decode_utf16_or_fallback(&with_nul), ref_utf16(&with_nul));

            let mut odd = with_nul.clone();
            odd.push(0xAA);
            assert_eq!(decode_utf16_or_fallback(&odd), ref_utf16(&odd));

            let mut non_ascii = u16_ascii.clone();
            non_ascii.extend_from_slice(&0x00E9u16.to_le_bytes()); // é
            non_ascii.extend_from_slice(&0xD800u16.to_le_bytes()); // lone surrogate -> lossy
            non_ascii.extend_from_slice(&0u16.to_le_bytes());
            assert_eq!(decode_utf16_or_fallback(&non_ascii), ref_utf16(&non_ascii));
        }
    }
}
