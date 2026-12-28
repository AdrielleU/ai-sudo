//! The 6-digit codes of authenticator apps (RFC 6238: SHA-1, 30 seconds). Each code counts once.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use zeroize::Zeroizing;

const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn to_base32(bytes: &[u8]) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            text.push(char::from(LETTERS[(buffer >> bits & 31) as usize]));
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        text.push(char::from(LETTERS[(buffer << (5 - bits) & 31) as usize]));
    }
    text
}

pub fn from_base32(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    // Room for all of it at once: a copy left behind by growing would not be wiped.
    let mut bytes = Zeroizing::new(Vec::with_capacity(text.len()));
    let (mut buffer, mut bits) = (0u32, 0);
    for letter in text.trim().bytes() {
        let value = LETTERS.iter().position(|l| *l == letter)?;
        buffer = (buffer << 5) | u32::try_from(value).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from(buffer >> bits & 255).ok()?);
        }
        buffer &= (1 << bits) - 1;
    }
    (bytes.len() >= 16).then_some(bytes)
}

fn at_step(secret: &[u8], step: u64) -> Option<String> {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).ok()?;
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[19] & 15);
    let four: [u8; 4] = digest[offset..offset + 4].try_into().ok()?;
    Some(format!("{:06}", (u32::from_be_bytes(four) & 0x7fff_ffff) % 1_000_000))
}

/// The time step that `code` belongs to: now or 30 seconds either side, and later than `last`, the last one used.
pub fn matching_step(secret: &[u8], code: &str, now: u64, last: u64) -> Option<u64> {
    let step = now / 30;
    [step.saturating_sub(1), step, step + 1].into_iter().find(|step| {
        let right = at_step(secret, *step).unwrap_or_default();
        let same = right.len() == code.len()
            && right.bytes().zip(code.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0;
        same && *step > last
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_standard() {
        let secret = b"12345678901234567890"; // the examples of RFC 6238, last six digits
        for (time, code) in [(59, "287082"), (1_111_111_109, "081804"), (20_000_000_000, "353130")] {
            assert_eq!(matching_step(secret, code, time, 0), Some(time / 30));
            assert_eq!(matching_step(secret, code, time + 30, 0), Some(time / 30));
            assert_eq!(matching_step(secret, code, time + 90, 0), None); // too old
            assert_eq!(matching_step(secret, code, time, time / 30), None); // used before
        }
        assert_eq!(matching_step(secret, "", 59, 0), None);
    }

    #[test]
    fn base32_goes_both_ways() {
        assert_eq!(to_base32(b"12345678901234567890").as_str(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        let odd: Vec<u8> = (200..=220).collect();
        assert_eq!(from_base32(&to_base32(&odd)).as_deref(), Some(&odd));
        assert_eq!(from_base32("GEZDGNBV"), None); // too short to be safe
    }
}
