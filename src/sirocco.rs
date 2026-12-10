use sirocco::deflate::{compress_bound, Encoder, Flush, Level, TABLES_LEN};
use sirocco::inflate::{Decoder, Error};
use sirocco::Format;
use std::cell::RefCell;
use std::ffi::c_void;
use std::os::raw::{c_char, c_int};
use std::slice;

// zlib's return codes and flush values, as defined in zlib.h.
const Z_OK: c_int = 0;
const Z_STREAM_END: c_int = 1;
const Z_NEED_DICT: c_int = 2;
const Z_STREAM_ERROR: c_int = -2;
const Z_DATA_ERROR: c_int = -3;
const Z_BUF_ERROR: c_int = -5;
const Z_NO_FLUSH: c_int = 0;
const Z_PARTIAL_FLUSH: c_int = 1;
const Z_SYNC_FLUSH: c_int = 2;
const Z_FULL_FLUSH: c_int = 3;
const Z_FINISH: c_int = 4;

/// The buffer size sirocco streams through fastest.
const BUF_LEN: usize = 256 << 10;

unsafe fn input<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

unsafe fn output<'a>(ptr: *mut u8, len: usize) -> &'a mut [u8] {
    if len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

/// An inflate stream.
///
/// sirocco decodes into a buffer that must start with the stream's earlier
/// output, whereas zlib's callers may pass unrelated buffers in each call.
/// A stream that ends within the first call is decoded straight into the
/// caller's buffer; any other stream is decoded into `buf` and copied out.
///
/// Git inflates hundreds of thousands of small objects, so released streams
/// are kept for reuse (see `SPARE_INFLATE`) rather than set up from scratch.
pub struct Inflate {
    decoder: Decoder,
    buf: Vec<u8>,
    /// The stream spans calls, and its history is in `buf`.
    spanning: bool,
    /// Bytes in `buf` decoded but not yet copied to the caller.
    pending_start: usize,
    pending_end: usize,
    done: bool,
}

thread_local! {
    /// A released zlib and gzip inflate stream, for reuse.
    static SPARE_INFLATE: RefCell<[Option<Box<Inflate>>; 2]> = RefCell::new([None, None]);
}

impl Inflate {
    fn run(
        &mut self,
        input: &[u8],
        out: &mut [u8],
        consumed: &mut usize,
        produced: &mut usize,
    ) -> Result<(), Error> {
        if !self.spanning && !self.done && !out.is_empty() {
            let p = self.decoder.decompress(input, out, false)?;
            *consumed = p.consumed;
            *produced = p.output.len();
            if p.done {
                self.done = true;
                return Ok(());
            }
            self.spanning = true;
            if self.buf.len() < BUF_LEN.max(*produced) {
                self.buf = vec![0; BUF_LEN.max(*produced)];
            }
            self.buf[..*produced].copy_from_slice(&out[..*produced]);
            self.pending_start = *produced;
            self.pending_end = *produced;
        }
        loop {
            let n = (self.pending_end - self.pending_start).min(out.len() - *produced);
            out[*produced..*produced + n]
                .copy_from_slice(&self.buf[self.pending_start..self.pending_start + n]);
            *produced += n;
            self.pending_start += n;
            if self.done || self.pending_start < self.pending_end {
                return Ok(());
            }
            if self.pending_end == self.buf.len() {
                let dropped = self.decoder.make_room(&mut self.buf);
                self.pending_start -= dropped;
                self.pending_end -= dropped;
            }
            let p = self
                .decoder
                .decompress(&input[*consumed..], &mut self.buf, false)?;
            let (used, len, done, full) = (p.consumed, p.output.len(), p.done, p.full);
            *consumed += used;
            self.pending_end += len;
            self.done = done;
            if !done && !full {
                return Ok(());
            }
        }
    }
}

fn error_message(e: Error) -> &'static [u8] {
    match e {
        Error::ChecksumMismatch => b"checksum mismatch in compressed data\0",
        Error::Truncated => b"compressed data ended early\0",
        Error::PresetDictionary => b"zlib stream needs a preset dictionary\0",
        Error::BufferFull => b"the buffer has no room for the stream to go on\0",
        _ => b"invalid compressed data\0",
    }
}

