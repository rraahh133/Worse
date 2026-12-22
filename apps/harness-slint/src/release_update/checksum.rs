//! Every release file has a `<file>.sha256` next to it (`.github/workflows/release.yml`). A download that is cut
//! short, altered on the way or mixed up with another build is not installed. It does not protect against somebody
//! who can publish releases in the repository.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

/// `url`, checked; `None` when the release has no such file.
pub(super) async fn fetch(client: &reqwest::Client, url: &str) -> Result<Option<Vec<u8>>, String> {
    // 先取校验和：缺少时不用白白下载上百 MB。
    let Some(sum) = super::fetch(client, &format!("{url}.sha256")).await? else {
        return Err(format!("{url} has no checksum yet; not installed"));
    };
    let Some(bytes) = super::fetch(client, url).await? else {
        return Ok(None);
    };
    if matches(&bytes, &sum) {
        Ok(Some(bytes))
    } else {
        Err(format!("{url} does not match its checksum; not installed"))
    }
}

/// `sum` is a line of `sha256sum`: the digest in hex, then the file name.
fn matches(bytes: &[u8], sum: &[u8]) -> bool {
    let expected = String::from_utf8_lossy(sum);
    let actual = Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
    expected
        .split_whitespace()
        .next()
        .is_some_and(|expected| expected.eq_ignore_ascii_case(&actual))
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn only_the_published_file_passes() {
        let sum = b"BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  a.zip\n";
        assert!(matches(b"abc", sum));
        assert!(!matches(b"abd", sum));
        assert!(!matches(b"abc", b""));
        assert!(!matches(b"abc", b"<html>not found</html>"));
    }
}
