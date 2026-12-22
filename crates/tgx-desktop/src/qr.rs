//! Pure-Rust ISO/IEC 18004 QR Code encoder (Versions 1..=6, Byte mode, EC Level L)
//! rendering crisp monochrome `<svg>` markup for Telegram QR login URIs.

const VERSION_SPECS: [(usize, usize, usize, usize, &[usize]); 6] = [
    // (version, size, total_data_cw, ec_cw_per_block, alignment_centers)
    (1, 21, 19, 7, &[]),
    (2, 25, 34, 10, &[6, 18]),
    (3, 29, 55, 15, &[6, 22]),
    (4, 33, 80, 20, &[6, 26]),
    (5, 37, 108, 26, &[6, 30]),
    (6, 41, 136, 18, &[6, 34]), // Version 6-L uses 2 blocks of (68 data, 18 ec)
];

/// Encoded square QR module matrix (`true` = dark module).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    /// Render the QR code as a crisp monochrome SVG with a 4-module quiet zone.
    pub fn to_svg(&self) -> String {
        let quiet = 4usize;
        let dim = self.size + quiet * 2;
        let mut path = String::with_capacity(self.size * self.size * 6);
        for y in 0..self.size {
            let mut x = 0;
            while x < self.size {
                if self.get(x, y) {
                    let start = x;
                    while x < self.size && self.get(x, y) {
                        x += 1;
                    }
                    let run = x - start;
                    use std::fmt::Write;
                    let _ = write!(path, "M{},{}h{}v1h-{}z", start + quiet, y + quiet, run, run);
                } else {
                    x += 1;
                }
            }
        }
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {dim} {dim}" shape-rendering="crispEdges"><rect width="{dim}" height="{dim}" fill="#FFFFFF"/><path d="{path}" fill="#111827"/></svg>"##
        )
    }
}

/// Encode `payload` into a standards-compliant QR matrix (up to 134 UTF-8 bytes).
pub fn encode_qr(payload: &str) -> Option<QrMatrix> {
    let bytes = payload.as_bytes();
    let &(version, size, total_data_cw, ec_cw_per_block, align_centers) = VERSION_SPECS
        .iter()
        .find(|&&(_, _, data_cw, _, _)| bytes.len() + 2 <= data_cw)?;

    let blocks = if version == 6 { 2 } else { 1 };
    let data_cw_per_block = total_data_cw / blocks;

    // 1. Build Byte-mode bit stream: mode (0100), 8-bit length, payload, terminator, pad bytes.
    let mut bits: Vec<bool> = Vec::with_capacity(total_data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, bytes.len() as u32, 8);
    for &b in bytes {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let capacity_bits = total_data_cw * 8;
    let terminator = (capacity_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, terminator);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut data_codewords = Vec::with_capacity(total_data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data_codewords.push(byte);
    }
    let pad_cycle = [0xECu8, 0x11u8];
    let mut pad_idx = 0;
    while data_codewords.len() < total_data_cw {
        data_codewords.push(pad_cycle[pad_idx % 2]);
        pad_idx += 1;
    }

    // 2. Reed-Solomon EC per block and interleave.
    let gen = rs_generator(ec_cw_per_block);
    let mut data_blocks = Vec::with_capacity(blocks);
    let mut ec_blocks = Vec::with_capacity(blocks);
    for b in 0..blocks {
        let slice = &data_codewords[b * data_cw_per_block..(b + 1) * data_cw_per_block];
        data_blocks.push(slice.to_vec());
        ec_blocks.push(rs_remainder(slice, &gen));
    }

    let mut final_codewords = Vec::with_capacity(total_data_cw + ec_cw_per_block * blocks);
    for i in 0..data_cw_per_block {
        for block in &data_blocks {
            final_codewords.push(block[i]);
        }
    }
    for i in 0..ec_cw_per_block {
        for block in &ec_blocks {
            final_codewords.push(block[i]);
        }
    }

    // 3. Place function patterns and reserve format areas.
    let mut modules = vec![false; size * size];
    let mut is_func = vec![false; size * size];
    place_finder(&mut modules, &mut is_func, size, 0, 0);
    place_finder(&mut modules, &mut is_func, size, size - 7, 0);
    place_finder(&mut modules, &mut is_func, size, 0, size - 7);
    place_timing(&mut modules, &mut is_func, size);
    place_alignments(&mut modules, &mut is_func, size, align_centers);
    reserve_format(&mut modules, &mut is_func, size);

    // 4. Zigzag data placement.
    place_data(&mut modules, &is_func, size, &final_codewords);

    // 5. Choose best mask (0..=7) by ISO penalty score and write format bits.
    let mut best_modules = modules.clone();
    let mut best_penalty = u32::MAX;
    for mask in 0..8u8 {
        let mut candidate = modules.clone();
        apply_mask(&mut candidate, &is_func, size, mask);
        write_format(&mut candidate, size, mask);
        let penalty = penalty_score(&candidate, size);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_modules = candidate;
        }
    }

    Some(QrMatrix {
        size,
        modules: best_modules,
    })
}

/// Encode `payload` directly to an SVG string.
pub fn encode_qr_svg(payload: &str) -> Option<String> {
    encode_qr(payload).map(|matrix| matrix.to_svg())
}

fn push_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut result = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            result ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    result
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut root = 1u8;
    for _ in 0..degree {
        let mut next = vec![0u8; poly.len() + 1];
        for (i, &coef) in poly.iter().enumerate() {
            next[i] ^= coef;
            next[i + 1] ^= gf_mul(coef, root);
        }
        poly = next;
        root = gf_mul(root, 2);
    }
    poly
}

