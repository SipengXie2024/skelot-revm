//! Opcode Time Inspector - Records execution time for each Opcode and supports Overhead calibration

use crate::Inspector;
use interpreter::{
    interpreter_types::Jumps, CallInputs, CallOutcome, CreateInputs, CreateOutcome, Interpreter,
    InterpreterTypes,
};
use state::bytecode::OpCode;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Statistics for each Opcode
#[derive(Debug, Clone, Default)]
pub struct OpcodeStats {
    /// Execution count
    pub count: u64,
    /// Raw duration of all samples
    pub samples: Vec<Duration>,
    /// Total duration (raw value, uncorrected)
    pub total_time: Duration,
}

impl OpcodeStats {
    /// Record an execution
    pub fn record(&mut self, duration: Duration) {
        self.count += 1;
        self.samples.push(duration);
        self.total_time += duration;
    }

    /// Calculate average duration
    pub fn average_time(&self) -> Duration {
        if self.count == 0 {
            Duration::ZERO
        } else {
            self.total_time / self.count as u32
        }
    }

    /// Calculate corrected average duration
    pub fn corrected_average(&self, overhead: Duration) -> Duration {
        if self.count == 0 {
            Duration::ZERO
        } else {
            let corrected_total = self.total_time.saturating_sub(overhead * self.count as u32);
            corrected_total / self.count as u32
        }
    }

    /// Calculate median duration
    pub fn median_time(&self) -> Duration {
        if self.samples.is_empty() {
            return Duration::ZERO;
        }
        let mut sorted = self.samples.clone();
        sorted.sort();
        let mid = sorted.len() / 2;
        if sorted.len() % 2 == 0 {
            (sorted[mid - 1] + sorted[mid]) / 2
        } else {
            sorted[mid]
        }
    }

    /// Calculate P95 duration
    pub fn p95_time(&self) -> Duration {
        if self.samples.is_empty() {
            return Duration::ZERO;
        }
        let mut sorted = self.samples.clone();
        sorted.sort();
        let idx = (sorted.len() as f64 * 0.95).ceil() as usize - 1;
        sorted[idx.min(sorted.len() - 1)]
    }
}

/// Opcode Time Inspector, supports Overhead calibration
#[derive(Debug, Default)]
pub struct OpcodeTimeInspector {
    /// Statistics for each Opcode
    stats: HashMap<u8, OpcodeStats>,
    /// Start time of current Opcode
    current_start: Option<Instant>,
    /// Opcode currently being executed
    current_opcode: Option<u8>,
    /// Timer overhead (each Instant::now + elapsed)
    timer_overhead: Duration,
    /// Framework overhead (Inspector call overhead per instruction)
    framework_overhead: Duration,
}

impl OpcodeTimeInspector {
    /// Create a new Inspector
    pub fn new() -> Self {
        Self::default()
    }

    /// Create and calibrate timer overhead
    pub fn new_calibrated() -> Self {
        let mut inspector = Self::new();
        inspector.calibrate_timer(10000);
        inspector
    }

    /// Calibrate timer overhead
    pub fn calibrate_timer(&mut self, iterations: u32) {
        let mut total = Duration::ZERO;
        for _ in 0..iterations {
            let start = Instant::now();
            let elapsed = start.elapsed();
            total += elapsed;
        }
        self.timer_overhead = total / iterations;
    }

    /// Set framework overhead (measured externally and passed in)
    pub fn set_framework_overhead(&mut self, overhead: Duration) {
        self.framework_overhead = overhead;
    }

    /// Get timer overhead
    pub fn timer_overhead(&self) -> Duration {
        self.timer_overhead
    }

    /// Get framework overhead
    pub fn framework_overhead(&self) -> Duration {
        self.framework_overhead
    }

    /// Get total overhead
    pub fn total_overhead(&self) -> Duration {
        self.timer_overhead + self.framework_overhead
    }

    /// Get all statistics
    pub fn get_stats(&self) -> &HashMap<u8, OpcodeStats> {
        &self.stats
    }

    /// Get statistics for a specific Opcode
    pub fn get_opcode_stats(&self, opcode: u8) -> Option<&OpcodeStats> {
        self.stats.get(&opcode)
    }

    /// Clear statistics
    pub fn clear(&mut self) {
        self.stats.clear();
        self.current_start = None;
        self.current_opcode = None;
    }

