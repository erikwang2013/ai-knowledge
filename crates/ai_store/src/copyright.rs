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
