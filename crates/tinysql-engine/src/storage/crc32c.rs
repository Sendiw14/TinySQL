//! CRC32C (Castagnoli): reflected polynomial 0x82F63B78, init and final XOR 0xFFFFFFFF.
//!
//! Slicing-by-8: `TABLES[n][b]` is the effect of byte `b` followed by `n` zero bytes.

const TABLES: [[u32; 256]; 8] = {
    let mut tables = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            bit += 1;
        }
        tables[0][i] = c;
        i += 1;
    }
    let mut n = 1;
    while n < 8 {
        let mut i = 0;
        while i < 256 {
            let c = tables[n - 1][i];
            tables[n][i] = (c >> 8) ^ tables[0][(c & 0xFF) as usize];
            i += 1;
        }
        n += 1;
    }
    tables
};

/// Checksum of the concatenation of `parts`.
pub fn crc32c(parts: &[&[u8]]) -> u32 {
    let mut c = u32::MAX;
    for part in parts {
        let (words, rest) = part.as_chunks::<8>();
        for word in words {
            let x = (u64::from_le_bytes(*word) ^ u64::from(c)).to_le_bytes();
            let effects = x.iter().zip(TABLES.iter().rev()).map(|(b, table)| table[usize::from(*b)]);
            c = effects.fold(0, |c, effect| c ^ effect);
        }
        for b in rest {
            c = (c >> 8) ^ TABLES[0][usize::from((c as u8) ^ b)];
        }
    }
    !c
}
