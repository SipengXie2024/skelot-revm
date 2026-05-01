//! Performance Inspector. Tracks the execution time of each opcode.

use crate::Inspector;
use bytecode::OpCode;
use interpreter::{
    interpreter_types::Jumps, CallInputs, CallOutcome, CreateInputs, CreateOutcome, Interpreter,
    InterpreterTypes,
};
use revm::primitives::HashMap;
use std::time::{Duration, Instant};

/// Performance statistics for a single opcode.
#[derive(Debug, Clone, Default)]
pub struct OpCodeStats {
    /// Total number of times this opcode was executed.
    pub count: u64,
    /// Total execution time for this opcode.
    pub total_time: Duration,
    /// Minimum execution time.
    pub min_time: Duration,
    /// Maximum execution time.
    pub max_time: Duration,
}

impl OpCodeStats {
    /// Record a new execution time for this opcode.
    pub fn record(&mut self, duration: Duration) {
        self.count += 1;
        self.total_time += duration;

        if self.count == 1 {
            self.min_time = duration;
            self.max_time = duration;
        } else {
            if duration < self.min_time {
                self.min_time = duration;
            }
            if duration > self.max_time {
                self.max_time = duration;
            }
        }
    }

    /// Get the average execution time.
    pub fn average_time(&self) -> Duration {
        if self.count == 0 {
            Duration::ZERO
        } else {
            self.total_time / self.count as u32
        }
    }
}

/// Performance Inspector that tracks execution time of each opcode.
#[derive(Debug, Default)]
pub struct PerfInspector {
    /// Statistics for each opcode.
    stats: HashMap<u8, OpCodeStats>,
    /// Start time of the current opcode execution.
    current_start: Option<Instant>,
    /// Current opcode being executed.
    current_opcode: Option<u8>,
}

impl PerfInspector {
    /// Create a new performance inspector.
    pub fn new() -> Self {
        Self {
            stats: HashMap::default(),
            current_start: None,
            current_opcode: None,
        }
    }

    /// Get the statistics for all opcodes.
    pub fn get_stats(&self) -> &HashMap<u8, OpCodeStats> {
        &self.stats
    }

    /// Get statistics for a specific opcode.
    pub fn get_opcode_stats(&self, opcode: u8) -> Option<&OpCodeStats> {
        self.stats.get(&opcode)
    }

    /// Print a summary of the performance statistics.
    pub fn print_summary(&self) {
        println!("\n=== Performance Statistics ===");
        println!(
            "{:<15} {:<10} {:<15} {:<15} {:<15} {:<15}",
            "Opcode", "Count", "Total Time", "Avg Time", "Min Time", "Max Time"
        );
        println!("{}", "-".repeat(90));

        let mut sorted_stats: Vec<_> = self.stats.iter().collect();
        sorted_stats.sort_by_key(|(opcode, _)| *opcode);

        for (opcode, stats) in sorted_stats {
            let opcode_name = OpCode::new(*opcode)
                .map(|op| format!("{:?}", op))
                .unwrap_or_else(|| format!("0x{:02X}", opcode));

            println!(
                "{:<15} {:<10} {:<15.3?} {:<15.3?} {:<15.3?} {:<15.3?}",
                opcode_name,
                stats.count,
                stats.total_time,
                stats.average_time(),
                stats.min_time,
                stats.max_time
            );
        }

        // Print total statistics
        let total_time: Duration = self.stats.values().map(|s| s.total_time).sum();
        let total_count: u64 = self.stats.values().map(|s| s.count).sum();

        println!("{}", "-".repeat(90));
        println!("{:<15} {:<10} {:<15.3?}", "TOTAL", total_count, total_time);

        // Print top 10 by average time
        println!(
            "
=== Top 10 Opcodes by Average Time ==="
        );
        let mut by_time: Vec<_> = self.stats.iter().collect();
        by_time.sort_by(|a, b| b.1.average_time().partial_cmp(&a.1.average_time()).unwrap());

        for (i, (opcode, stats)) in by_time.iter().take(10).enumerate() {
            let opcode_name = OpCode::new(**opcode)
                .map(|op| format!("{:?}", op))
                .unwrap_or_else(|| format!("0x{:02X}", opcode));

            let percentage =
                (stats.total_time.as_nanos() as f64 / total_time.as_nanos() as f64) * 100.0;

            println!(
                "{}. {:<15} {:<15.3?} ({:.1}%)",
                i + 1,
                opcode_name,
                stats.average_time(),
                percentage
            );
        }

        println!();
    }
}

impl<CTX, INTR: InterpreterTypes> Inspector<CTX, INTR> for PerfInspector {
    fn step(&mut self, interp: &mut Interpreter<INTR>, _context: &mut CTX) {
        // Get the current opcode
        let opcode = interp.bytecode.opcode();
        self.current_opcode = Some(opcode);
        self.current_start = Some(Instant::now());
    }

