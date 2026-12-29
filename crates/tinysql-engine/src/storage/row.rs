//! Heap row encoding (ADR-03) and the bounds-checked reader shared with catalog records.

use super::catalog::Column;
use super::page::MAX_RECORD;
use crate::error::{DbError, ErrorCode, Result};
use crate::value::{DataType, Value};

const ROW_VERSION: u8 = 1;

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, rest) =
            self.0.split_at_checked(n).ok_or_else(|| DbError::corrupt("record is truncated"))?;
        self.0 = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let bytes = self.take(N)?;
        bytes.try_into().map_err(|_| DbError::corrupt("record is truncated"))
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(u8::from_le_bytes(self.array()?))
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn finish(self) -> Result<()> {
        if self.0.is_empty() { Ok(()) } else { Err(DbError::corrupt("record has trailing bytes")) }
    }
}

/// `values` is aligned with `columns` and already type-checked.
pub fn encode(columns: &[Column], values: &[Value]) -> Result<Vec<u8>> {
    let mut out = vec![ROW_VERSION];
    out.extend(u16::try_from(columns.len()).unwrap_or(u16::MAX).to_le_bytes());
    for chunk in values.chunks(8) {
        let bits = chunk.iter().enumerate().filter(|(_, v)| **v == Value::Null);
        out.push(bits.fold(0, |acc, (i, _)| acc | 1u8.checked_shl(i as u32).unwrap_or(0)));
    }
    for v in values {
        match v {
            Value::Null => {}
            Value::Integer(v) => out.extend(v.to_le_bytes()),
            Value::Real(v) => out.extend(v.to_le_bytes()),
            Value::Boolean(v) => out.push(u8::from(*v)),
            Value::Text(v) => {
                out.extend(u16::try_from(v.len()).unwrap_or(u16::MAX).to_le_bytes());
                out.extend(v.as_bytes());
            }
        }
        if out.len() > MAX_RECORD {
            return Err(DbError::new(ErrorCode::RowTooLarge, "encoded row is larger than 3000 bytes"));
        }
    }
    Ok(out)
}

pub fn decode(columns: &[Column], record: &[u8]) -> Result<Vec<Value>> {
    let mut r = Reader(record);
    if r.u8()? != ROW_VERSION {
        return Err(DbError::corrupt("unknown row version"));
    }
    if usize::from(r.u16()?) != columns.len() {
        return Err(DbError::corrupt("row column count does not match its table"));
    }
    let bitmap = r.take(columns.len().div_ceil(8))?;
    let bits = bitmap.iter().flat_map(|b| (0..8u32).map(move |i| b.checked_shr(i).unwrap_or(0) & 1 == 1));
    if bits.clone().skip(columns.len()).any(|b| b) {
        return Err(DbError::corrupt("NULL bitmap has unknown bits"));
    }
    let mut values = Vec::with_capacity(columns.len());
    for (column, null) in columns.iter().zip(bits) {
        if null {
            if column.not_null {
                return Err(DbError::corrupt("NULL stored in a NOT NULL column"));
            }
            values.push(Value::Null);
            continue;
        }
        values.push(match column.data_type {
            DataType::Integer => Value::Integer(i64::from_le_bytes(r.array()?)),
            DataType::Real => {
                let v = f64::from_le_bytes(r.array()?);
                if !v.is_finite() || (v == 0.0 && v.is_sign_negative()) {
                    return Err(DbError::corrupt("stored REAL is not a valid value"));
                }
                Value::Real(v)
            }
            DataType::Boolean => match r.u8()? {
                0 => Value::Boolean(false),
                1 => Value::Boolean(true),
                _ => return Err(DbError::corrupt("stored BOOLEAN is not 0 or 1")),
            },
            DataType::Text => {
                let len = r.u16()?;
                let bytes = r.take(len.into())?;
                let text =
                    std::str::from_utf8(bytes).map_err(|_| DbError::corrupt("stored TEXT is not UTF-8"))?;
                Value::Text(text.to_owned())
            }
        });
    }
    r.finish()?;
    Ok(values)
}
