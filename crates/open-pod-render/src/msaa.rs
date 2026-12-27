// SPDX-License-Identifier: GPL-3.0-or-later
//! A multisampled framebuffer, which raylib does not make: colour and depth-stencil renderbuffers of
//! several samples a pixel, drawn into, then resolved into a render texture.
//!
//! ```text
//!  draw ──▶ framebuffer, 4 samples a pixel ── resolve (blit) ──▶ render texture, 1 sample
//! ```

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_uint};

use raylib::ffi;

const GL_FRAMEBUFFER: c_uint = 0x8D40;
const GL_READ_FRAMEBUFFER: c_uint = 0x8CA8;
const GL_DRAW_FRAMEBUFFER: c_uint = 0x8CA9;
const GL_RENDERBUFFER: c_uint = 0x8D41;
const GL_COLOR_ATTACHMENT0: c_uint = 0x8CE0;
const GL_DEPTH_STENCIL_ATTACHMENT: c_uint = 0x821A;
const GL_FRAMEBUFFER_COMPLETE: c_uint = 0x8CD5;
const GL_RGBA8: c_uint = 0x8058;
const GL_DEPTH24_STENCIL8: c_uint = 0x88F0;
const GL_COLOR_BUFFER_BIT: c_int = 0x4000;

type Proc = unsafe extern "C" fn();
type Gen = unsafe extern "system" fn(c_int, *mut c_uint);
type Delete = unsafe extern "system" fn(c_int, *const c_uint);
type Bind = unsafe extern "system" fn(c_uint, c_uint);
type StorageMultisample = unsafe extern "system" fn(c_uint, c_int, c_uint, c_int, c_int);
type AttachRenderbuffer = unsafe extern "system" fn(c_uint, c_uint, c_uint, c_uint);
type CheckStatus = unsafe extern "system" fn(c_uint) -> c_uint;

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

/// The GL functions it needs.
struct Gl {
    gen_framebuffers: Gen,
    delete_framebuffers: Delete,
    gen_renderbuffers: Gen,
    delete_renderbuffers: Delete,
    bind_renderbuffer: Bind,
    storage: StorageMultisample,
    attach: AttachRenderbuffer,
    status: CheckStatus,
}

impl Gl {
    fn load() -> Option<Self> {
        Some(Self {
            gen_framebuffers: function!(c"glGenFramebuffers", Gen)?,
            delete_framebuffers: function!(c"glDeleteFramebuffers", Delete)?,
            gen_renderbuffers: function!(c"glGenRenderbuffers", Gen)?,
            delete_renderbuffers: function!(c"glDeleteRenderbuffers", Delete)?,
            bind_renderbuffer: function!(c"glBindRenderbuffer", Bind)?,
            storage: function!(c"glRenderbufferStorageMultisample", StorageMultisample)?,
            attach: function!(c"glFramebufferRenderbuffer", AttachRenderbuffer)?,
            status: function!(c"glCheckFramebufferStatus", CheckStatus)?,
        })
    }
}

/// A framebuffer of `samples` samples a pixel, colour and depth.
pub(crate) struct Multisampled {
    gl: Gl,
    framebuffer: c_uint,
    /// Colour, depth and stencil.
    renderbuffers: [c_uint; 2],
    size: (i32, i32),
}

impl Multisampled {
    /// `None` where the driver lacks it, or the framebuffer is not complete.
    pub(crate) fn new(size: (i32, i32), samples: i32) -> Option<Self> {
        let gl = Gl::load()?;
        let mut framebuffer = 0;
        let mut renderbuffers = [0; 2];
        // SAFETY: the functions as loaded; the names generated here, bound only while set up.
        let complete = unsafe {
            (gl.gen_framebuffers)(1, &raw mut framebuffer);
            (gl.gen_renderbuffers)(2, renderbuffers.as_mut_ptr());
            ffi::rlBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
            // Depth with stencil, as the window's: some drivers compress depth only so (Intel).
            let formats = [GL_RGBA8, GL_DEPTH24_STENCIL8];
            let attachments = [GL_COLOR_ATTACHMENT0, GL_DEPTH_STENCIL_ATTACHMENT];
            for ((&buffer, format), attachment) in
                renderbuffers.iter().zip(formats).zip(attachments)
            {
                (gl.bind_renderbuffer)(GL_RENDERBUFFER, buffer);
                (gl.storage)(GL_RENDERBUFFER, samples, format, size.0, size.1);
                (gl.attach)(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, buffer);
            }
            (gl.bind_renderbuffer)(GL_RENDERBUFFER, 0);
            let complete = (gl.status)(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
            ffi::rlBindFramebuffer(GL_FRAMEBUFFER, 0);
            complete
        };
        let multisampled = Self {
            gl,
            framebuffer,
            renderbuffers,
            size,
        };
        complete.then_some(multisampled)
    }

    /// Drawn into from here, after raylib's texture mode set the viewport and projection.
    pub(crate) fn bind(&self) {
        // SAFETY: a complete framebuffer; raylib's pending draws go to the one before.
        unsafe {
            ffi::rlDrawRenderBatchActive();
            ffi::rlBindFramebuffer(GL_FRAMEBUFFER, self.framebuffer);
        }
    }

    /// Resolves the samples into the framebuffer `into`, of the same size.
    pub(crate) fn resolve(&self, into: c_uint) {
        let (width, height) = self.size;
        // SAFETY: both framebuffers complete and of this size.
        unsafe {
            ffi::rlDrawRenderBatchActive();
            ffi::rlBindFramebuffer(GL_READ_FRAMEBUFFER, self.framebuffer);
            ffi::rlBindFramebuffer(GL_DRAW_FRAMEBUFFER, into);
            ffi::rlBlitFramebuffer(
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
                GL_COLOR_BUFFER_BIT,
            );
            ffi::rlBindFramebuffer(GL_FRAMEBUFFER, into);
        }
    }
}

impl Drop for Multisampled {
    fn drop(&mut self) {
        // SAFETY: names generated in `new`, no longer bound.
        unsafe {
            (self.gl.delete_renderbuffers)(2, self.renderbuffers.as_ptr());
            (self.gl.delete_framebuffers)(1, &raw const self.framebuffer);
        }
    }
}
