//! Checks the demo module before it is shipped: no imports, and the exports
//! the page script calls.

/// The functions `site.js` calls.
pub const EXPORTS: [&str; 4] = ["circuit", "limiter", "retry_attempt", "log_byte"];

/// Reads the import and export sections of a WebAssembly module.
pub fn check(bytes: &[u8]) -> Result<(), String> {
    let mut r = Reader { bytes, pos: 0 };
    if r.take(8)? != b"\0asm\x01\0\0\0" {
        return Err("not a WebAssembly 1.0 module".into());
    }
    let mut exports = Vec::new();
    while r.pos < bytes.len() {
        let id = r.byte()?;
        let size = r.leb()? as usize;
        let body = r.take(size)?;
        let mut s = Reader {
            bytes: body,
            pos: 0,
        };
        match id {
            2 => {
                let count = s.leb()?;
                if count != 0 {
                    return Err(format!(
                        "the module imports {count} items; it must import none"
                    ));
                }
            }
            7 => {
                for _ in 0..s.leb()? {
                    let len = s.leb()? as usize;
                    let name = s.take(len)?;
                    let kind = s.byte()?;
                    s.leb()?;
                    if kind == 0 {
                        exports.push(String::from_utf8_lossy(name).into_owned());
                    }
                }
            }
            _ => {}
        }
    }
    for name in EXPORTS {
        if !exports.iter().any(|e| e == name) {
            return Err(format!("the module does not export the function `{name}`"));
        }
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(len).filter(|&e| e <= self.bytes.len());
        let end = end.ok_or("the module is cut short")?;
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    /// An unsigned LEB128 number of at most 32 bits.
    fn leb(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.byte()?;
            value |= u32::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a number in the module is too long".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with the given sections.
    fn module(sections: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        for (id, body) in sections {
            out.push(*id);
            out.push(body.len() as u8);
            out.extend(body);
        }
        out
    }

    fn exports(names: &[&str]) -> (u8, Vec<u8>) {
        let mut body = vec![names.len() as u8];
        for (i, name) in names.iter().enumerate() {
            body.push(name.len() as u8);
            body.extend(name.bytes());
            body.extend([0, i as u8]);
        }
        (7, body)
    }

    #[test]
    fn accepts_the_four_exports_and_no_imports() {
        assert!(check(&module(&[exports(&EXPORTS)])).is_ok());
    }

    #[test]
    fn rejects_imports_and_missing_exports() {
        let import = (2, vec![1, 1, b'e', 1, b'f', 0, 0]);
        let err = check(&module(&[import, exports(&EXPORTS)])).unwrap_err();
        assert!(err.contains("import"));
        let err = check(&module(&[exports(&["circuit"])])).unwrap_err();
        assert!(err.contains("limiter"));
        assert!(check(b"not wasm").is_err());
        assert!(check(&module(&[(7, vec![5])])).is_err());
    }
}
