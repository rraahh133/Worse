//! Randomness for tokens, codes and file names.

/// Fills `buf` from the operating system.
///
/// # Panics
/// When the operating system has no randomness. A predictable token would let anybody in, so there is no fallback.
pub(crate) fn fill(buf: &mut [u8]) {
    // 安全修复：以前失败时会用时间做种子，或者干脆留着全 0，得到的令牌可以被猜到。
    if let Err(error) = getrandom::fill(buf) {
        panic!("the operating system gives no secure random numbers: {error}");
    }
}

pub(crate) fn bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0_u8; N];
    fill(&mut buf);
    buf
}

/// `N` random bytes as lower-case hex.
pub(crate) fn hex<const N: usize>() -> String {
    use std::fmt::Write as _;
    bytes::<N>()
        .iter()
        .fold(String::with_capacity(N * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn values_have_the_asked_length_and_differ() {
        let (a, b) = (super::hex::<32>(), super::hex::<32>());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    }
}
