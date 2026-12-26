//! Little-endian values, records and strings of the wire.

#[inline]
pub(super) fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub(super) fn push_records<const N: usize>(buf: &mut Vec<u8>, magic: u32, entries: &[[u32; N]]) {
    if !entries.is_empty() {
        push_u32(buf, magic);
        push_u32(buf, entries.len() as u32);
        for &value in entries.iter().flatten() {
            push_u32(buf, value);
        }
    }
}

pub(super) fn push_ids(buf: &mut Vec<u8>, ids: &[u32]) {
    push_u32(buf, ids.len() as u32);
    for &id in ids {
        push_u32(buf, id);
    }
}

#[inline]
pub(super) fn push_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub(super) fn push_floats<const N: usize>(buf: &mut Vec<u8>, values: [f32; N]) {
    for value in values {
        push_f32(buf, value);
    }
}

pub(super) fn push_row_str<R>(buf: &mut Vec<u8>, row: Option<&(R, String)>) {
    push_str(buf, row.map_or("", |(_, s)| s.as_str()));
}

#[inline]
pub(crate) fn push_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    push_u32(buf, bytes.len() as u32);
    buf.extend_from_slice(bytes);
}
