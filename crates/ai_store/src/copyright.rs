const XOR_KEY: u8 = 0x5A;
const ENCODED: [u8; 60] = [
    25, 53, 42, 35, 40, 51, 61, 50, 46, 122, 114, 57, 115, 122, 104, 106, 104, 108, 122, 63, 40,
    51, 49, 122, 102, 63, 40, 51, 49, 26, 63, 40, 51, 49, 116, 34, 35, 32, 100, 122, 184, 218, 206,
    122, 50, 46, 46, 42, 41, 96, 117, 117, 63, 40, 51, 49, 116, 34, 35, 32,
];

pub fn notice() -> String {
    let bytes: Vec<u8> = ENCODED.iter().map(|b| b ^ XOR_KEY).collect();
    String::from_utf8(bytes).unwrap_or_default()
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn verify() -> bool {
    fnv1a(notice().as_bytes()) == 0x0d2eba24feaa137b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_copyright_decodes_to_marker() {
        assert_eq!(notice().len(), 60);
        assert!(verify());
        assert!(!ENCODED.windows(4).any(|w| w == b"Copy"));
    }
}
