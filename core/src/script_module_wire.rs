// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Byte encoding of script module arguments, results and source lists for the
//! JNI and C-ABI bridges (`script_modules.rs`), so Kotlin and Swift marshal one
//! format instead of each inventing one.
//!
//! All integers are little-endian.
//!
//! - A value is a tag byte and a payload: `0` undefined (no payload), `1` bool (one byte), `2`
//!   number (f64), `3` string, `4` bytes, `5` JSON text. String, bytes and JSON payloads are a
//!   `u32` length and that many bytes; strings and JSON are UTF-8.
//! - An argument list is a `u32` count and that many values.
//! - A call result is one value, or tag `0xFF` and a `u32`-length UTF-8 error.
//! - A string list (module sources, kernel extensions) is a `u32` count and that many `u32`-length
//!   UTF-8 strings.

use crate::script_modules::{ModuleArg, ModuleValue};

const TAG_UNDEFINED: u8 = 0;
const TAG_BOOL: u8 = 1;
const TAG_NUMBER: u8 = 2;
const TAG_STRING: u8 = 3;
const TAG_BYTES: u8 = 4;
const TAG_JSON: u8 = 5;
/// A call result that is an error message.
pub const TAG_ERROR: u8 = 0xFF;

/// Most items a list may declare, so a corrupt count can't reserve a huge
/// vector before the reads fail.
const MAX_LIST_ITEMS: u32 = 4096;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.bytes.len());
        let Some(end) = end else {
            return Err(format!("truncated at byte {} (wanted {n} more)", self.at));
        };
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(f64::from_le_bytes(a))
    }

    fn blob(&mut self) -> Result<&'a [u8], String> {
        let n = self.u32()? as usize;
        self.take(n)
    }

    fn string(&mut self) -> Result<String, String> {
        let b = self.blob()?;
        std::str::from_utf8(b).map(str::to_owned).map_err(|_| "string is not UTF-8".to_string())
    }

    fn count(&mut self) -> Result<u32, String> {
        let n = self.u32()?;
        if n > MAX_LIST_ITEMS {
            return Err(format!("{n} items; the limit is {MAX_LIST_ITEMS}"));
        }
        Ok(n)
    }

    fn finish(&self) -> Result<(), String> {
        if self.at == self.bytes.len() {
            Ok(())
        } else {
            Err(format!("{} trailing bytes", self.bytes.len() - self.at))
        }
    }
}

fn put_blob(out: &mut Vec<u8>, bytes: &[u8]) {
    // Lengths over u32 can't come from the core: argument and source sizes are
    // capped far below 4 GiB before anything is encoded.
    out.extend_from_slice(&(bytes.len().min(u32::MAX as usize) as u32).to_le_bytes());
    out.extend_from_slice(&bytes[..bytes.len().min(u32::MAX as usize)]);
}

/// Decodes an argument list.
pub fn decode_args(bytes: &[u8]) -> Result<Vec<ModuleArg>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut r = Reader { bytes, at: 0 };
    let n = r.count()?;
    let mut args = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let arg = match r.u8()? {
            TAG_UNDEFINED => ModuleArg::Undefined,
            TAG_BOOL => ModuleArg::Bool(r.u8()? != 0),
            TAG_NUMBER => ModuleArg::Number(r.f64()?),
            TAG_STRING => ModuleArg::String(r.string()?),
            TAG_BYTES => ModuleArg::Bytes(r.blob()?.to_vec()),
            TAG_JSON => ModuleArg::Json(r.string()?),
            tag => return Err(format!("unknown argument tag {tag}")),
        };
        args.push(arg);
    }
    r.finish()?;
    Ok(args)
}

/// Encodes an argument list (the inverse of [`decode_args`]; used by tests
/// and Rust embedders).
pub fn encode_args(args: &[ModuleArg]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(args.len() as u32).to_le_bytes());
    for arg in args {
        match arg {
            ModuleArg::Undefined => out.push(TAG_UNDEFINED),
            ModuleArg::Bool(b) => out.extend_from_slice(&[TAG_BOOL, u8::from(*b)]),
            ModuleArg::Number(n) => {
                out.push(TAG_NUMBER);
                out.extend_from_slice(&n.to_le_bytes());
            }
            ModuleArg::String(s) => {
                out.push(TAG_STRING);
                put_blob(&mut out, s.as_bytes());
            }
            ModuleArg::Bytes(b) => {
                out.push(TAG_BYTES);
                put_blob(&mut out, b);
            }
            ModuleArg::Json(s) => {
                out.push(TAG_JSON);
                put_blob(&mut out, s.as_bytes());
            }
        }
    }
    out
}

