// SPDX-License-Identifier: GPL-3.0-or-later
//! The GPU's side, which raylib does not offer: its name, its own time per frame by
//! `GL_TIME_ELAPSED` queries, and its time per pass by `GL_TIMESTAMP` stamps between the passes.
//! A query's result comes some frames later, so reading it at once would stall the frame; the
//! frames on their way are kept apart.
//!
//! ```text
//!  frame 7: begin ─ draw ─ swap ─ end      pending: 5 6 7
//!  frame end: result of 5 there? ─ yes ─▶ its time; the query is free again
//!
//!  frame 7: stamp ─ sky ─ stamp ─ track ─ stamp … swap ─ stamp
//!           a pass's time: its stamp minus the one before
//! ```

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_uint};
use std::time::Duration;

/// The frames a driver may be behind.
const QUERIES: usize = 8;

const GL_RENDERER: c_uint = 0x1F01;
const GL_VERSION: c_uint = 0x1F02;
const GL_SAMPLES: c_uint = 0x80A9;
const GL_TIME_ELAPSED: c_uint = 0x88BF;
const GL_QUERY_RESULT: c_uint = 0x8866;
const GL_QUERY_RESULT_AVAILABLE: c_uint = 0x8867;
const GL_TIMESTAMP: c_uint = 0x8E28;

type Proc = unsafe extern "C" fn();
type GetString = unsafe extern "system" fn(c_uint) -> *const c_char;
type GetInteger = unsafe extern "system" fn(c_uint, *mut c_int);
type GenQueries = unsafe extern "system" fn(c_int, *mut c_uint);
type BeginQuery = unsafe extern "system" fn(c_uint, c_uint);
type EndQuery = unsafe extern "system" fn(c_uint);
type GetQueryInt = unsafe extern "system" fn(c_uint, c_uint, *mut c_int);
type GetQueryU64 = unsafe extern "system" fn(c_uint, c_uint, *mut u64);
type QueryCounter = unsafe extern "system" fn(c_uint, c_uint);

unsafe extern "C" {
    fn glfwGetProcAddress(name: *const c_char) -> Option<Proc>;
}

/// An OpenGL function of the window's context, as the pointer type `$kind`.
macro_rules! function {
    ($name:literal, $kind:ty) => {
        // SAFETY: the window is open, so GLFW is initialised and its context current on this
        // thread; the pointer type is the function's signature in the OpenGL specification.
        unsafe { glfwGetProcAddress($name.as_ptr()).map(|f| std::mem::transmute::<Proc, $kind>(f)) }
    };
}

/// The GPU's name and its driver's version.
pub(super) fn gpu() -> (String, String) {
    (string(GL_RENDERER), string(GL_VERSION))
}

fn string(name: c_uint) -> String {
    let text = function!(c"glGetString", GetString).and_then(|get| {
        // SAFETY: a valid name gives a static, terminated string, or null.
        let text = unsafe { get(name) };
        (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) })
    });
    text.map_or_else(
        || "unknown".to_owned(),
        |text| text.to_string_lossy().into_owned(),
    )
}

/// The bound framebuffer's samples per pixel, as the driver gave them: 0 without MSAA.
pub(super) fn samples() -> Option<c_int> {
    let get = function!(c"glGetIntegerv", GetInteger)?;
    let mut samples = 0;
    // SAFETY: `GL_SAMPLES` is a single integer.
    unsafe { get(GL_SAMPLES, &raw mut samples) };
    Some(samples)
}

/// Whether to wait for the results still on their way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    No,
    Yes,
}

/// The queries, each free or with a frame on its way.
pub(super) struct GpuTimer {
    begin: BeginQuery,
    end: EndQuery,
    available: GetQueryInt,
    result: GetQueryU64,
    free: Vec<c_uint>,
    /// By query, its frame; oldest first.
    pending: VecDeque<(c_uint, usize)>,
    running: Option<(c_uint, usize)>,
}

impl GpuTimer {
    /// `None` if the driver lacks the queries.
    pub(super) fn new() -> Option<Self> {
        let generate = function!(c"glGenQueries", GenQueries)?;
        let mut free = vec![0; QUERIES];
        // SAFETY: room for as many names as asked for.
        unsafe { generate(QUERIES as c_int, free.as_mut_ptr()) };
        Some(Self {
            begin: function!(c"glBeginQuery", BeginQuery)?,
            end: function!(c"glEndQuery", EndQuery)?,
            available: function!(c"glGetQueryObjectiv", GetQueryInt)?,
            result: function!(c"glGetQueryObjectui64v", GetQueryU64)?,
            free,
            pending: VecDeque::new(),
            running: None,
        })
    }

    /// Times `frame` from here; left out if the GPU is too far behind.
    pub(super) fn begin(&mut self, frame: usize) {
        if let Some(query) = self.free.pop() {
            // SAFETY: a generated query, and no other is running.
            unsafe { (self.begin)(GL_TIME_ELAPSED, query) };
            self.running = Some((query, frame));
        }
    }

