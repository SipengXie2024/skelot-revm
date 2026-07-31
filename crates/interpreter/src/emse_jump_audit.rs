//! Global audit counter for the hardened jump semantics ([JUMP-HIT]).
//!
//! `analyze_legacy` masks stripped-metadata positions out of the legacy
//! jump table. This counter records, on the invalid-jump cold path, how
//! often a rejected target would have been a valid JUMPDEST under vanilla
//! (unmasked) semantics — i.e. how often the hardening actually changed an
//! outcome. Replay drivers read it after the timed window; the counting
//! itself never touches the valid-jump hot path.

use bytecode::{legacy, Bytecode};
use core::sync::atomic::{AtomicU64, Ordering};

static MASKED_JUMP_HITS: AtomicU64 = AtomicU64::new(0);

/// Total jumps rejected by the mask that vanilla semantics would accept.
pub fn masked_jump_hits() -> u64 {
    MASKED_JUMP_HITS.load(Ordering::Relaxed)
}

/// Read and reset the counter (for per-arm or per-tx attribution in
/// untimed drivers).
pub fn take_masked_jump_hits() -> u64 {
    MASKED_JUMP_HITS.swap(0, Ordering::Relaxed)
}

#[cold]
#[inline(never)]
pub(crate) fn record_if_masked_hit(bytecode: &Bytecode, target: usize) {
    let code = bytecode.original_byte_slice();
    if target >= code.len() {
        return;
    }
    if target < legacy::emse_stripped_len(code) {
        return;
    }
    if legacy::unmasked_is_jumpdest(code, target) {
        MASKED_JUMP_HITS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Serializes tests that assert deltas on the global counter (cargo runs
/// tests as threads in one process; concurrent increments would flake).
#[cfg(test)]
pub(crate) static TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use bytecode::opcode;
    use primitives::Bytes;

    #[test]
    fn counts_only_vanilla_valid_targets_in_stripped_region() {
        let _serial = TEST_MUTEX.lock().unwrap();
        let mut trailer = vec![0xa2, opcode::JUMPDEST, 0x64];
        trailer.extend_from_slice(b"ipfs");
        let len = trailer.len() as u16;
        trailer.extend_from_slice(&len.to_be_bytes());

        let code = vec![opcode::JUMPDEST, opcode::STOP];
        let mut full = code.clone();
        full.extend_from_slice(&trailer);
        let bc = Bytecode::new_legacy(Bytes::from(full));

        let before = masked_jump_hits();
        // Metadata JUMPDEST at an instruction boundary: masked, vanilla-valid.
        record_if_masked_hit(&bc, code.len() + 1);
        assert_eq!(masked_jump_hits(), before + 1);

        // Metadata byte that is not a vanilla JUMPDEST: no count.
        record_if_masked_hit(&bc, code.len());
        // Out of range: no count.
        record_if_masked_hit(&bc, 10_000);
        // Code region (would only reach here if the table said invalid,
        // e.g. plain wild jump): no count.
        record_if_masked_hit(&bc, 1);
        assert_eq!(masked_jump_hits(), before + 1);
    }
}