/// Encodes a call result.
pub fn encode_result(result: Result<ModuleValue, String>) -> Vec<u8> {
    let mut out = Vec::new();
    match result {
        Ok(ModuleValue::Undefined) => out.push(TAG_UNDEFINED),
        Ok(ModuleValue::Bool(b)) => out.extend_from_slice(&[TAG_BOOL, u8::from(b)]),
        Ok(ModuleValue::Number(n)) => {
            out.push(TAG_NUMBER);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Ok(ModuleValue::String(s)) => {
            out.push(TAG_STRING);
            put_blob(&mut out, s.as_bytes());
        }
        Ok(ModuleValue::Bytes(b)) => {
            out.push(TAG_BYTES);
            put_blob(&mut out, &b);
        }
        Ok(ModuleValue::Json(s)) => {
            out.push(TAG_JSON);
            put_blob(&mut out, s.as_bytes());
        }
        Err(e) => {
            out.push(TAG_ERROR);
            put_blob(&mut out, e.as_bytes());
        }
    }
    out
}

/// Decodes a call result (the inverse of [`encode_result`]).
pub fn decode_result(bytes: &[u8]) -> Result<Result<ModuleValue, String>, String> {
    let mut r = Reader { bytes, at: 0 };
    let value = match r.u8()? {
        TAG_UNDEFINED => Ok(ModuleValue::Undefined),
        TAG_BOOL => Ok(ModuleValue::Bool(r.u8()? != 0)),
        TAG_NUMBER => Ok(ModuleValue::Number(r.f64()?)),
        TAG_STRING => Ok(ModuleValue::String(r.string()?)),
        TAG_BYTES => Ok(ModuleValue::Bytes(r.blob()?.to_vec())),
        TAG_JSON => Ok(ModuleValue::Json(r.string()?)),
        TAG_ERROR => Err(r.string()?),
        tag => return Err(format!("unknown result tag {tag}")),
    };
    r.finish()?;
    Ok(value)
}

/// Decodes a string list.
pub fn decode_strings(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut r = Reader { bytes, at: 0 };
    let n = r.count()?;
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        out.push(r.string()?);
    }
    r.finish()?;
    Ok(out)
}

/// Encodes a string list.
pub fn encode_strings<S: AsRef<str>>(items: &[S]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for s in items {
        put_blob(&mut out, s.as_ref().as_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_round_trip() {
        let args = vec![
            ModuleArg::Undefined,
            ModuleArg::Bool(true),
            ModuleArg::Number(-2.5),
            ModuleArg::String("héllo".into()),
            ModuleArg::Bytes(vec![0, 1, 255]),
            ModuleArg::Json("{\"a\":1}".into()),
        ];
        assert_eq!(decode_args(&encode_args(&args)).unwrap(), args);
        assert_eq!(decode_args(&[]).unwrap(), vec![]);
    }

    #[test]
    fn results_round_trip() {
        for v in [
            Ok(ModuleValue::Undefined),
            Ok(ModuleValue::Bool(false)),
            Ok(ModuleValue::Number(42.0)),
            Ok(ModuleValue::String("s".into())),
            Ok(ModuleValue::Bytes(vec![9; 3])),
            Ok(ModuleValue::Json("[1]".into())),
            Err("Boa Exception: boom".to_string()),
        ] {
            assert_eq!(decode_result(&encode_result(v.clone())).unwrap(), v);
        }
    }

    #[test]
    fn strings_round_trip() {
        let s = vec!["a".to_string(), String::new(), "ç".to_string()];
        assert_eq!(decode_strings(&encode_strings(&s)).unwrap(), s);
    }

    #[test]
    fn rejects_malformed_input() {
        // Truncated length.
        assert!(decode_args(&[1, 0, 0, 0, TAG_STRING, 9, 0]).is_err());
        // Length past the end.
        assert!(decode_args(&[1, 0, 0, 0, TAG_BYTES, 9, 0, 0, 0, 1]).is_err());
        // Unknown tag.
        assert!(decode_args(&[1, 0, 0, 0, 77]).is_err());
        // Trailing bytes.
        assert!(decode_args(&[0, 0, 0, 0, 1]).is_err());
        // Huge count.
        assert!(decode_strings(&u32::MAX.to_le_bytes()).is_err());
        // Bad UTF-8.
        assert!(decode_strings(&[1, 0, 0, 0, 1, 0, 0, 0, 0xFF]).is_err());
        assert!(decode_result(&[]).is_err());
    }
}
