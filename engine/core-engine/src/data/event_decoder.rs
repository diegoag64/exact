//! The part of the WHATWG event stream format that carries `data` (LLP 1016.000 D3).
//! https://html.spec.whatwg.org/multipage/server-sent-events.html#parsing-an-event-stream

/// Counts line ends, comments and ignored fields too, so none of them can grow without bound.
const EVENT_BYTES: usize = 65_536;

/// A line or an event can end in a later read than the one that began it.
#[derive(Default)]
pub(super) struct Decoder {
    line: Vec<u8>,
    data: Option<String>,
    total: usize,
    after_cr: bool,
    begun: bool,
}

impl Decoder {
    /// Read up to the end of the next event. Return its data and the bytes after it.
    pub(super) fn next<'a>(
        &mut self,
        bytes: &'a [u8],
    ) -> Result<Option<(String, &'a [u8])>, &'static str> {
        for (at, &byte) in bytes.iter().enumerate() {
            let pair = core::mem::take(&mut self.after_cr) && byte == b'\n';
            // The LF of a CRLF belongs to the line before it, whose event may be over.
            if !(pair && self.total == 0) {
                self.total += 1;
            }
            if self.total > EVENT_BYTES {
                return Err("Event exceeds 64 KiB");
            }
            if pair {
                continue;
            }
            if byte != b'\n' && byte != b'\r' {
                self.line.push(byte);
                continue;
            }
            self.after_cr = byte == b'\r';
            let line = core::str::from_utf8(&self.line).map_err(|_| "Event is not UTF-8")?;
            let line = match line.strip_prefix('\u{feff}') {
                Some(rest) if !self.begun => rest,
                _ => line,
            };
            self.begun = true;
            let ended = line.is_empty();
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            if field == "data" {
                let value = value.strip_prefix(' ').unwrap_or(value);
                match &mut self.data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(value);
                    }
                    None => self.data = Some(value.into()),
                }
            }
            self.line.clear();
            if ended {
                self.total = 0;
                if let Some(data) = self.data.take() {
                    return Ok(Some((data, &bytes[at + 1..])));
                }
            }
        }
        Ok(None)
    }
}
