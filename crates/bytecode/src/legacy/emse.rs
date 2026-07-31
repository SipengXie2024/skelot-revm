//! EMSE metadata-boundary detection for the hardened jump semantics.
//!
//! `analyze_legacy` masks every position inside the stripped suffix
//! (Solidity CBOR metadata trailer plus trailing zero bytes) out of the
//! legacy jump table, so a JUMPDEST byte inside metadata is never a valid
//! jump target. The boundary detection here MUST stay byte-for-byte
//! equivalent to `revmc::emse::strip_emse_suffixes`; the two copies are
//! kept in sync MANUALLY (no automated cross-repo test) — any change to
//! either implementation must be mirrored and re-verified by hand.

use crate::opcode;
use std::vec::Vec;

/// Length of the leading code region after stripping the Solidity CBOR
/// metadata trailer (if present) and trailing zero bytes.
pub fn emse_stripped_len(bytes: &[u8]) -> usize {
    strip_trailing_zeroes(strip_solidity_cbor_metadata(bytes)).len()
}

/// `true` if `target` is a valid JUMPDEST under vanilla (unmasked)
/// yellow-paper jump semantics: an instruction-boundary 0x5b anywhere in
/// the code, metadata included.
pub fn unmasked_is_jumpdest(code: &[u8], target: usize) -> bool {
    let mut i = 0;
    while i < code.len() {
        if i == target {
            return code[i] == opcode::JUMPDEST;
        }
        if i > target {
            return false;
        }
        let op = code[i];
        i += 1;
        if (opcode::PUSH1..=opcode::PUSH32).contains(&op) {
            i += (op - opcode::PUSH0) as usize;
        }
    }
    false
}

fn strip_solidity_cbor_metadata(bytes: &[u8]) -> &[u8] {
    if bytes.len() < 2 {
        return bytes;
    }
    let metadata_len =
        u16::from_be_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]]) as usize;
    if metadata_len == 0 || bytes.len() < metadata_len + 2 {
        return bytes;
    }
    let metadata_start = bytes.len() - 2 - metadata_len;
    let metadata = &bytes[metadata_start..bytes.len() - 2];
    if looks_like_solidity_cbor_metadata(metadata) {
        &bytes[..metadata_start]
    } else {
        bytes
    }
}

fn strip_trailing_zeroes(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    &bytes[..end]
}

fn looks_like_solidity_cbor_metadata(metadata: &[u8]) -> bool {
    if metadata.is_empty() {
        return false;
    }
    let first = metadata[0];
    let is_cbor_map = (first & 0xe0) == 0xa0 || first == 0xbf;
    is_cbor_map
        && ["ipfs", "bzzr0", "bzzr1", "solc", "experimental"]
            .iter()
            .any(|key| cbor_text_key_appears(metadata, key.as_bytes()))
}

fn cbor_text_key_appears(metadata: &[u8], key: &[u8]) -> bool {
    if key.len() >= 24 {
        return false;
    }
    let mut encoded = Vec::with_capacity(key.len() + 1);
    encoded.push(0x60 | key.len() as u8);
    encoded.extend_from_slice(key);
    metadata.windows(encoded.len()).any(|window| window == encoded.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real Solidity metadata trailer shape: 0xa2 CBOR map with an "ipfs"
    /// key, terminated by the two-byte big-endian length.
    pub(crate) fn sample_metadata_trailer() -> Vec<u8> {
        let mut metadata = vec![0xa2];
        metadata.push(0x64);
        metadata.extend_from_slice(b"ipfs");
        metadata.push(0x58);
        metadata.push(0x22);
        metadata.extend_from_slice(&[0x12; 34]);
        metadata.push(0x64);
        metadata.extend_from_slice(b"solc");
        metadata.extend_from_slice(&[0x43, 0x00, 0x08, 0x1a]);
        let len = metadata.len() as u16;
        metadata.extend_from_slice(&len.to_be_bytes());
        metadata
    }

    #[test]
    fn strips_metadata_trailer() {
        // Non-zero last code byte: trailing-zero stripping (which also eats
        // a genuine trailing STOP, same as revmc) is covered separately.
        let code = [0x60, 0x2a, 0x01];
        let mut full = code.to_vec();
        full.extend_from_slice(&sample_metadata_trailer());
        assert_eq!(emse_stripped_len(&full), code.len());
    }

    #[test]
    fn trailing_stop_is_stripped_like_any_zero_byte() {
        let mut full = vec![0x60, 0x2a, opcode::STOP];
        full.extend_from_slice(&sample_metadata_trailer());
        assert_eq!(emse_stripped_len(&full), 2);
    }

    #[test]
    fn strips_trailing_zeroes_after_metadata() {
        let code = [0x60, 0x2a, opcode::RETURN];
        let mut full = code.to_vec();
        full.push(0);
        full.push(0);
        full.extend_from_slice(&sample_metadata_trailer());
        assert_eq!(emse_stripped_len(&full), code.len());
    }

    #[test]
    fn keeps_non_metadata_tail() {
        let code = [0x60, 0x2a, opcode::STOP, 0x01, 0x02, 0x00, 0x09];
        assert_eq!(emse_stripped_len(&code), code.len());
    }

    #[test]
    fn unmasked_jumpdest_sees_boundary_only() {
        let code = [opcode::JUMPDEST, opcode::PUSH2, opcode::JUMPDEST, 0x00, opcode::STOP];
        assert!(unmasked_is_jumpdest(&code, 0));
        assert!(!unmasked_is_jumpdest(&code, 2)); // inside PUSH2 immediate
        assert!(!unmasked_is_jumpdest(&code, 4)); // STOP, not JUMPDEST
        assert!(!unmasked_is_jumpdest(&code, 99));
    }

    #[test]
    fn unmasked_jumpdest_sees_metadata_positions() {
        // Minimal recognizable trailer with a boundary 0x5b as its second
        // byte: map marker, JUMPDEST, then an "ipfs" text key.
        let mut trailer = vec![0xa2, opcode::JUMPDEST, 0x64];
        trailer.extend_from_slice(b"ipfs");
        let len = trailer.len() as u16;
        trailer.extend_from_slice(&len.to_be_bytes());

        let code = [0x60, 0x2a, 0xfd];
        let mut full = code.to_vec();
        full.extend_from_slice(&trailer);
        assert_eq!(emse_stripped_len(&full), code.len());

        // Walk from 0: PUSH1 imm, REVERT, 0xa2, then the JUMPDEST boundary.
        let target = code.len() + 1;
        assert!(unmasked_is_jumpdest(&full, target));
    }
}
