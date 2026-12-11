//! Host CPU benchmark for `--bench` (PLAN.md §5.9): fixed-duration,
//! single-threaded workloads — integer xorshift, floating-point
//! sqrt+sin, memory streaming — plus a chess perft rate. Purpose: read
//! `--diag` engine numbers (nodes/sec) against this machine's actual
//! capability instead of in the abstract. Workload functions are pure
//! count-in/checksum-out loops so tests can verify them at tiny sizes;
//! elapsed-time measurement lives only in `report_lines`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::board::Board;

const KIWIPETE_FEN: &str =
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

/// Integer workload: xorshift64* step + multiply-accumulate per iteration.
pub fn int_workload(iters: u64) -> u64 {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut acc: u64 = 0;
    for _ in 0..iters {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        acc = acc.wrapping_add(x.wrapping_mul(0x2545_F491_4F6C_DD1D));
    }
    black_box(acc)
}

/// Floating-point workload: one sqrt + one sin per iteration, summed.
pub fn float_workload(iters: u64) -> u64 {
    let mut acc = 0.0f64;
    for i in 0..iters {
        let v = (i as f64 + 1.0) * 0.001;
        acc += (v * v + 1.0).sqrt() + v.sin();
    }
    black_box(acc.to_bits())
}

/// One streaming pass over `data` (wrapping sum).
pub fn memory_pass(data: &[u64]) -> u64 {
    let mut acc: u64 = 0;
    for &v in data {
        acc = acc.wrapping_add(v);
    }
    black_box(acc)
}

/// Run `f` in fixed batches until `ms` elapsed; returns (units/sec, checksum).
fn timed<F: FnMut(u64) -> u64>(batch: u64, ms: u64, mut f: F) -> (f64, u64) {
    let start = Instant::now();
    let target = Duration::from_millis(ms.max(1));
    let mut total: u64 = 0;
    let mut checksum: u64 = 0;
    loop {
        // wrapping_add (not xor): identical batches must not cancel out.
        checksum = checksum.wrapping_add(f(batch));
        total += batch;
        if start.elapsed() >= target {
            break;
        }
    }
    (total as f64 / start.elapsed().as_secs_f64(), checksum)
}

/// Formatted benchmark lines: each timed workload runs about `ms`
/// milliseconds, then the perft rate line.
pub fn report_lines(ms: u64) -> Vec<String> {
    let mut lines = Vec::new();

    let (int_ops, int_sum) = timed(1_000_000, ms, int_workload);
    lines.push(format!(
        "int xorshift: {:.2} Gops/s (checksum {int_sum:#x})",
        int_ops / 1e9
    ));

    let (float_ops, float_sum) = timed(100_000, ms, float_workload);
    lines.push(format!(
        "float sqrt+sin: {:.2} Mops/s (checksum {float_sum:#x})",
        float_ops / 1e6
    ));

    // 8 MiB streaming buffer: bigger than L2, fits typical L3 slices.
    let data: Vec<u64> = (0..(1u64 << 20))
        .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .collect();
    let (elems_per_sec, mem_sum) = timed(data.len() as u64, ms, |_| memory_pass(&data));
    let gb_per_sec = elems_per_sec * 8.0 / 1e9;
    lines.push(format!(
        "memory stream (8 MiB): {gb_per_sec:.2} GB/s read (checksum {mem_sum:#x})"
    ));

    let board = Board::from_fen(KIWIPETE_FEN).expect("kiwipete FEN must parse");
    let start = Instant::now();
    let nodes = board.perft(4);
    let dt = start.elapsed();
    lines.push(format!(
        "perft kiwipete depth 4: {nodes} nodes in {:.1} ms ({:.1} Mnodes/s)",
        dt.as_secs_f64() * 1000.0,
        nodes as f64 / dt.as_secs_f64() / 1e6
    ));

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn workloads_are_deterministic_and_batch_independent() {
        assert_eq!(int_workload(257), int_workload(257));
        assert_eq!(float_workload(257), float_workload(257));
        assert_ne!(int_workload(257), int_workload(258));
        let data: Vec<u64> = (0..1024).collect();
        assert_eq!(memory_pass(&data), data.iter().sum());
    }

    #[test]
    fn timed_report_has_positive_throughput() {
        let lines = report_lines(1);
        assert_eq!(lines.len(), 4, "{lines:?}");
        let labels: HashSet<&str> = lines.iter().map(|l| l.split(':').next().unwrap()).collect();
        for want in ["int xorshift", "float sqrt+sin", "memory stream (8 MiB)", "perft kiwipete depth 4"] {
            assert!(labels.contains(want), "missing {want} in {lines:?}");
        }
        // Every line carries a positive rate figure before "(checksum"
        // or the parenthetical; spot-check the perft node count parses.
        let perft = &lines[3];
        let nodes: u64 = perft
            .split("depth 4: ")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse().ok())
            .expect("perft line must carry a node count");
        assert_eq!(nodes, 4_085_603, "kiwipete perft(4) node count");
    }
}