    fn step_end(&mut self, _interp: &mut Interpreter<INTR>, _context: &mut CTX) {
        // Calculate the elapsed time and record it
        if let (Some(start), Some(opcode)) = (self.current_start.take(), self.current_opcode.take())
        {
            let elapsed = start.elapsed();
            self.stats.entry(opcode).or_default().record(elapsed);
        }
    }

    fn call(&mut self, _context: &mut CTX, _inputs: &mut CallInputs) -> Option<CallOutcome> {
        // Reset the current tracking when entering a call
        self.current_start = None;
        self.current_opcode = None;
        None
    }

    fn create(&mut self, _context: &mut CTX, _inputs: &mut CreateInputs) -> Option<CreateOutcome> {
        // Reset the current tracking when entering a create
        self.current_start = None;
        self.current_opcode = None;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InspectEvm;
    use context::Context;
    use database::{BenchmarkDB, BENCH_CALLER, BENCH_TARGET};
    use handler::{MainBuilder, MainContext};
    use primitives::{Bytes, TxKind};
    use state::bytecode::{opcode, Bytecode};

    #[test]
    fn test_perf_inspector() {
        // Create a simple contract with a few opcodes
        let contract_data: Bytes = Bytes::from(vec![
            opcode::PUSH1,
            0x1, // PUSH1 1
            opcode::PUSH1,
            0x2,          // PUSH1 2
            opcode::ADD,  // ADD
            opcode::DUP1, // DUP1
            opcode::PUSH1,
            0x3,          // PUSH1 3
            opcode::MUL,  // MUL
            opcode::STOP, // STOP
        ]);
        let bytecode = Bytecode::new_raw(contract_data);

        let ctx = Context::mainnet()
            .with_db(BenchmarkDB::new_bytecode(bytecode.clone()))
            .modify_tx_chained(|tx| {
                tx.caller = BENCH_CALLER;
                tx.kind = TxKind::Call(BENCH_TARGET);
                tx.gas_limit = 50000;
            });

        let mut evm = ctx.build_mainnet_with_inspector(PerfInspector::new());

        // Run the EVM
        evm.inspect_replay().unwrap();

        let inspector = &evm.data.inspector;

        // Verify that we collected statistics
        let stats = inspector.get_stats();
        assert!(!stats.is_empty(), "Should have collected some statistics");

        // Check specific opcodes
        assert!(
            inspector.get_opcode_stats(opcode::PUSH1).is_some(),
            "Should have PUSH1 stats"
        );
        assert!(
            inspector.get_opcode_stats(opcode::ADD).is_some(),
            "Should have ADD stats"
        );
        assert!(
            inspector.get_opcode_stats(opcode::MUL).is_some(),
            "Should have MUL stats"
        );
        assert!(
            inspector.get_opcode_stats(opcode::STOP).is_some(),
            "Should have STOP stats"
        );

        // Verify PUSH1 was called 3 times
        if let Some(push1_stats) = inspector.get_opcode_stats(opcode::PUSH1) {
            assert_eq!(
                push1_stats.count, 3,
                "PUSH1 should have been called 3 times"
            );
        }

        // Print the summary for debugging
        inspector.print_summary();
    }

    #[test]
    fn test_perf_inspector_with_jumps() {
        // Create a contract with jumps
        let contract_data: Bytes = Bytes::from(vec![
            opcode::PUSH1,
            0x1, // 0: PUSH1 1
            opcode::PUSH1,
            0xb,           // 2: PUSH1 11 (jump destination)
            opcode::JUMPI, // 4: JUMPI
            opcode::PUSH1,
            0x0, // 5: PUSH1 0 (not executed)
            opcode::PUSH1,
            0x0, // 7: PUSH1 0 (not executed)
            opcode::PUSH1,
            0x0,              // 9: PUSH1 0 (not executed)
            opcode::JUMPDEST, // 11: JUMPDEST
            opcode::STOP,     // 12: STOP
        ]);
        let bytecode = Bytecode::new_raw(contract_data);

        let ctx = Context::mainnet()
            .with_db(BenchmarkDB::new_bytecode(bytecode.clone()))
            .modify_tx_chained(|tx| {
                tx.caller = BENCH_CALLER;
                tx.kind = TxKind::Call(BENCH_TARGET);
                tx.gas_limit = 50000;
            });

        let mut evm = ctx.build_mainnet_with_inspector(PerfInspector::new());

        // Run the EVM
        evm.inspect_replay().unwrap();

        let inspector = &evm.data.inspector;

        // Verify statistics
        assert!(
            inspector.get_opcode_stats(opcode::JUMPI).is_some(),
            "Should have JUMPI stats"
        );
        assert!(
            inspector.get_opcode_stats(opcode::JUMPDEST).is_some(),
            "Should have JUMPDEST stats"
        );

        // The PUSH1 at positions 5, 7, 9 should not be executed
        if let Some(push1_stats) = inspector.get_opcode_stats(opcode::PUSH1) {
            assert_eq!(
                push1_stats.count, 2,
                "Only 2 PUSH1 instructions should be executed"
            );
        }
    }
}