/// Start inflating a zlib stream, or a gzip stream if `gzip` is non-zero.
#[no_mangle]
pub extern "C" fn git_sirocco_inflate_new(gzip: c_int) -> *mut c_void {
    let slot = (gzip != 0) as usize;
    let spare = SPARE_INFLATE
        .try_with(|spare| spare.borrow_mut()[slot].take())
        .ok()
        .flatten();
    let s = match spare {
        Some(mut s) => {
            s.decoder.reset();
            s.spanning = false;
            s.pending_start = 0;
            s.pending_end = 0;
            s.done = false;
            s
        }
        None => Box::new(Inflate {
            decoder: Decoder::new(if gzip != 0 {
                Format::Gzip
            } else {
                Format::Zlib
            }),
            buf: Vec::new(),
            spanning: false,
            pending_start: 0,
            pending_end: 0,
            done: false,
        }),
    };
    Box::into_raw(s).cast()
}

/// Inflate like zlib's `inflate()`, returning its status codes.
///
/// # Safety
/// `strm` must come from `git_sirocco_inflate_new()`, `next_in` must point
/// to `avail_in` readable bytes and `next_out` to `avail_out` writable bytes
/// (either may be NULL if its length is zero), and `msg` must be writable.
#[no_mangle]
pub unsafe extern "C" fn git_sirocco_inflate(
    strm: *mut c_void,
    next_in: *const u8,
    avail_in: usize,
    next_out: *mut u8,
    avail_out: usize,
    flush: c_int,
    consumed: *mut usize,
    produced: *mut usize,
    msg: *mut *const c_char,
) -> c_int {
    let s = &mut *strm.cast::<Inflate>();
    *consumed = 0;
    *produced = 0;
    match s.run(
        input(next_in, avail_in),
        output(next_out, avail_out),
        &mut *consumed,
        &mut *produced,
    ) {
        Err(e) => {
            *msg = error_message(e).as_ptr().cast();
            if e == Error::PresetDictionary {
                Z_NEED_DICT
            } else {
                Z_DATA_ERROR
            }
        }
        Ok(()) if s.done && s.pending_start == s.pending_end => Z_STREAM_END,
        // As zlib, report no progress, or an unfinished Z_FINISH, as a
        // buffer error.
        Ok(()) if (*consumed == 0 && *produced == 0) || flush == Z_FINISH => Z_BUF_ERROR,
        Ok(()) => Z_OK,
    }
}

/// Release an inflate stream.
///
/// # Safety
/// `strm` must come from `git_sirocco_inflate_new()` and not be used again.
#[no_mangle]
pub unsafe extern "C" fn git_sirocco_inflate_free(strm: *mut c_void) {
    let mut s = Box::from_raw(strm.cast::<Inflate>());
    if s.buf.len() > BUF_LEN {
        s.buf = Vec::new();
    }
    let slot = (s.decoder.format() == Format::Gzip) as usize;
    let _ = SPARE_INFLATE.try_with(|spare| {
        spare.borrow_mut()[slot].get_or_insert(s);
    });
}

/// A deflate stream.
///
/// sirocco compresses from a buffer that must start with the stream's
/// earlier input, whereas zlib's callers may pass unrelated buffers in each
/// call. A stream compressed with `Z_FINISH` in its first call is compressed
/// straight from the caller's buffer; any other stream's input is copied
/// into `buf`.
///
/// As with `Inflate`, released tables and buffers are kept for reuse (see
/// `SPARE_DEFLATE`).
pub struct Deflate {
    encoder: Encoder,
    format: Format,
    buf: Vec<u8>,
    len: usize,
    started: bool,
    finishing: bool,
    done: bool,
}

type DeflateBuffers = (Box<[u16]>, Vec<u8>);

thread_local! {
    /// A released deflate stream's tables and buffer, for reuse.
    static SPARE_DEFLATE: RefCell<Option<DeflateBuffers>> = RefCell::new(None);
}

impl Deflate {
    fn run(
        &mut self,
        input: &[u8],
        out: &mut [u8],
        flush: Flush,
        consumed: &mut usize,
        produced: &mut usize,
    ) {
        if self.done {
            return;
        }
        if !self.started && flush == Flush::Finish {
            self.started = true;
            self.finishing = true;
            let p = self.encoder.compress(input, out, Flush::Finish);
            *consumed = input.len();
            *produced = p.output.len();
            if p.done {
                self.done = true;
            } else {
                self.buf.clear();
                self.buf.extend_from_slice(input);
                self.len = input.len();
            }
            return;
        }
        self.started = true;
        if self.buf.len() < BUF_LEN {
            self.buf.resize(BUF_LEN, 0);
        }
        loop {
            if *consumed < input.len() && self.len == self.buf.len() {
                self.len -= self.encoder.make_room(&mut self.buf[..self.len]);
            }
            let n = (input.len() - *consumed).min(self.buf.len() - self.len);
            self.buf[self.len..self.len + n].copy_from_slice(&input[*consumed..*consumed + n]);
            self.len += n;
            *consumed += n;
            let all_in = *consumed == input.len();
            let flush = if all_in { flush } else { Flush::None };
            if flush == Flush::Finish {
                self.finishing = true;
            }
            let p = self
                .encoder
                .compress(&self.buf[..self.len], &mut out[*produced..], flush);
            let (used, len, done, full) = (p.consumed, p.output.len(), p.done, p.full);
            *produced += len;
            if done {
                self.done = true;
                return;
            }
            if full || all_in || (n == 0 && used == 0 && len == 0) {
                return;
            }
        }
    }
}