    /// Print statistics summary
    pub fn print_summary(&self) {
        let overhead = self.total_overhead();

        println!("\n=== Opcode Time Statistics ===");
        println!("Timer Overhead: {:?}", self.timer_overhead);
        println!("Framework Overhead: {:?}", self.framework_overhead);
        println!("Total Overhead per opcode: {:?}", overhead);
        println!(
            "\n{:<15} {:>10} {:>15} {:>15} {:>15} {:>15}",
            "Opcode", "Count", "Total", "Avg (raw)", "Avg (corr)", "Median"
        );
        println!("{}", "-".repeat(90));

        let mut sorted: Vec<_> = self.stats.iter().collect();
        sorted.sort_by_key(|(op, _)| *op);

        for (opcode, stats) in &sorted {
            let name = OpCode::new(**opcode)
                .map(|op| op.as_str())
                .unwrap_or("UNKNOWN");

            println!(
                "{:<15} {:>10} {:>15.3?} {:>15.3?} {:>15.3?} {:>15.3?}",
                name,
                stats.count,
                stats.total_time,
                stats.average_time(),
                stats.corrected_average(overhead),
                stats.median_time(),
            );
        }

        // Summary
        let total_time: Duration = self.stats.values().map(|s| s.total_time).sum();
        let total_count: u64 = self.stats.values().map(|s| s.count).sum();
        let corrected_total = total_time.saturating_sub(overhead * total_count as u32);

        println!("{}", "-".repeat(90));
        println!(
            "{:<15} {:>10} {:>15.3?} {:>15} {:>15.3?}",
            "TOTAL", total_count, total_time, "", corrected_total
        );

        // Top 10 by total time
        println!("\n=== Top 10 by Total Time ===");
        let mut by_time: Vec<_> = self.stats.iter().collect();
        by_time.sort_by(|a, b| b.1.total_time.cmp(&a.1.total_time));

        for (i, (opcode, stats)) in by_time.iter().take(10).enumerate() {
            let name = OpCode::new(**opcode)
                .map(|op| op.as_str())
                .unwrap_or("UNKNOWN");

            let pct = if total_time.as_nanos() > 0 {
                (stats.total_time.as_nanos() as f64 / total_time.as_nanos() as f64) * 100.0
            } else {
                0.0
            };

            println!(
                "{}. {:<15} {:>10} {:>15.3?} ({:.1}%)",
                i + 1,
                name,
                stats.count,
                stats.total_time,
                pct
            );
        }
        println!();
    }
}

impl<CTX, INTR: InterpreterTypes> Inspector<CTX, INTR> for OpcodeTimeInspector {
    fn step(&mut self, interp: &mut Interpreter<INTR>, _context: &mut CTX) {
        let opcode = interp.bytecode.opcode();
        self.current_opcode = Some(opcode);
        self.current_start = Some(Instant::now());
    }

    fn step_end(&mut self, _interp: &mut Interpreter<INTR>, _context: &mut CTX) {
        if let (Some(start), Some(opcode)) = (self.current_start.take(), self.current_opcode.take())
        {
            let elapsed = start.elapsed();
            self.stats.entry(opcode).or_default().record(elapsed);
        }
    }

    fn call(&mut self, _context: &mut CTX, _inputs: &mut CallInputs) -> Option<CallOutcome> {
        self.current_start = None;
        self.current_opcode = None;
        None
    }

    fn create(&mut self, _context: &mut CTX, _inputs: &mut CreateInputs) -> Option<CreateOutcome> {
        self.current_start = None;
        self.current_opcode = None;
        None
    }
}

/// No-op Inspector, used to measure framework overhead
#[derive(Debug, Default)]
pub struct NoOpInspector;

impl<CTX, INTR: InterpreterTypes> Inspector<CTX, INTR> for NoOpInspector {
    fn step(&mut self, _interp: &mut Interpreter<INTR>, _context: &mut CTX) {}
    fn step_end(&mut self, _interp: &mut Interpreter<INTR>, _context: &mut CTX) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InspectEvm;
    use context::{Context, TxEnv};
    use database::{BenchmarkDB, BENCH_CALLER, BENCH_TARGET};
    use handler::{MainBuilder, MainContext};
    use primitives::TxKind;
    use state::{bytecode::opcode, Bytecode};

    #[test]
    fn test_timer_calibration() {
        let mut inspector = OpcodeTimeInspector::new();
        assert_eq!(inspector.timer_overhead(), Duration::ZERO);

        inspector.calibrate_timer(1000);
        assert!(inspector.timer_overhead() > Duration::ZERO);
        assert!(inspector.timer_overhead() < Duration::from_micros(100));
    }

    #[test]
    fn test_opcode_stats() {
        let mut stats = OpcodeStats::default();

        stats.record(Duration::from_nanos(100));
        stats.record(Duration::from_nanos(200));
        stats.record(Duration::from_nanos(300));

        assert_eq!(stats.count, 3);
        assert_eq!(stats.samples.len(), 3);
        assert_eq!(stats.total_time, Duration::from_nanos(600));
        assert_eq!(stats.average_time(), Duration::from_nanos(200));
        assert_eq!(stats.median_time(), Duration::from_nanos(200));
    }

    #[test]
    fn test_corrected_average() {
        let mut stats = OpcodeStats::default();

        stats.record(Duration::from_nanos(100));
        stats.record(Duration::from_nanos(100));

        let overhead = Duration::from_nanos(20);
        assert_eq!(stats.corrected_average(overhead), Duration::from_nanos(80));
    }

    #[test]
    fn test_p95_time() {
        let mut stats = OpcodeStats::default();
        for i in 1..=100 {
            stats.record(Duration::from_nanos(i));
        }
        // P95 of 1..100 should be around 95
        assert!(stats.p95_time() >= Duration::from_nanos(95));
    }

