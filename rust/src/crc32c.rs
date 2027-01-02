/// `TABLES[k][b]`: the byte `b` with `k` zero bytes behind it (slicing by 8).
static TABLES: [[u32; 256]; 8] = {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0x82F6_3B78 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut k = 1;
    while k < 8 {
        let mut i = 0;
        while i < 256 {
            t[k][i] = t[0][(t[k - 1][i] & 0xff) as usize] ^ (t[k - 1][i] >> 8);
            i += 1;
        }
        k += 1;
    }
    t
};

/// CRC-32C (Castagnoli), as the C++ `crc32c` with seed 0.
pub fn crc32c(data: &[u8]) -> u32 {
    crc32c_from(0, data)
}

pub fn crc32c_from(seed: u32, data: &[u8]) -> u32 {
    let (eights, rest) = data.as_chunks::<8>();
    let c = eights.iter().fold(!seed, |c, b| {
        let x = u64::from_le_bytes(*b) ^ u64::from(c);
        (0..8).fold(0, |c, k| c ^ TABLES[7 - k][(x >> (8 * k)) as usize & 0xff])
    });
    !rest.iter().fold(c, |c, &b| TABLES[0][((c ^ b as u32) & 0xff) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_vectors() {
        // RFC 3720 appendix B.4 and the common check value.
        assert_eq!(super::crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(super::crc32c(&[0u8; 32]), 0x8A91_36AA);
        assert_eq!(super::crc32c(&[0xffu8; 32]), 0x62A8_AB43);
    }

    #[test]
    fn eight_bytes_at_a_time_as_one_at_a_time() {
        let mut rng = crate::rng::Rng(1);
        let data: Vec<u8> = (0..300).map(|_| rng.next() as u8).collect();
        for from in 0..9 {
            for to in from..data.len() {
                let b = &data[from..to];
                let one = b.iter().fold(7, |c, x| super::crc32c_from(c, &[*x]));
                assert_eq!(super::crc32c_from(7, b), one, "{from}..{to}");
            }
        }
    }
}