/// Start deflating a zlib stream, or a raw DEFLATE stream if `raw` is
/// non-zero, at zlib's compression `level`. Returns NULL for an invalid
/// level.
#[no_mangle]
pub extern "C" fn git_sirocco_deflate_new(level: c_int, raw: c_int) -> *mut c_void {
    let level = match level {
        -1 => Level::DEFAULT,
        0..=9 => Level::new(level as u8),
        _ => return std::ptr::null_mut(),
    };
    let format = if raw != 0 {
        Format::Deflate
    } else {
        Format::Zlib
    };
    let (tables, buf) = SPARE_DEFLATE
        .try_with(|slot| slot.borrow_mut().take())
        .ok()
        .flatten()
        .unwrap_or_else(|| (vec![0; TABLES_LEN].into_boxed_slice(), Vec::new()));
    Box::into_raw(Box::new(Deflate {
        encoder: Encoder::with_tables(format, level, tables),
        format,
        buf,
        len: 0,
        started: false,
        finishing: false,
        done: false,
    }))
    .cast()
}

/// Deflate like zlib's `deflate()`, returning its status codes.
///
/// # Safety
/// `strm` must come from `git_sirocco_deflate_new()`, `next_in` must point
/// to `avail_in` readable bytes and `next_out` to `avail_out` writable bytes
/// (either may be NULL if its length is zero).
#[no_mangle]
pub unsafe extern "C" fn git_sirocco_deflate(
    strm: *mut c_void,
    next_in: *const u8,
    avail_in: usize,
    next_out: *mut u8,
    avail_out: usize,
    flush: c_int,
    consumed: *mut usize,
    produced: *mut usize,
) -> c_int {
    let s = &mut *strm.cast::<Deflate>();
    let flush = match flush {
        Z_NO_FLUSH => Flush::None,
        Z_PARTIAL_FLUSH => Flush::Partial,
        Z_SYNC_FLUSH => Flush::Sync,
        Z_FULL_FLUSH => Flush::Full,
        Z_FINISH => Flush::Finish,
        _ => return Z_STREAM_ERROR,
    };
    *consumed = 0;
    *produced = 0;
    s.run(
        input(next_in, avail_in),
        output(next_out, avail_out),
        flush,
        &mut *consumed,
        &mut *produced,
    );
    if s.done {
        Z_STREAM_END
    } else if *consumed == 0 && *produced == 0 {
        Z_BUF_ERROR
    } else {
        Z_OK
    }
}

/// The most bytes a stream of `len` input bytes compresses to when it is
/// compressed with `Z_FINISH` and no other flushes.
///
/// # Safety
/// `strm` must come from `git_sirocco_deflate_new()`.
#[no_mangle]
pub unsafe extern "C" fn git_sirocco_deflate_bound(strm: *const c_void, len: usize) -> usize {
    compress_bound((*strm.cast::<Deflate>()).format, len)
}

/// Release a deflate stream. As zlib's `deflateEnd()`, returns
/// `Z_DATA_ERROR` if the stream was started but not finished.
///
/// # Safety
/// `strm` must come from `git_sirocco_deflate_new()` and not be used again.
#[no_mangle]
pub unsafe extern "C" fn git_sirocco_deflate_end(strm: *mut c_void) -> c_int {
    let s = *Box::from_raw(strm.cast::<Deflate>());
    let status = if s.started && !s.finishing {
        Z_DATA_ERROR
    } else {
        Z_OK
    };
    let buf = if s.buf.len() > BUF_LEN {
        Vec::new()
    } else {
        s.buf
    };
    let spare = (s.encoder.into_tables(), buf);
    let _ = SPARE_DEFLATE.try_with(|slot| {
        slot.borrow_mut().get_or_insert(spare);
    });
    status
}