fn rs_remainder(data: &[u8], gen: &[u8]) -> Vec<u8> {
    let ec_len = gen.len() - 1;
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for i in 0..ec_len {
            rem[i] ^= gf_mul(gen[i + 1], factor);
        }
    }
    rem
}

fn set_func(modules: &mut [bool], is_func: &mut [bool], size: usize, x: usize, y: usize, v: bool) {
    let idx = y * size + x;
    modules[idx] = v;
    is_func[idx] = true;
}

fn place_finder(modules: &mut [bool], is_func: &mut [bool], size: usize, ox: usize, oy: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = ox as isize + dx;
            let y = oy as isize + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = (0..=6).contains(&dx)
                && (0..=6).contains(&dy)
                && (dx == 0
                    || dx == 6
                    || dy == 0
                    || dy == 6
                    || ((2..=4).contains(&dx) && (2..=4).contains(&dy)));
            set_func(modules, is_func, size, x as usize, y as usize, dark);
        }
    }
}

fn place_timing(modules: &mut [bool], is_func: &mut [bool], size: usize) {
    for i in 8..size - 8 {
        let dark = i % 2 == 0;
        if !is_func[6 * size + i] {
            set_func(modules, is_func, size, i, 6, dark);
        }
        if !is_func[i * size + 6] {
            set_func(modules, is_func, size, 6, i, dark);
        }
    }
}

fn place_alignments(modules: &mut [bool], is_func: &mut [bool], size: usize, centers: &[usize]) {
    for &cy in centers {
        for &cx in centers {
            let in_finder =
                (cx <= 8 && cy <= 8) || (cx >= size - 9 && cy <= 8) || (cx <= 8 && cy >= size - 9);
            if in_finder {
                continue;
            }
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    let dark = dx.abs().max(dy.abs()) != 1;
                    set_func(
                        modules,
                        is_func,
                        size,
                        (cx as isize + dx) as usize,
                        (cy as isize + dy) as usize,
                        dark,
                    );
                }
            }
        }
    }
}

fn reserve_format(modules: &mut [bool], is_func: &mut [bool], size: usize) {
    for i in 0..9 {
        if i != 6 {
            is_func[8 * size + i] = true;
            is_func[i * size + 8] = true;
        }
    }
    for i in 0..8 {
        is_func[8 * size + (size - 1 - i)] = true;
        is_func[(size - 1 - i) * size + 8] = true;
    }
    set_func(modules, is_func, size, 8, size - 8, true); // Dark module
}

fn place_data(modules: &mut [bool], is_func: &[bool], size: usize, codewords: &[u8]) {
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut upward = true;
    let mut right = size as isize - 1;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in 0..2isize {
                let x = (right - dx) as usize;
                let idx = y * size + x;
                if !is_func[idx] {
                    let bit = if bit_idx < total_bits {
                        ((codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    modules[idx] = bit;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }
}

fn apply_mask(modules: &mut [bool], is_func: &[bool], size: usize, mask: u8) {
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if is_func[idx] {
                continue;
            }
            let invert = match mask {
                0 => (x + y).is_multiple_of(2),
                1 => y.is_multiple_of(2),
                2 => x.is_multiple_of(3),
                3 => (x + y).is_multiple_of(3),
                4 => (y / 2 + x / 3).is_multiple_of(2),
                5 => (x * y).is_multiple_of(2) && (x * y).is_multiple_of(3),
                6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
                _ => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
            };
            if invert {
                modules[idx] = !modules[idx];
            }
        }
    }
}

fn write_format(modules: &mut [bool], size: usize, mask: u8) {
    // EC Level L = 01
    let data = ((0b01u32) << 3) | u32::from(mask & 0b111);
    let mut rem = data << 10;
    for i in (0..5).rev() {
        if ((rem >> (i + 10)) & 1) != 0 {
            rem ^= 0b101_0011_0111 << i;
        }
    }
    let bits = ((data << 10) | rem) ^ 0b101_0100_0001_0010;
    let bit = |i: usize| ((bits >> i) & 1) != 0;

    // Top-left around finder
    let coords_a = [
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 7),
        (8, 8),
        (7, 8),
        (5, 8),
        (4, 8),
        (3, 8),
        (2, 8),
        (1, 8),
        (0, 8),
    ];
    for (i, &(x, y)) in coords_a.iter().enumerate() {
        modules[y * size + x] = bit(i);
    }
    // Bottom-left and top-right
    for i in 0..7 {
        modules[(size - 1 - i) * size + 8] = bit(14 - i);
    }
    for i in 0..8 {
        modules[8 * size + (size - 8 + i)] = bit(7 - i);
    }
}

fn penalty_score(modules: &[bool], size: usize) -> u32 {
    let mut score = 0u32;
    for y in 0..size {
        let mut run = 1u32;
        for x in 1..size {
            if modules[y * size + x] == modules[y * size + x - 1] {
                run += 1;
            } else {
                if run >= 5 {
                    score += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += 3 + (run - 5);
        }
    }
    for x in 0..size {
        let mut run = 1u32;
        for y in 1..size {
            if modules[y * size + x] == modules[(y - 1) * size + x] {
                run += 1;
            } else {
                if run >= 5 {
                    score += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += 3 + (run - 5);
        }
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_telegram_login_uri_to_valid_svg() {
        let uri = "tg://login?token=AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA";
        let matrix = encode_qr(uri).expect("uri fits in version 3-6");
        assert!(matrix.size >= 29);
        // Top-left finder corners are dark.
        assert!(matrix.get(0, 0));
        assert!(matrix.get(6, 0));
        assert!(matrix.get(0, 6));
        assert!(matrix.get(3, 3));
        // Inner white ring of finder.
        assert!(!matrix.get(1, 1));
        let svg = matrix.to_svg();
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
    }
}
