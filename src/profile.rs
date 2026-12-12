//! Native profile paths and argument bytes use the same C encoding as argv.
use std::ffi::{c_char, c_int, CStr, CString};

pub(super) struct Profile {
    _bytes: Vec<u8>,
    pub args: Vec<*mut c_char>,
}

impl Profile {
    pub fn load(filename: &CStr) -> Result<Self, c_int> {
        let mut bytes = read(filename)?;
        let args = tokenize(&mut bytes);
        Ok(Self {
            _bytes: bytes,
            args,
        })
    }
}

// Version output includes the original "-p" spelling of the default path.
pub(super) fn default_path() -> Option<CString> {
    #[cfg(windows)]
    let (variable, separator) = (c"USERPROFILE", b'\\');
    #[cfg(not(windows))]
    let (variable, separator) = (c"HOME", b'/');
    unsafe {
        let directory = libc::getenv(variable.as_ptr());
        if directory.is_null() {
            return None;
        }
        let mut prefix = b"-p".to_vec();
        prefix.extend_from_slice(CStr::from_ptr(directory).to_bytes());
        prefix.push(separator);
        for name in [b"ries_profile.txt".as_slice(), b".ries_profile"] {
            let path = CString::new([&prefix[..], name].concat()).ok()?;
            let file = libc::fopen(path.as_ptr().add(2), c"r".as_ptr());
            if !file.is_null() {
                libc::fclose(file);
                return Some(path);
            }
        }
        None
    }
}

// The original reader doubled its buffer until it exceeded 10 MiB.
const READ_LIMIT: usize = 16 * 1024 * 1024;

fn read(filename: &CStr) -> Result<Vec<u8>, c_int> {
    // fopen preserves native narrow path handling, including non-UTF-8 names.
    unsafe {
        let mut file = libc::fopen(filename.as_ptr(), c"rb".as_ptr());
        if file.is_null() {
            let mut fallback = filename.to_bytes().to_vec();
            fallback.extend_from_slice(b".ries\0");
            file = libc::fopen(fallback.as_ptr().cast(), c"rb".as_ptr());
        }
        if file.is_null() {
            return Err(1);
        }
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        while bytes.len() < READ_LIMIT {
            let n = libc::fread(chunk.as_mut_ptr().cast(), 1, chunk.len(), file);
            bytes.extend_from_slice(&chunk[..n]);
            if n < chunk.len() {
                break;
            }
        }
        let failed = libc::ferror(file) != 0;
        libc::fclose(file);
        if failed {
            Err(2)
        } else {
            Ok(bytes)
        }
    }
}

fn tokenize(bytes: &mut Vec<u8>) -> Vec<*mut c_char> {
    let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
    bytes.truncate(end);
    bytes.reserve_exact(1);
    bytes.push(0);
    let mut starts = Vec::new();
    let mut i = 0;
    while i < end {
        match bytes[i] {
            0..=b' ' | 127 => {
                bytes[i] = 0;
                i += 1;
            }
            b'#' => {
                while i < end && (bytes[i] == b'\t' || bytes[i] >= b' ') {
                    i += 1;
                }
            }
            _ => {
                starts.push(i);
                // Within a word, '#' and DEL are ordinary bytes.
                while i < end && bytes[i] > b' ' {
                    i += 1;
                }
            }
        }
    }
    let base = bytes.as_mut_ptr();
    starts
        .into_iter()
        .map(|i| base.wrapping_add(i).cast())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_words_and_comment_boundaries() {
        let mut bytes =
            b" \x7f -F0\t# ignored\t\x7fstuff\r\n\x01\xf0#X\x7fZ\x0b#comment\x0c2\x7f\t# eof\0\nignored"
                .to_vec();
        let args = tokenize(&mut bytes);
        let words: Vec<_> = args
            .iter()
            .map(|&p| unsafe { CStr::from_ptr(p).to_bytes() })
            .collect();
        assert_eq!(words, [b"-F0".as_slice(), b"\xf0#X\x7fZ", b"2\x7f"]);
    }
}
