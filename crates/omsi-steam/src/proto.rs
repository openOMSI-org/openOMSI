//! Just enough protobuf for Steam's messages: a writer for the requests and a field reader
//! for the replies. The messages used here are few and small, so they are written by field
//! number instead of being generated from Valve's `.proto` files (the numbers in the comments
//! of the callers are the ones of SteamDatabase/Protobufs).

use anyhow::{Result, bail};

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const LEN: u8 = 2;
const FIXED32: u8 = 5;

/// A message being written, field by field.
#[derive(Default, Clone)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    fn varint(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(b);
                return;
            }
            self.0.push(b | 0x80);
        }
    }

    fn key(&mut self, field: u32, wire: u8) {
        self.varint(((field as u64) << 3) | wire as u64);
    }

    pub fn uint(&mut self, field: u32, v: u64) -> &mut Self {
        self.key(field, VARINT);
        self.varint(v);
        self
    }

    /// An `int32`: a negative one takes ten bytes, as protobuf sign-extends it.
    pub fn int32(&mut self, field: u32, v: i32) -> &mut Self {
        self.uint(field, v as i64 as u64)
    }

    pub fn bool(&mut self, field: u32, v: bool) -> &mut Self {
        self.uint(field, v as u64)
    }

    pub fn fixed64(&mut self, field: u32, v: u64) -> &mut Self {
        self.key(field, FIXED64);
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn fixed32(&mut self, field: u32, v: u32) -> &mut Self {
        self.key(field, FIXED32);
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn bytes(&mut self, field: u32, v: &[u8]) -> &mut Self {
        self.key(field, LEN);
        self.varint(v.len() as u64);
        self.0.extend_from_slice(v);
        self
    }

    pub fn str(&mut self, field: u32, v: &str) -> &mut Self {
        self.bytes(field, v.as_bytes())
    }

    pub fn msg(&mut self, field: u32, v: &Writer) -> &mut Self {
        self.bytes(field, &v.0)
    }
}

#[derive(Clone, Copy, Debug)]
enum Val<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    Bytes(&'a [u8]),
}

/// A message read into its fields (in wire order, repeated ones kept).
#[derive(Debug, Default)]
pub struct Msg<'a> {
    fields: Vec<(u32, Val<'a>)>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let Some(&b) = buf.get(*pos) else {
            bail!("protobuf: truncated varint")
        };
        *pos += 1;
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    bail!("protobuf: varint too long")
}

impl<'a> Msg<'a> {
    pub fn parse(buf: &'a [u8]) -> Result<Self> {
        let mut fields = Vec::new();
        let mut pos = 0;
        while pos < buf.len() {
            let key = read_varint(buf, &mut pos)?;
            let field = (key >> 3) as u32;
            let val = match (key & 7) as u8 {
                VARINT => Val::Varint(read_varint(buf, &mut pos)?),
                FIXED64 => {
                    let Some(b) = buf.get(pos..pos + 8) else {
                        bail!("protobuf: truncated fixed64")
                    };
                    pos += 8;
                    Val::Fixed64(u64::from_le_bytes(b.try_into().unwrap()))
                }
                FIXED32 => {
                    let Some(b) = buf.get(pos..pos + 4) else {
                        bail!("protobuf: truncated fixed32")
                    };
                    pos += 4;
                    Val::Fixed32(u32::from_le_bytes(b.try_into().unwrap()))
                }
                LEN => {
                    let n = read_varint(buf, &mut pos)? as usize;
                    let Some(b) = buf.get(pos..pos.saturating_add(n)) else {
                        bail!("protobuf: truncated field {field}")
                    };
                    pos += n;
                    Val::Bytes(b)
                }
                w => bail!("protobuf: wire type {w} of field {field} is not supported"),
            };
            fields.push((field, val));
        }
        Ok(Self { fields })
    }

    fn last(&self, field: u32) -> Option<Val<'a>> {
        self.fields
            .iter()
            .rev()
            .find(|(f, _)| *f == field)
            .map(|(_, v)| *v)
    }

    /// Any integer field (varint or fixed), 0 when absent.
    pub fn u64(&self, field: u32) -> u64 {
        match self.last(field) {
            Some(Val::Varint(v) | Val::Fixed64(v)) => v,
            Some(Val::Fixed32(v)) => v as u64,
            _ => 0,
        }
    }

    pub fn u32(&self, field: u32) -> u32 {
        self.u64(field) as u32
    }

    pub fn i32(&self, field: u32) -> i32 {
        self.u64(field) as i32
    }

    /// An `int32` with a default other than 0 (Steam's `eresult` defaults to 2, "Fail").
    pub fn i32_or(&self, field: u32, default: i32) -> i32 {
        if self.has(field) {
            self.i32(field)
        } else {
            default
        }
    }

    pub fn bool(&self, field: u32) -> bool {
        self.u64(field) != 0
    }

    pub fn f32(&self, field: u32) -> f32 {
        match self.last(field) {
            Some(Val::Fixed32(v)) => f32::from_bits(v),
            _ => 0.0,
        }
    }

    pub fn has(&self, field: u32) -> bool {
        self.last(field).is_some()
    }

    pub fn bytes(&self, field: u32) -> &'a [u8] {
        match self.last(field) {
            Some(Val::Bytes(b)) => b,
            _ => &[],
        }
    }

    pub fn str(&self, field: u32) -> String {
        String::from_utf8_lossy(self.bytes(field)).into_owned()
    }

    pub fn msg(&self, field: u32) -> Result<Msg<'a>> {
        Msg::parse(self.bytes(field))
    }

    /// Every occurrence of a repeated message field.
    pub fn msgs(&self, field: u32) -> Result<Vec<Msg<'a>>> {
        self.fields
            .iter()
            .filter(|(f, _)| *f == field)
            .map(|(_, v)| match v {
                Val::Bytes(b) => Msg::parse(b),
                _ => bail!("protobuf: field {field} is not a message"),
            })
            .collect()
    }

    /// A repeated integer field, packed or not.
    pub fn u32s(&self, field: u32) -> Result<Vec<u32>> {
        let mut out = Vec::new();
        for (_, v) in self.fields.iter().filter(|(f, _)| *f == field) {
            match v {
                Val::Varint(x) | Val::Fixed64(x) => out.push(*x as u32),
                Val::Fixed32(x) => out.push(*x),
                Val::Bytes(b) => {
                    let mut pos = 0;
                    while pos < b.len() {
                        out.push(read_varint(b, &mut pos)? as u32);
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut inner = Writer::new();
        inner.str(1, "openOMSI");
        let mut w = Writer::new();
        w.uint(1, 300)
            .int32(2, -5)
            .fixed64(3, u64::MAX - 1)
            .fixed32(4, 1.5f32.to_bits())
            .msg(5, &inner)
            .uint(6, 7)
            .uint(6, 8);
        let m = Msg::parse(&w.0).unwrap();
        assert_eq!(m.u64(1), 300);
        assert_eq!(m.i32(2), -5);
        assert_eq!(m.u64(3), u64::MAX - 1);
        assert_eq!(m.f32(4), 1.5);
        assert_eq!(m.msg(5).unwrap().str(1), "openOMSI");
        assert_eq!(m.u32s(6).unwrap(), vec![7, 8]);
        assert_eq!(m.i32_or(9, 2), 2);
    }

    #[test]
    fn packed_repeated() {
        let mut w = Writer::new();
        w.bytes(2, &[1, 0x96, 0x01, 3]);
        assert_eq!(Msg::parse(&w.0).unwrap().u32s(2).unwrap(), vec![1, 150, 3]);
    }
}
