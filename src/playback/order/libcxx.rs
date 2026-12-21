//! Match the 64-bit little-endian libc++ order used when mixing audio.
//! The short-name ABI differs for names of four through eight bytes.
use std::num::Wrapping as W;

type Word = W<u64>;
const K0: Word = W(0xc3a5_c85c_97cb_3127);
const K1: Word = W(0xb492_b66f_be98_f273);
const K2: Word = W(0x9ae1_6a3b_2f90_404f);
const K3: Word = W(0xc949_d7c7_509e_6557);

fn read(bytes: &[u8], offset: usize) -> Word {
    W(u64::from_le_bytes(
        bytes[offset..offset + 8].try_into().unwrap(),
    ))
}

fn rotate(x: Word, bits: u32) -> Word {
    W(x.0.rotate_right(bits))
}

fn fold(x: Word) -> Word {
    x ^ (x >> 47)
}

fn pair(left: Word, right: Word) -> Word {
    const M: Word = W(0x9ddf_ea08_eb38_2d69);
    let mid = fold((left ^ right) * M);
    fold((mid ^ right) * M) * M
}

pub(super) fn column(name: &[u8], wide: bool) -> u64 {
    let n = name.len();
    let len = W(n as u64);
    let head = |at| read(name, at);
    let tail = |back| read(name, n - back);
    let value = match n {
        0 => K2,
        1..=3 => {
            let start = u16::from_le_bytes([name[0], name[n / 2]]);
            let end = len + W(u64::from(name[n - 1]) * 4);
            fold((W(u64::from(start)) * K2) ^ (end * K3)) * K2
        }
        4..=8 => {
            let a = u32::from_le_bytes(*name.first_chunk().unwrap());
            let b = u32::from_le_bytes(*name.last_chunk().unwrap());
            let shifted = if wide {
                u64::from(a) << 3
            } else {
                u64::from(a << 3)
            };
            pair(len + W(shifted), W(u64::from(b)))
        }
        9..=16 => {
            let last = tail(8);
            pair(head(0), rotate(last + len, n as u32)) ^ last
        }
        17..=32 => {
            let a = head(0) * K1;
            let b = head(8);
            let c = tail(8) * K2;
            pair(
                rotate(a - b, 43) + rotate(c, 30) + tail(16) * K0,
                a + rotate(b ^ K3, 20) - c + len,
            )
        }
        33..=64 => {
            let half = |a: Word, b: Word, c: Word, d: Word| {
                let ab = a + b;
                let abc = ab + c;
                (
                    abc + d,
                    rotate(a + d, 52) + rotate(a, 37) + rotate(ab, 7) + rotate(abc, 31),
                )
            };
            let (left, first) = half(head(0) + (len + tail(16)) * K0, head(8), head(16), head(24));
            let (right, second) = half(head(16) + tail(32), tail(24), tail(16), head(24) + tail(8));
            let combined = fold((left + second) * K2 + (right + first) * K0);
            fold(combined * K0 + first) * K2
        }
        _ => long_name(name),
    };
    value.0
}

// Custom names can span several blocks. The last 64 bytes seed the
// accumulator and can overlap the last complete block of the prefix.
fn long_name(bytes: &[u8]) -> Word {
    fn block(chunk: &[u8], left: Word, right: Word) -> (Word, Word) {
        let start = left + read(chunk, 0);
        let last = read(chunk, 24);
        let middle = start + read(chunk, 8) + read(chunk, 16);
        (
            middle + last,
            start + rotate(right + start + last, 21) + rotate(middle, 44),
        )
    }

    let len = W(bytes.len() as u64);
    let tail = bytes.last_chunk::<64>().unwrap();
    let mut x = read(tail, 24);
    let mut y = read(tail, 48) + read(tail, 8);
    let mut z = pair(read(tail, 16) + len, read(tail, 40));
    let mut left = block(tail, len, z);
    let mut right = block(&tail[32..], y + K1, x);
    x = x * K1 + read(bytes, 0);
    for chunk in bytes[..bytes.len() - 1].as_chunks::<64>().0 {
        let next_z = (rotate(x + y + left.0 + read(chunk, 8), 37) * K1) ^ right.1;
        y = rotate(y + left.1 + read(chunk, 48), 42) * K1 + left.0 + read(chunk, 40);
        x = rotate(z + right.0, 33) * K1;
        z = next_z;
        left = block(chunk, left.1 * K1, z + right.0);
        right = block(&chunk[32..], x + right.1, y + read(chunk, 16));
    }
    pair(
        pair(left.0, right.0) + fold(y) * K1 + z,
        pair(left.1, right.1) + x,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn libcxx_columns_at_each_name_length_boundary() {
        let bytes: Vec<u8> = (0..129).map(|i| (32 + (23 * i + 5) % 95) as u8).collect();
        // Captured from the desktop STL with its default string ABI.
        for (len, value) in [
            (0, 0x9ae1_6a3b_2f90_404f),
            (1, 0x7afe_53b4_cbbd_0620),
            (3, 0xb021_bece_0f6e_af3c),
            (4, 0x6b3a_e724_6e22_e6d3),
            (8, 0x5dca_0fc3_5f6c_55fa),
            (9, 0x8a4d_064e_f99b_38dd),
            (16, 0xa596_1c97_f007_fab9),
            (17, 0x26b6_3bd5_3932_bf04),
            (32, 0x70eb_6516_b83d_f117),
            (33, 0x02d5_caee_e8be_14c7),
            (64, 0x0933_de0b_224f_aa87),
            (65, 0xa45f_22a9_ea97_3301),
            (128, 0x3cdb_22bb_e816_3fd1),
            (129, 0xeeba_c52f_8820_6ad2),
        ] {
            assert_eq!(column(&bytes[..len], false), value, "{len}");
        }
        assert_eq!(column(&bytes[..4], true), 0x9efd_4bb3_3f24_48f4);
        assert_eq!(column(&bytes[..8], true), 0x66e9_2a69_5837_7ac9);
    }
}
