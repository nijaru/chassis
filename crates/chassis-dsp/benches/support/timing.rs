pub const FRAMES: usize = 65_536;
pub const BLOCKS: [usize; 4] = [32, 128, 512, 2048];
pub const ROUNDS: usize = 9;

pub fn percentiles(ns: &mut [u128]) -> [u128; 3] {
    ns.sort_unstable();
    [50, 99, 100].map(|p| ns[(ns.len() * p).div_ceil(100) - 1])
}