    pub(super) fn end(&mut self) {
        if let Some(running) = self.running.take() {
            // SAFETY: a query of this kind is running.
            unsafe { (self.end)(GL_TIME_ELAPSED) };
            self.pending.push_back(running);
        }
    }

    /// The frames whose times are there, with them.
    pub(super) fn take(&mut self, wait: Wait) -> Vec<(usize, Duration)> {
        let mut times = Vec::new();
        while let Some(&(query, frame)) = self.pending.front() {
            let mut there = 0;
            // SAFETY: an ended query.
            unsafe { (self.available)(query, GL_QUERY_RESULT_AVAILABLE, &raw mut there) };
            if there == 0 && wait == Wait::No {
                break;
            }
            let mut nanos = 0;
            // SAFETY: as above; waits for the result if it is not there.
            unsafe { (self.result)(query, GL_QUERY_RESULT, &raw mut nanos) };
            times.push((frame, Duration::from_nanos(nanos)));
            self.pending.pop_front();
            self.free.push(query);
        }
        times
    }
}

/// Stamps between a frame's passes, each marked by its caller's pass `P`.
pub(super) struct GpuStamps<P> {
    generate: GenQueries,
    counter: QueryCounter,
    available: GetQueryInt,
    result: GetQueryU64,
    free: Vec<c_uint>,
    /// Oldest first.
    pending: VecDeque<Stamped<P>>,
    running: Option<Stamped<P>>,
}

/// A frame's stamps: its first, and each pass's closing one.
struct Stamped<P> {
    frame: usize,
    first: c_uint,
    marks: Vec<(P, c_uint)>,
}

impl<P: Copy> GpuStamps<P> {
    /// `None` if the driver lacks the stamps.
    pub(super) fn new() -> Option<Self> {
        Some(Self {
            generate: function!(c"glGenQueries", GenQueries)?,
            counter: function!(c"glQueryCounter", QueryCounter)?,
            available: function!(c"glGetQueryObjectiv", GetQueryInt)?,
            result: function!(c"glGetQueryObjectui64v", GetQueryU64)?,
            free: Vec::new(),
            pending: VecDeque::new(),
            running: None,
        })
    }

    /// The frame's first stamp; left out if the GPU is too far behind.
    pub(super) fn begin(&mut self, frame: usize) {
        if self.pending.len() < QUERIES {
            let first = self.stamp();
            self.running = Some(Stamped {
                frame,
                first,
                marks: Vec::new(),
            });
        }
    }

    /// `pass` ends here. raylib's batched drawing is sent first, or it would count to a later pass.
    pub(super) fn mark(&mut self, pass: P) {
        if self.running.is_none() {
            return;
        }
        // SAFETY: the window's context is current; this only sends the batch.
        unsafe { raylib::ffi::rlDrawRenderBatchActive() };
        let stamp = self.stamp();
        if let Some(running) = &mut self.running {
            running.marks.push((pass, stamp));
        }
    }

    pub(super) fn end(&mut self) {
        if let Some(running) = self.running.take() {
            self.pending.push_back(running);
        }
    }

    fn stamp(&mut self) -> c_uint {
        let query = self.free.pop().unwrap_or_else(|| {
            let mut query = 0;
            // SAFETY: room for one name.
            unsafe { (self.generate)(1, &raw mut query) };
            query
        });
        // SAFETY: a generated query, used for a stamp only.
        unsafe { (self.counter)(query, GL_TIMESTAMP) };
        query
    }

    /// The frames whose stamps are all there, with each pass's time.
    pub(super) fn take(&mut self, wait: Wait) -> Vec<(usize, Vec<(P, Duration)>)> {
        let mut frames = Vec::new();
        while let Some(oldest) = self.pending.front() {
            // Stamps are done in order: the last one there means all are.
            let last = oldest.marks.last().map(|&(_, query)| query);
            if wait == Wait::No && last.is_some_and(|query| !self.is_there(query)) {
                break;
            }
            let Some(Stamped {
                frame,
                first,
                marks,
            }) = self.pending.pop_front()
            else {
                break;
            };
            let mut before = self.read(first);
            let mut passes = Vec::with_capacity(marks.len());
            for (pass, query) in marks {
                let at = self.read(query);
                passes.push((pass, Duration::from_nanos(at.saturating_sub(before))));
                before = at;
                self.free.push(query);
            }
            self.free.push(first);
            frames.push((frame, passes));
        }
        frames
    }

    fn is_there(&self, query: c_uint) -> bool {
        let mut there = 0;
        // SAFETY: a stamped query.
        unsafe { (self.available)(query, GL_QUERY_RESULT_AVAILABLE, &raw mut there) };
        there != 0
    }

    /// A stamp's time in nanoseconds; waits for it if it is not there.
    fn read(&self, query: c_uint) -> u64 {
        let mut nanos = 0;
        // SAFETY: a stamped query.
        unsafe { (self.result)(query, GL_QUERY_RESULT, &raw mut nanos) };
        nanos
    }
}
