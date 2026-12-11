use super::JumpTable;
use crate::opcode;
use bitvec::{bitvec, order::Lsb0, vec::BitVec};
use primitives::Bytes;
use std::vec::Vec;

/// Analyzes the bytecode for use in [`LegacyAnalyzedBytecode`](crate::LegacyAnalyzedBytecode).
///
/// See [`LegacyAnalyzedBytecode`](crate::LegacyAnalyzedBytecode) for more details.
///
/// Prefer using [`LegacyAnalyzedBytecode::analyze`](crate::LegacyAnalyzedBytecode::analyze) instead.
pub fn analyze_legacy(bytecode: Bytes) -> (JumpTable, Bytes) {
    analyze(bytecode, true)
}

/// Analyzes creation code under vanilla jump semantics.
///
/// The stripped-suffix mask mirrors skeleton artifacts, and creation code
/// never runs from one. The suffix detector would also misread it: the
/// constructor arguments appended after the creation code end in two bytes
/// that it takes as a trailer length.
pub fn analyze_legacy_initcode(bytecode: Bytes) -> (JumpTable, Bytes) {
    analyze(bytecode, false)
}

fn analyze(bytecode: Bytes, mask_stripped_suffix: bool) -> (JumpTable, Bytes) {
    if bytecode.is_empty() {
        return (JumpTable::default(), Bytes::from_static(&[opcode::STOP]));
    }

    let mut jumps: BitVec<u8> = bitvec![u8, Lsb0; 0; bytecode.len()];
    let range = bytecode.as_ptr_range();
    let start = range.start;
    let mut iterator = start;
    let end = range.end;
    let mut opcode = 0;

    while iterator < end {
        opcode = unsafe { *iterator };
        if opcode == opcode::JUMPDEST {
            // SAFETY: Jumps are max length of the code
            unsafe { jumps.set_unchecked(iterator.offset_from(start) as usize, true) }
            iterator = unsafe { iterator.add(1) };
        } else {
            let push_offset = opcode.wrapping_sub(opcode::PUSH1);
            if push_offset < 32 {
                // SAFETY: Iterator access range is checked in the while loop
                iterator = unsafe { iterator.add(push_offset as usize + 2) };
            } else {
                // SAFETY: Iterator access range is checked in the while loop
                iterator = unsafe { iterator.add(1) };
            }
        }
    }

    // Hardened jump semantics: positions inside the stripped suffix
    // (Solidity CBOR metadata trailer + trailing zeros) are never valid
    // jump targets, mirroring the skeleton artifacts which are compiled
    // from the stripped code and have no blocks there. Boundary detection
    // must stay equivalent to revmc::emse::strip_emse_suffixes.
    if mask_stripped_suffix {
        let stripped_len = super::emse::emse_stripped_len(&bytecode);
        if stripped_len < bytecode.len() {
            jumps[stripped_len..].fill(false);
        }
    }

    let padding = (iterator as usize) - (end as usize) + (opcode != opcode::STOP) as usize;
    let bytecode = if padding > 0 {
        let mut padded = Vec::with_capacity(bytecode.len() + padding);
        padded.extend_from_slice(&bytecode);
        padded.resize(padded.len() + padding, 0);
        Bytes::from(padded)
    } else {
        bytecode
    };

    (JumpTable::new(jumps), bytecode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bytecode_ends_with_stop_no_padding_needed() {
        let bytecode = vec![
            opcode::PUSH1,
            0x01,
            opcode::PUSH1,
            0x02,
            opcode::ADD,
            opcode::STOP,
        ];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len());
    }

    #[test]
    fn test_bytecode_ends_without_stop_requires_padding() {
        let bytecode = vec![opcode::PUSH1, 0x01, opcode::PUSH1, 0x02, opcode::ADD];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len() + 1);
    }

    #[test]
    fn test_bytecode_ends_with_push16_requires_17_bytes_padding() {
        let bytecode = vec![opcode::PUSH1, 0x01, opcode::PUSH16];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len() + 17);
    }

    #[test]
    fn test_bytecode_ends_with_push2_requires_2_bytes_padding() {
        let bytecode = vec![opcode::PUSH1, 0x01, opcode::PUSH2, 0x02];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len() + 2);
    }

    #[test]
    fn test_empty_bytecode_requires_stop() {
        let bytecode = vec![];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), 1); // Just STOP
    }

    #[test]
    fn test_bytecode_with_jumpdest_at_start() {
        let bytecode = vec![opcode::JUMPDEST, opcode::PUSH1, 0x01, opcode::STOP];
        let (jump_table, _) = analyze_legacy(bytecode.clone().into());
        assert!(jump_table.is_valid(0)); // First byte should be a valid jumpdest
    }

    #[test]
    fn test_bytecode_with_jumpdest_after_push() {
        let bytecode = vec![opcode::PUSH1, 0x01, opcode::JUMPDEST, opcode::STOP];
        let (jump_table, _) = analyze_legacy(bytecode.clone().into());
        assert!(jump_table.is_valid(2)); // JUMPDEST should be at position 2
    }

    #[test]
    fn test_bytecode_with_multiple_jumpdests() {
        let bytecode = vec![
            opcode::JUMPDEST,
            opcode::PUSH1,
            0x01,
            opcode::JUMPDEST,
            opcode::STOP,
        ];
        let (jump_table, _) = analyze_legacy(bytecode.clone().into());
        assert!(jump_table.is_valid(0)); // First JUMPDEST
        assert!(jump_table.is_valid(3)); // Second JUMPDEST
    }

    #[test]
    fn test_bytecode_with_max_push32() {
        let bytecode = vec![opcode::PUSH32];
        let (_, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len() + 33); // PUSH32 + 32 bytes + STOP
    }

    #[test]
    fn test_bytecode_with_invalid_opcode() {
        let bytecode = vec![0xFF, opcode::STOP]; // 0xFF is an invalid opcode
        let (jump_table, _) = analyze_legacy(bytecode.clone().into());
        assert!(!jump_table.is_valid(0)); // Invalid opcode should not be a jumpdest
    }

    #[test]
    fn test_bytecode_with_sequential_pushes() {
        let bytecode = vec![
            opcode::PUSH1,
            0x01,
            opcode::PUSH2,
            0x02,
            0x03,
            opcode::PUSH4,
            0x04,
            0x05,
            0x06,
            0x07,
            opcode::STOP,
        ];
        let (jump_table, padded_bytecode) = analyze_legacy(bytecode.clone().into());
        assert_eq!(padded_bytecode.len(), bytecode.len());
        assert!(!jump_table.is_valid(0)); // PUSH1
        assert!(!jump_table.is_valid(2)); // PUSH2
        assert!(!jump_table.is_valid(5)); // PUSH4
    }

    #[test]
    fn test_metadata_jumpdest_is_masked() {
        // Recognizable CBOR trailer whose second byte is 0x5b at an
        // instruction boundary; vanilla analysis would mark it valid.
        let mut trailer = vec![0xa2, opcode::JUMPDEST, 0x64];
        trailer.extend_from_slice(b"ipfs");
        let len = trailer.len() as u16;
        trailer.extend_from_slice(&len.to_be_bytes());

        let code = vec![opcode::JUMPDEST, opcode::PUSH1, 0x01, opcode::STOP];
        let mut full = code.clone();
        full.extend_from_slice(&trailer);
        let target = code.len() + 1;
        assert!(super::super::emse::unmasked_is_jumpdest(&full, target));

        let (jump_table, _) = analyze_legacy(full.into());
        assert!(jump_table.is_valid(0)); // code-region JUMPDEST stays valid
        assert!(!jump_table.is_valid(target)); // metadata JUMPDEST is masked
    }

    #[test]
    fn test_initcode_analysis_keeps_trailer_shaped_tail_valid() {
        // Bytes 3..12 have the accepted trailer shape (CBOR map byte, "ipfs"
        // text key, length 9 in the last two bytes).
        let code = vec![
            opcode::PUSH1,
            10,
            opcode::JUMP,
            0xa1,
            opcode::PUSH5,
            b'i',
            b'p',
            b'f',
            b's',
            0x00,
            opcode::JUMPDEST,
            opcode::STOP,
            0x00,
            0x09,
        ];
        assert!(!analyze_legacy(code.clone().into()).0.is_valid(10));
        assert!(analyze_legacy_initcode(code.into()).0.is_valid(10));
    }

    #[test]
    fn test_non_metadata_tail_is_not_masked() {
        // No recognizable metadata trailer: nothing is stripped, so a tail
        // JUMPDEST keeps vanilla semantics.
        let bytecode = vec![opcode::STOP, opcode::JUMPDEST, 0x01];
        let (jump_table, _) = analyze_legacy(bytecode.into());
        assert!(jump_table.is_valid(1));
    }

    #[test]
    fn test_trailing_zero_mask_is_a_no_op() {
        // Trailing zeros with no CBOR trailer: the strip DOES fire (zeros
        // are eaten) and the mask DOES run over [2, 4) — but a JUMPDEST is
        // non-zero by definition, so nothing inside a zero run can be
        // valid; the masked table must be bit-identical to vanilla.
        let bytecode = vec![opcode::STOP, opcode::JUMPDEST, 0x00, 0x00];
        let (jump_table, _) = analyze_legacy(bytecode.into());
        assert!(jump_table.is_valid(1)); // JUMPDEST before the zero run survives
        assert!(!jump_table.is_valid(2));
        assert!(!jump_table.is_valid(3));
    }

    #[test]
    fn test_bytecode_with_jumpdest_in_push_data() {
        let bytecode = vec![
            opcode::PUSH2,
            opcode::JUMPDEST, // This should not be treated as a JUMPDEST
            0x02,
            opcode::STOP,
        ];
        let (jump_table, _) = analyze_legacy(bytecode.clone().into());
        assert!(!jump_table.is_valid(1)); // JUMPDEST in push data should not be valid
    }
}
