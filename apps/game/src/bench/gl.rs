// SPDX-License-Identifier: GPL-3.0-or-later
//! The GPU's side, which raylib does not offer: its name, and its own time per frame by
//! `GL_TIME_ELAPSED` queries. A query's result comes some frames later, so reading it at once
//! would stall the frame; the frames on their way are kept apart.
//!
//! ```text
//!  frame 7: begin ─ draw ─ swap ─ end      pending: 5 6 7
//!  frame end: result of 5 there? ─ yes ─▶ its time; the query is free again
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

type Proc = unsafe extern "C" fn();
type GetString = unsafe extern "system" fn(c_uint) -> *const c_char;
type GetInteger = unsafe extern "system" fn(c_uint, *mut c_int);
type GenQueries = unsafe extern "system" fn(c_int, *mut c_uint);
type BeginQuery = unsafe extern "system" fn(c_uint, c_uint);
type EndQuery = unsafe extern "system" fn(c_uint);
type GetQueryInt = unsafe extern "system" fn(c_uint, c_uint, *mut c_int);
type GetQueryU64 = unsafe extern "system" fn(c_uint, c_uint, *mut u64);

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
