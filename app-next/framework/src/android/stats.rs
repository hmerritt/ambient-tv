//! Optional benchmark capture. Samples are buffered and emitted only after
//! suspension so logcat writes do not perturb the measured draw loop.
use super::log;
use std::fmt::Write;

fn micros(clock: libc::clockid_t) -> u64 {
    unsafe {
        let mut t = std::mem::zeroed();
        libc::clock_gettime(clock, &mut t);
        t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
    }
}
pub struct Stats {
    samples: Vec<[u64; 4]>,
    process: u64,
}
impl Stats {
    pub fn new() -> Self {
        Self {
            samples: Vec::with_capacity(1536),
            process: micros(libc::CLOCK_PROCESS_CPUTIME_ID),
        }
    }
    pub fn begin(&self) -> (u64, u64) {
        (
            micros(libc::CLOCK_MONOTONIC),
            micros(libc::CLOCK_THREAD_CPUTIME_ID),
        )
    }
    pub fn end(&mut self, now: u64, (start, cpu): (u64, u64)) {
        if self.samples.len() < self.samples.capacity() {
            self.samples.push([
                now,
                micros(libc::CLOCK_MONOTONIC) - start,
                micros(libc::CLOCK_THREAD_CPUTIME_ID) - cpu,
                micros(libc::CLOCK_PROCESS_CPUTIME_ID) - self.process,
            ]);
        }
    }
    pub fn flush(&mut self) {
        if self.samples.is_empty() {
            return;
        }
        let elapsed = micros(libc::CLOCK_PROCESS_CPUTIME_ID) - self.process;
        let mut line = String::with_capacity(3000);
        for chunk in self.samples.chunks(60) {
            line.clear();
            line.push_str("FrameSamples");
            for [ms, wall, cpu, process] in chunk {
                let _ = write!(line, " {ms},{wall},{cpu},{process}");
            }
            log(&line);
        }
        log(&format!(
            "FrameTotal {} cpu_us={elapsed}",
            self.samples.len()
        ));
        self.samples.clear();
        self.process = micros(libc::CLOCK_PROCESS_CPUTIME_ID);
    }
}
