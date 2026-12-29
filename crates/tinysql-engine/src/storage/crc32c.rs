//! CRC32C (Castagnoli): reflected polynomial 0x82F63B78, init and final XOR 0xFFFFFFFF.

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// Checksum of the concatenation of `parts`.
pub fn crc32c(parts: &[&[u8]]) -> u32 {
    let mut c = u32::MAX;
    for b in parts.iter().copied().flatten() {
        c = (c >> 8) ^ TABLE[usize::from((c as u8) ^ b)];
    }
    !c
}
