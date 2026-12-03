//! Test-only inputs and oracle shared by the CLAP and VST3 qualification fixtures.

pub const INITIAL_COORDINATE: f64 = 0.25;
pub const INITIAL_GAIN: f64 = 0.0625;
pub const RAMP_END: usize = 7;
pub const PARTITIONS: [&[usize]; 2] = [&[8, 8], &[3, 4, 4, 5]];

pub fn dry_stereo() -> [[f64; 16]; 2] {
    let left = std::array::from_fn(|i| f64::from(u32::try_from(i).unwrap() + 1) / 16.0);
    [left, left.map(|sample| -0.5 * sample)]
}

pub fn coordinate(frame: usize) -> f64 {
    // Ramp from 4/16 at sample -1 to 12/16 at sample 7, then hold.
    INITIAL_COORDINATE + f64::from(u32::try_from(frame.min(RAMP_END)).unwrap() + 1) / 16.0
}

pub fn gain(frame: usize) -> f64 {
    // Independent plain-gain oracle for the fixture's square-law mapping.
    const NUMERATORS: [u8; 8] = [25, 36, 49, 64, 81, 100, 121, 144];
    f64::from(NUMERATORS[frame.min(RAMP_END)]) / 256.0
}
