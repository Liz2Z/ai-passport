//! IMA ADPCM codec and BLE frame format for the microphone link.
//!
//! Each 20 ms block (`RATE`/50 = [`FRAMES`] samples) is encoded independently
//! so any dropped frame only affects its own 20 ms window. Wire format of one
//! notification payload (little endian, 166 bytes total):
//!
//! ```text
//! [0..2)   seq      u16  wrapping sequence number
//! [2..4)   predict  i16  first sample, transmitted losslessly
//! [4]      index    u8   initial step index, always 0
//! [5]      reserved u8   0
//! [6..166) nibbles  320 x 4-bit codes; code j decodes sample j+1,
//!                   the final nibble is padding
//! ```
#![forbid(unsafe_code)]
use crate::FRAMES;

/// IMA step size table.
const STEP_TABLE: [i16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
/// IMA step index adjustment: indexed by the 4-bit code, the sign bit
/// does not change the step delta.
const INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// Encoded samples per block (20 ms).
pub const SAMPLES: usize = FRAMES;
/// Bytes of one encoded block (4 byte header + 2 samples per byte).
pub const BLOCK_BYTES: usize = 4 + SAMPLES / 2;
/// Bytes of one notification payload (block + sequence number).
pub const FRAME_BYTES: usize = 2 + BLOCK_BYTES;

/// One encoded 20 ms block.
pub type Block = [u8; BLOCK_BYTES];
/// One notification payload.
pub type Frame = [u8; FRAME_BYTES];

struct Coder {
    predictor: i32,
    index: usize,
}
impl Coder {
    fn new(predictor: i16) -> Self {
        Self {
            predictor: i32::from(predictor),
            index: 0,
        }
    }
    fn encode(&mut self, sample: i16) -> u8 {
        let step = i32::from(STEP_TABLE[self.index]);
        let diff = i32::from(sample) - self.predictor;
        let mut code = 0u8;
        let mut mag = diff;
        if mag < 0 {
            code = 8;
            mag = -mag;
        }
        let mut adjust = step >> 3;
        if mag >= step {
            code |= 4;
            mag -= step;
            adjust += step;
        }
        if mag >= step >> 1 {
            code |= 2;
            mag -= step >> 1;
            adjust += step >> 1;
        }
        if mag >= step >> 2 {
            code |= 1;
            adjust += step >> 2;
        }
        self.predictor = clamp(self.predictor + if code & 8 != 0 { -adjust } else { adjust });
        self.step(code);
        code
    }
    fn decode(&mut self, code: u8) -> i16 {
        let step = i32::from(STEP_TABLE[self.index]);
        let mut adjust = step >> 3;
        if code & 4 != 0 {
            adjust += step;
        }
        if code & 2 != 0 {
            adjust += step >> 1;
        }
        if code & 1 != 0 {
            adjust += step >> 2;
        }
        self.predictor = clamp(self.predictor + if code & 8 != 0 { -adjust } else { adjust });
        self.step(code);
        self.predictor as i16
    }
    fn step(&mut self, code: u8) {
        self.index = (self.index as i16 + i16::from(INDEX_TABLE[code as usize]))
            .clamp(0, STEP_TABLE.len() as i16 - 1) as usize;
    }
}

fn clamp(v: i32) -> i32 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX))
}

/// Encode one block. The first sample is carried losslessly in the header.
pub fn encode_block(pcm: &[i16; SAMPLES], out: &mut Block) {
    out[0..2].copy_from_slice(&pcm[0].to_le_bytes());
    out[2] = 0;
    out[3] = 0;
    let mut coder = Coder::new(pcm[0]);
    for (j, slot) in out[4..].iter_mut().enumerate() {
        let low = coder.encode(pcm[1 + 2 * j]);
        let high = match pcm.get(2 + 2 * j) {
            Some(&s) => coder.encode(s),
            None => 0,
        };
        *slot = low | high << 4;
    }
}

/// Decode one block (host tools and the simulator mirror the Mac receiver).
pub fn decode_block(block: &Block, pcm: &mut [i16; SAMPLES]) {
    let first = i16::from_le_bytes([block[0], block[1]]);
    let mut coder = Coder::new(first);
    pcm[0] = first;
    for (j, &slot) in block[4..].iter().enumerate() {
        if let Some(out) = pcm.get_mut(1 + 2 * j) {
            *out = coder.decode(slot & 0x0f);
        }
        if let Some(out) = pcm.get_mut(2 + 2 * j) {
            *out = coder.decode(slot >> 4);
        }
    }
}

/// Wrap a block into a notification payload.
pub fn frame(seq: u16, block: &Block, out: &mut Frame) {
    out[0..2].copy_from_slice(&seq.to_le_bytes());
    out[2..].copy_from_slice(block);
}

/// Sequence number of a payload.
pub fn frame_seq(frame: &Frame) -> u16 {
    u16::from_le_bytes([frame[0], frame[1]])
}
