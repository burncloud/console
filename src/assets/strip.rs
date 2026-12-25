pub(crate) fn strip_debug(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(b"\0asm\x01\0\0\0") || bytes.len() <= 8 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&bytes[..8]);
    let mut i = 8;
    while i < bytes.len() {
        let start = i;
        let sid = *bytes.get(i)?;
        i += 1;
        let (size, next) = leb128(bytes, i)?;
        i = next;
        let end = i.checked_add(size)?;
        if end > bytes.len() {
            return None;
        }
        let mut drop = false;
        if sid == 0 {
            let (nlen, name_at) = leb128(bytes, i)?;
            let name_end = name_at.checked_add(nlen)?;
            if name_end > end {
                return None;
            }
            let name = bytes.get(name_at..name_end)?;
            drop = name == b"name" || name == b"producers";
        }
        if !drop {
            out.extend_from_slice(bytes.get(start..end)?);
        }
        i = end;
    }
    (out.len() > 8).then_some(out)
}

fn leb128(bytes: &[u8], mut i: usize) -> Option<(usize, usize)> {
    let mut value = 0usize;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(i)?;
        i += 1;
        value |= usize::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some((value, i));
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strip_debug;

    fn custom(name: &str, payload: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        leb(&mut body, name.len());
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(payload);
        let mut section = vec![0];
        leb(&mut section, body.len());
        section.extend(body);
        section
    }

    fn leb(out: &mut Vec<u8>, mut value: usize) {
        loop {
            let mut byte = u8::try_from(value & 0x7f).unwrap();
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    #[test]
    fn drops_debug_name_and_producers_sections() {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.extend(custom("name", &[1, 2, 3, 4]));
        wasm.extend(custom("producers", &[9]));
        wasm.extend(custom("target_features", &[7]));
        let stripped = strip_debug(&wasm).unwrap();
        assert!(stripped.starts_with(b"\0asm\x01\0\0\0"));
        assert!(!stripped.windows(4).any(|part| part == b"name"));
        assert!(!stripped.windows(9).any(|part| part == b"producers"));
        assert!(stripped.windows(15).any(|part| part == b"target_features"));
        assert!(stripped.len() < wasm.len());
        assert_eq!(strip_debug(&stripped).unwrap(), stripped);
        assert!(strip_debug(b"not wasm").is_none());
    }
}
