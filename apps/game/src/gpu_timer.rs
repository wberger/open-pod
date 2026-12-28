// SPDX-License-Identifier: GPL-3.0-or-later
//! The GPU's own time per frame, which raylib does not offer, by `GL_TIME_ELAPSED` queries. A query's result comes some frames later, so reading it at once
//! would stall the frame; the frames on their way are kept apart.
//!
//! ```text
//!  frame 7: begin ─ draw ─ swap ─ end      pending: 5 6 7
//!  frame end: result of 5 there? ─ yes ─▶ its time; the query is free again
//! ```

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_uint};
use std::time::Duration;

/// The frames a driver may be behind.
pub(crate) const QUERIES: usize = 8;

const GL_TIME_ELAPSED: c_uint = 0x88BF;
const GL_QUERY_RESULT: c_uint = 0x8866;
const GL_QUERY_RESULT_AVAILABLE: c_uint = 0x8867;

type Proc = unsafe extern "C" fn();
type GenQueries = unsafe extern "system" fn(c_int, *mut c_uint);
type DeleteQueries = unsafe extern "system" fn(c_int, *const c_uint);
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

/// Whether to wait for the results still on their way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    No,
    Yes,
}

/// The queries, each free or with a frame on its way.
pub(crate) struct GpuTimer {
    delete: DeleteQueries,
    begin: BeginQuery,
    end: EndQuery,
    available: GetQueryInt,
    result: GetQueryU64,
    free: Vec<c_uint>,
    /// By query, its frame; oldest first.
    pending: VecDeque<(c_uint, u64)>,
    running: Option<(c_uint, u64)>,
}

impl GpuTimer {
    /// `None` if the driver lacks the queries.
    pub(crate) fn new() -> Option<Self> {
        let generate = function!(c"glGenQueries", GenQueries)?;
        let delete = function!(c"glDeleteQueries", DeleteQueries)?;
        let mut free = vec![0; QUERIES];
        // SAFETY: room for as many names as asked for.
        unsafe { generate(QUERIES as c_int, free.as_mut_ptr()) };
        Some(Self {
            delete,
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
    pub(crate) fn begin(&mut self, frame: u64) {
        if let Some(query) = self.free.pop() {
            // SAFETY: a generated query, and no other is running.
            unsafe { (self.begin)(GL_TIME_ELAPSED, query) };
            self.running = Some((query, frame));
        }
    }

    pub(crate) fn end(&mut self) {
        if let Some(running) = self.running.take() {
            // SAFETY: a query of this kind is running.
            unsafe { (self.end)(GL_TIME_ELAPSED) };
            self.pending.push_back(running);
        }
    }

    /// The frames whose times are there, with them.
    pub(crate) fn take(&mut self, wait: Wait) -> Vec<(u64, Duration)> {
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

impl Drop for GpuTimer {
    /// The queries given back to the driver: each race makes its own.
    fn drop(&mut self) {
        let pending = self
            .pending
            .iter()
            .chain(&self.running)
            .map(|&(query, _)| query);
        let queries: Vec<c_uint> = self.free.iter().copied().chain(pending).collect();
        // SAFETY: generated queries, each named once; a running or pending one may be deleted.
        unsafe { (self.delete)(queries.len() as c_int, queries.as_ptr()) };
    }
}
