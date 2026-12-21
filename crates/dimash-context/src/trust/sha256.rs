//! Нативная реализация криптографического хэша SHA-256 по стандарту FIPS 180-4.
//!
//! Реализована без внешних крейтов, чтобы `dimash-context` оставался полностью
//! автономным и аудируемым для fail-safe проверки целостности локальных конфигов.

/// Размер дайджеста SHA-256 в байтах (256 бит).
pub const SHA256_DIGEST_LEN: usize = 32;

/// Начальные значения состояния `H0..H7` по FIPS 180-4 (§5.3.3).
const INITIAL_STATE: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// Раундовые константы `K[0..64]` по FIPS 180-4 (§4.2.2).
const ROUND_CONSTANTS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Таблица шестнадцатеричных символов в нижнем регистре.
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Вычисляет 32-байтовый дайджест SHA-256 для произвольного среза байт.
pub fn sha256_bytes(data: &[u8]) -> [u8; SHA256_DIGEST_LEN] {
    let mut state = INITIAL_STATE;
    let padded = pad_message(data);
    for chunk in padded.chunks_exact(64) {
        compress_chunk(&mut state, chunk);
    }
    state_to_bytes(&state)
}

/// Вычисляет SHA-256 и кодирует результат в 64-символьную hex-строку в нижнем регистре.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = sha256_bytes(data);
    encode_hex(&digest)
}

/// Проверяет, является ли строка корректным 64-символьным шестнадцатеричным SHA-256.
pub fn is_valid_sha256_hex(raw: &str) -> bool {
    raw.len() == SHA256_DIGEST_LEN * 2 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Кодирует срез байт в строку шестнадцатеричных цифр в нижнем регистре.
pub fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        let hi = HEX_DIGITS[(b >> 4) as usize] as char;
        let lo = HEX_DIGITS[(b & 0x0f) as usize] as char;
        out.push(hi);
        out.push(lo);
    }
    out
}

/// Дополняет сообщение по правилам FIPS 180-4 §5.1.1 до длины, кратной 64 байтам.
fn pad_message(data: &[u8]) -> Vec<u8> {
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len().saturating_add(72));
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    padded
}

/// Строит расширенное расписание сообщений `W[0..64]` из 64-байтового блока.
fn build_schedule(chunk: &[u8]) -> [u32; 64] {
    let mut w = [0u32; 64];
    for (i, word_bytes) in chunk.chunks_exact(4).enumerate().take(16) {
        w[i] = u32::from_be_bytes([word_bytes[0], word_bytes[1], word_bytes[2], word_bytes[3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    w
}

/// Выполняет один шаг функции сжатия SHA-256 над рабочими регистрами `a..h`.
fn compress_round(v: &mut [u32; 8], k: u32, w: u32) {
    let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
    let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
    let temp1 = v[7]
        .wrapping_add(s1)
        .wrapping_add(ch)
        .wrapping_add(k)
        .wrapping_add(w);
    let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
    let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
    let temp2 = s0.wrapping_add(maj);

    v[7] = v[6];
    v[6] = v[5];
    v[5] = v[4];
    v[4] = v[3].wrapping_add(temp1);
    v[3] = v[2];
    v[2] = v[1];
    v[1] = v[0];
    v[0] = temp1.wrapping_add(temp2);
}

/// Сжимает один 64-байтовый блок сообщения в состояние хэша `state`.
fn compress_chunk(state: &mut [u32; 8], chunk: &[u8]) {
    let schedule = build_schedule(chunk);
    let mut vars = *state;
    for i in 0..64 {
        compress_round(&mut vars, ROUND_CONSTANTS[i], schedule[i]);
    }
    for (slot, val) in state.iter_mut().zip(vars.iter()) {
        *slot = slot.wrapping_add(*val);
    }
}

/// Сериализует восемь 32-битных слов состояния в 32 байта big-endian.
fn state_to_bytes(state: &[u32; 8]) -> [u8; SHA256_DIGEST_LEN] {
    let mut out = [0u8; SHA256_DIGEST_LEN];
    for (word, slot) in state.iter().zip(out.chunks_exact_mut(4)) {
        slot.copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn detects_single_byte_change() {
        let h1 = sha256_hex(b"return { prod = false }");
        let h2 = sha256_hex(b"return { prod = true  }");
        assert_ne!(h1, h2);
        assert!(is_valid_sha256_hex(&h1));
        assert!(!is_valid_sha256_hex("not-a-hash"));
    }
}
