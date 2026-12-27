use std::cmp::Ordering;

fn c_bytes(value: &str) -> &[u8] {
    let bytes = value.as_bytes();
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    &bytes[..end]
}

pub const SDS_MAX_PREALLOC: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SdsType {
    Type5,
    Type8,
    Type16,
    Type32,
    Type64,
}

impl SdsType {
    fn required(size: usize) -> Self {
        if size < 32 {
            Self::Type5
        } else if size < 0xff {
            Self::Type8
        } else if size < 0xffff {
            Self::Type16
        } else if size < 0xffffffff {
            Self::Type32
        } else {
            Self::Type64
        }
    }
    pub const fn header_size(self) -> usize {
        match self {
            Self::Type5 => 1,
            Self::Type8 => 3,
            Self::Type16 => 5,
            Self::Type32 => 9,
            Self::Type64 => 17,
        }
    }
}

/// Binary-safe dynamic string with explicit SDS-compatible allocation metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sds {
    data: Vec<u8>, // always alloc + 1 bytes, with NUL at the logical length
    len: usize,
    alloc: usize,
    kind: SdsType,
}

impl Default for Sds {
    fn default() -> Self {
        Self::empty()
    }
}

impl Sds {
    pub fn new_len(init: &[u8]) -> Self {
        let len = init.len();
        let kind = if len == 0 {
            SdsType::Type8
        } else {
            SdsType::required(len)
        };
        let mut data = Vec::with_capacity(len + 1);
        data.extend_from_slice(init);
        data.push(0);
        Self {
            data,
            len,
            alloc: len,
            kind,
        }
    }
    pub fn new(init: &str) -> Self {
        Self::new_len(c_bytes(init))
    }
    pub fn empty() -> Self {
        Self::new_len(b"")
    }
    pub fn from_long_long(value: i64) -> Self {
        Self::new_len(&value.to_string().into_bytes())
    }
    pub fn dup(&self) -> Self {
        Self::new_len(self.as_bytes())
    }

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn avail(&self) -> usize {
        if self.kind == SdsType::Type5 {
            0
        } else {
            self.alloc - self.len
        }
    }
    pub fn alloc(&self) -> usize {
        if self.kind == SdsType::Type5 {
            self.len
        } else {
            self.alloc
        }
    }
    pub fn alloc_size(&self) -> usize {
        self.kind.header_size() + self.alloc() + 1
    }
    pub fn kind(&self) -> SdsType {
        self.kind
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        &mut self.data[..self.len]
    }
    /// Writable spare capacity for the `make_room_for` + `incr_len` workflow.
    pub fn spare_mut(&mut self) -> &mut [u8] {
        &mut self.data[self.len..self.alloc]
    }
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(self.as_bytes()).ok()
    }
    pub fn as_c_bytes(&self) -> &[u8] {
        &self.data[..=self.len]
    }
    pub fn allocated_bytes(&self) -> &[u8] {
        &self.data
    }

    fn set_len(&mut self, len: usize) {
        assert!(len <= self.alloc);
        self.len = len;
        self.data[len] = 0;
    }

    pub fn update_len(&mut self) {
        let len = self
            .as_bytes()
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(self.len);
        self.set_len(len);
    }
    pub fn clear(&mut self) {
        self.set_len(0);
    }

    pub fn make_room_for(&mut self, addlen: usize) {
        if self.avail() >= addlen {
            return;
        }
        let mut newlen = self.len + addlen;
        if newlen < SDS_MAX_PREALLOC {
            newlen *= 2;
        } else {
            newlen += SDS_MAX_PREALLOC;
        }
        let mut kind = SdsType::required(newlen);
        if kind == SdsType::Type5 {
            kind = SdsType::Type8;
        }
        self.data.resize(newlen + 1, 0);
        self.alloc = newlen;
        self.kind = kind;
        self.data[self.len] = 0;
    }

    pub fn remove_free_space(&mut self) {
        self.data.resize(self.len + 1, 0);
        self.alloc = self.len;
        self.kind = SdsType::required(self.len);
        self.data[self.len] = 0;
    }

    pub fn incr_len(&mut self, increment: isize) {
        let newlen = self
            .len
            .checked_add_signed(increment)
            .expect("SDS length underflow");
        if self.kind == SdsType::Type5 {
            assert!(newlen < 32);
        }
        assert!(newlen <= self.alloc);
        self.set_len(newlen);
    }

    pub fn grow_zero(&mut self, len: usize) {
        if len <= self.len {
            return;
        }
        self.make_room_for(len - self.len);
        self.data[self.len..=len].fill(0);
        self.set_len(len);
    }

    pub fn cat_len(&mut self, value: &[u8]) {
        let oldlen = self.len;
        self.make_room_for(value.len());
        self.data[oldlen..oldlen + value.len()].copy_from_slice(value);
        self.set_len(oldlen + value.len());
    }
    pub fn cat(&mut self, value: &str) {
        self.cat_len(c_bytes(value));
    }
    pub fn cat_sds(&mut self, value: &Sds) {
        self.cat_len(value.as_bytes());
    }

    pub fn copy_len(&mut self, value: &[u8]) {
        if self.alloc() < value.len() {
            self.make_room_for(value.len() - self.len);
        }
        self.data[..value.len()].copy_from_slice(value);
        self.set_len(value.len());
    }
    pub fn copy(&mut self, value: &str) {
        self.copy_len(c_bytes(value));
    }

    pub fn trim(&mut self, cset: &[u8]) {
        let cset = cset.split(|byte| *byte == 0).next().unwrap_or(&[]);
        let mut start = 0;
        let mut end = self.len;
        // C's strchr(cset, '\0') always finds the string terminator,
        // so NUL is effectively present in every trim set.
        while start < end && (self.data[start] == 0 || cset.contains(&self.data[start])) {
            start += 1;
        }
        while end > start && (self.data[end - 1] == 0 || cset.contains(&self.data[end - 1])) {
            end -= 1;
        }
        let newlen = end - start;
        self.data.copy_within(start..end, 0);
        self.set_len(newlen);
    }

    pub fn range(&mut self, mut start: i64, mut end: i64) {
        let len = self.len as i64;
        if len == 0 {
            return;
        }
        if start < 0 {
            start = (len + start).max(0);
        }
        if end < 0 {
            end = (len + end).max(0);
        }
        let mut newlen = if start > end { 0 } else { end - start + 1 };
        if newlen != 0 {
            if start >= len {
                newlen = 0;
            } else if end >= len {
                end = len - 1;
                newlen = if start > end { 0 } else { end - start + 1 };
            }
        } else {
            start = 0;
        }
        if start != 0 && newlen != 0 {
            self.data
                .copy_within(start as usize..(start + newlen) as usize, 0);
        }
        self.set_len(newlen as usize);
    }

    pub fn to_lowercase(&mut self) {
        self.as_mut_bytes().make_ascii_lowercase();
    }
    pub fn to_uppercase(&mut self) {
        self.as_mut_bytes().make_ascii_uppercase();
    }

    /// C `sdscmp`: first differing byte difference, or length difference.
    pub fn compare(&self, other: &Sds) -> i64 {
        let min = self.len.min(other.len);
        for index in 0..min {
            if self.data[index] != other.data[index] {
                return self.data[index] as i64 - other.data[index] as i64;
            }
        }
        self.len as i64 - other.len as i64
    }

    pub fn cat_repr(&mut self, value: &[u8]) {
        self.cat_len(b"\"");
        for byte in value {
            match byte {
                b'\\' | b'"' => {
                    // C's sdscatrepr appends the escape and the character in a
                    // single sdscatlen/sdscatprintf call; one call here keeps
                    // the SDS growth policy identical.
                    self.cat_len(&[b'\\', *byte]);
                }
                b'\n' => self.cat_len(b"\\n"),
                b'\r' => self.cat_len(b"\\r"),
                b'\t' => self.cat_len(b"\\t"),
                7 => self.cat_len(b"\\a"),
                8 => self.cat_len(b"\\b"),
                0x20..=0x7e => self.cat_len(&[*byte]),
                _ => self.cat_len(format!("\\x{byte:02x}").as_bytes()),
            }
        }
        self.cat_len(b"\"");
    }

    pub fn map_chars(&mut self, from: &[u8], to: &[u8]) {
        assert_eq!(from.len(), to.len());
        for byte in self.as_mut_bytes() {
            if let Some(index) = from.iter().position(|candidate| candidate == byte) {
                *byte = to[index];
            }
        }
    }

    pub fn join(argv: &[&str], separator: &str) -> Self {
        let mut result = Self::empty();
        for (index, value) in argv.iter().enumerate() {
            result.cat_len(c_bytes(value));
            if index + 1 < argv.len() {
                result.cat_len(c_bytes(separator));
            }
        }
        result
    }
    pub fn join_sds(argv: &[Sds], separator: &[u8]) -> Self {
        let mut result = Self::empty();
        for (index, value) in argv.iter().enumerate() {
            result.cat_sds(value);
            if index + 1 < argv.len() {
                result.cat_len(separator);
            }
        }
        result
    }

    /// Append the small safe `printf` subset used by the upstream tests:
    /// `%d`/`%i` signed decimal, `%u` unsigned decimal, `%s` string, `%c` byte,
    /// and `%%`. General libc `vsnprintf` formatting is intentionally separate.
    pub fn cat_printf(&mut self, format: &str, args: &[FormatArg]) {
        let mut args = args.iter();
        let bytes = c_bytes(format);
        let mut buf = Vec::new();
        let mut cursor = 0;
        while cursor < bytes.len() {
            if bytes[cursor] != b'%' {
                buf.push(bytes[cursor]);
                cursor += 1;
                continue;
            }
            cursor += 1;
            if cursor >= bytes.len() {
                break;
            }
            let specifier = bytes[cursor];
            cursor += 1;
            match specifier {
                b'd' | b'i' => {
                    if let Some(FormatArg::Int(value)) = args.next() {
                        buf.extend_from_slice(value.to_string().as_bytes());
                    }
                }
                b'u' => {
                    if let Some(FormatArg::Uint(value)) = args.next() {
                        buf.extend_from_slice(value.to_string().as_bytes());
                    }
                }
                b's' => {
                    if let Some(FormatArg::Str(value)) = args.next() {
                        buf.extend_from_slice(c_bytes(value));
                    }
                }
                b'c' => {
                    if let Some(FormatArg::Char(value)) = args.next() {
                        buf.push(*value);
                    }
                }
                b'%' => buf.push(b'%'),
                _ => buf.push(specifier),
            }
        }
        let end = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
        self.cat_len(&buf[..end]);
    }

    /// Append the SDS fast-format subset (`%s`, `%S`, `%i`, `%I`, `%u`, `%U`, `%%`).
    /// Unknown `%x` specifiers emit `x`, matching upstream's default branch.
    pub fn cat_fmt(&mut self, format: &str, args: &[FormatArg]) {
        let mut args = args.iter();
        let bytes = c_bytes(format);
        let mut cursor = 0;
        while cursor < bytes.len() {
            if bytes[cursor] == b'%' && cursor + 1 >= bytes.len() {
                break;
            }
            if self.avail() == 0 {
                self.make_room_for(1);
            }
            if bytes[cursor] != b'%' {
                self.cat_len(&bytes[cursor..=cursor]);
                cursor += 1;
                continue;
            }
            cursor += 1;
            let specifier = bytes[cursor];
            cursor += 1;
            match specifier {
                b's' => {
                    if let Some(FormatArg::Str(value)) = args.next() {
                        self.cat_len(c_bytes(value));
                    }
                }
                b'S' => {
                    if let Some(FormatArg::Sds(value)) = args.next() {
                        self.cat_sds(value);
                    }
                }
                b'i' | b'I' => {
                    if let Some(FormatArg::Int(value)) = args.next() {
                        self.cat(&value.to_string());
                    }
                }
                b'u' | b'U' => {
                    if let Some(FormatArg::Uint(value)) = args.next() {
                        self.cat(&value.to_string());
                    }
                }
                _ => self.cat_len(&[specifier]),
            }
        }
    }
}

impl PartialOrd for Sds {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Sds {
    fn cmp(&self, other: &Self) -> Ordering {
        self.compare(other).cmp(&0)
    }
}

#[derive(Clone, Debug)]
pub enum FormatArg<'a> {
    Str(&'a str),
    Sds(&'a Sds),
    Int(i64),
    Uint(u64),
    Char(u8),
}
