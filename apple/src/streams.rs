//! The connections that the host opens for `event_streams` (LLP 1016.000 D3).
use super::*;
use exact_core_engine::{StreamCommand, StreamInput};

/// Kind 0 opens connection `id` after `wait` milliseconds, with `idle` as its silent limit. The
/// bytes hold the address, then each header's name and value, each before a zero byte. Kind 1
/// asks for the next bytes, and 2 closes the connection.
pub type StreamEmit = Option<extern "C" fn(*mut c_void, u32, u64, u32, u32, *const u8, usize)>;

/// Poll the carrier first. Return whether a turn ran.
///
/// # Safety
/// The session is live and exclusive. Bytes belong to the call; the receiver must copy them
/// before returning and must not reenter the session.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_session_take_streams(
    raw: *mut Session,
    context: *mut c_void,
    emit: StreamEmit,
) -> bool {
    let (Some(session), Some(emit)) = (raw.as_mut(), emit) else {
        return false;
    };
    let mut commands = Vec::new();
    let ran = session.run_recorded(|loaded| {
        commands = loaded.engine.take_stream_commands();
        Verdict::Accepted
    });
    for command in commands {
        let (kind, id, idle, wait, request) = match command {
            StreamCommand::Start {
                id,
                url,
                headers,
                idle_ms,
                wait_ms,
            } => {
                let mut request = url + "\0";
                for (name, value) in &headers {
                    request.extend([name, "\0", value, "\0"]);
                }
                (0, id, idle_ms, wait_ms, request)
            }
            StreamCommand::Read(id) => (1, id, 0, 0, String::new()),
            StreamCommand::Stop(id) => (2, id, 0, 0, String::new()),
        };
        emit(
            context,
            kind,
            id,
            idle,
            wait,
            request.as_ptr(),
            request.len(),
        );
    }
    matches!(ran, Ok((_, true)))
}

/// Kinds 0 to 4 are `StreamInput` in order. The bytes are a content type, a read or a reason,
/// and `now` counts the host's uptime in milliseconds. Return whether a turn ran.
///
/// # Safety
/// The session is live and exclusive. `bytes` is readable for `len` bytes when non-null.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_session_stream_input(
    raw: *mut Session,
    id: u64,
    kind: u32,
    status: u16,
    bytes: *const u8,
    len: usize,
    now: f64,
) -> bool {
    let bytes = if bytes.is_null() {
        &[]
    } else {
        slice::from_raw_parts(bytes, len)
    };
    let text = if kind == 1 {
        Default::default()
    } else {
        String::from_utf8_lossy(bytes)
    };
    let input = match kind {
        0 => StreamInput::Open(status, &text),
        1 => StreamInput::Bytes(bytes),
        2 => StreamInput::Closed,
        3 => StreamInput::Idle,
        _ => StreamInput::Failed(&text),
    };
    let ran = (raw.as_mut())
        .map(|session| session.run_recorded(|loaded| loaded.engine.stream_input(id, input, now)));
    matches!(ran, Some(Ok((_, true))))
}