    #[test]
    fn test_inspector_data_collection() {
        let bytecode_data = [
            opcode::PUSH1,
            0x1,
            opcode::PUSH1,
            0x2,
            opcode::ADD,
            opcode::STOP,
        ];
        let bytecode = Bytecode::new_raw(bytecode_data.to_vec().into());
        let ctx = Context::mainnet().with_db(BenchmarkDB::new_bytecode(bytecode));
        let mut evm = ctx.build_mainnet_with_inspector(OpcodeTimeInspector::new_calibrated());

        let result = evm.inspect_one_tx(
            TxEnv::builder()
                .caller(BENCH_CALLER)
                .kind(TxKind::Call(BENCH_TARGET))
                .gas_limit(21100)
                .build()
                .unwrap(),
        );
        assert!(result.is_ok());

        // Access inspector field directly to verify data
        let inspector = &evm.inspector;
        let stats = inspector.get_stats();

        // Verify data collected
        assert!(!stats.is_empty(), "Should have collected statistics");

        // Verify PUSH1 called 2 times
        let push1_stats = inspector.get_opcode_stats(opcode::PUSH1);
        assert!(push1_stats.is_some(), "Should have PUSH1 stats");
        assert_eq!(
            push1_stats.unwrap().count,
            2,
            "PUSH1 should be called 2 times"
        );

        // Verify ADD called 1 time
        let add_stats = inspector.get_opcode_stats(opcode::ADD);
        assert!(add_stats.is_some(), "Should have ADD stats");
        assert_eq!(add_stats.unwrap().count, 1, "ADD should be called 1 time");

        // Verify STOP called 1 time
        let stop_stats = inspector.get_opcode_stats(opcode::STOP);
        assert!(stop_stats.is_some(), "Should have STOP stats");
        assert_eq!(stop_stats.unwrap().count, 1, "STOP should be called 1 time");

        // Verify time data is valid (greater than zero)
        assert!(push1_stats.unwrap().total_time > Duration::ZERO);
    }

    #[test]
    fn test_into_inspector() {
        let bytecode_data = [opcode::PUSH1, 0x1, opcode::STOP];
        let bytecode = Bytecode::new_raw(bytecode_data.to_vec().into());
        let ctx = Context::mainnet().with_db(BenchmarkDB::new_bytecode(bytecode));
        let mut evm = ctx.build_mainnet_with_inspector(OpcodeTimeInspector::new_calibrated());

        evm.inspect_one_tx(
            TxEnv::builder()
                .caller(BENCH_CALLER)
                .kind(TxKind::Call(BENCH_TARGET))
                .gas_limit(21100)
                .build()
                .unwrap(),
        )
        .unwrap();

        // Use into_inspector to extract ownership of inspector
        let inspector = evm.into_inspector();
        assert!(!inspector.get_stats().is_empty());
        assert!(inspector.get_opcode_stats(opcode::PUSH1).is_some());
    }

    #[test]
    fn test_print_summary() {
        let mut inspector = OpcodeTimeInspector::new_calibrated();

        // Simulate some data
        inspector
            .stats
            .entry(opcode::PUSH1)
            .or_default()
            .record(Duration::from_nanos(100));
        inspector
            .stats
            .entry(opcode::PUSH1)
            .or_default()
            .record(Duration::from_nanos(150));
        inspector
            .stats
            .entry(opcode::ADD)
            .or_default()
            .record(Duration::from_nanos(200));
        inspector
            .stats
            .entry(opcode::STOP)
            .or_default()
            .record(Duration::from_nanos(50));

        // Verify print_summary does not panic
        inspector.print_summary();

        // Verify data correct
        assert_eq!(inspector.get_opcode_stats(opcode::PUSH1).unwrap().count, 2);
        assert_eq!(inspector.get_opcode_stats(opcode::ADD).unwrap().count, 1);
    }

    #[test]
    fn test_clear() {
        let mut inspector = OpcodeTimeInspector::new();
        inspector
            .stats
            .entry(opcode::PUSH1)
            .or_default()
            .record(Duration::from_nanos(100));

        assert!(!inspector.get_stats().is_empty());
        inspector.clear();
        assert!(inspector.get_stats().is_empty());
    }

    #[test]
    fn test_noop_inspector_runs() {
        let bytecode_data = [opcode::PUSH1, 0x1, opcode::STOP];
        let bytecode = Bytecode::new_raw(bytecode_data.to_vec().into());
        let ctx = Context::mainnet().with_db(BenchmarkDB::new_bytecode(bytecode));
        let mut evm = ctx.build_mainnet_with_inspector(NoOpInspector);

        let result = evm.inspect_one_tx(
            TxEnv::builder()
                .caller(BENCH_CALLER)
                .kind(TxKind::Call(BENCH_TARGET))
                .gas_limit(21100)
                .build()
                .unwrap(),
        );
        assert!(result.is_ok());
    }
}
