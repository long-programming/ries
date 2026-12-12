//! Native profile paths and argument bytes use the same C encoding as argv.
use std::ffi::{c_int, CStr, CString};

pub(super) struct Profile {
    bytes: Vec<u8>,
    cursor: usize,
}

impl Profile {
    pub fn load(filename: &CStr) -> Result<Self, c_int> {
        Ok(Self {
            bytes: read(filename)?,
            cursor: 0,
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

// Materialize one argument at a time. An include can then be dropped as
// soon as it ends, even if an option still refers to one of its words.
impl Iterator for Profile {
    type Item = CString;
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(&byte) = self.bytes.get(self.cursor) {
            let start = self.cursor;
            match byte {
                0 => return None,
                1..=b' ' | 127 => self.cursor += 1,
                b'#' => {
                    while self
                        .bytes
                        .get(self.cursor)
                        .is_some_and(|&c| c == b'\t' || c >= b' ')
                    {
                        self.cursor += 1;
                    }
                }
                _ => {
                    // Within a word, '#' and DEL are ordinary bytes.
                    while self.bytes.get(self.cursor).is_some_and(|&c| c > b' ') {
                        self.cursor += 1;
                    }
                    return Some(CString::new(&self.bytes[start..self.cursor]).unwrap());
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_words_and_comment_boundaries() {
        let bytes =
            b" \x7f -F0\t# ignored\t\x7fstuff\r\n\x01\xf0#X\x7fZ\x0b#comment\x0c2\x7f\t# eof\0\nignored"
                .to_vec();
        let args: Vec<_> = Profile { bytes, cursor: 0 }.collect();
        let words: Vec<_> = args.iter().map(|s| s.as_bytes()).collect();
        assert_eq!(words, [b"-F0".as_slice(), b"\xf0#X\x7fZ", b"2\x7f"]);
    }
}
