// SPDX-License-Identifier: GPL-3.0-or-later
//! Uniform uploads with redundant-state filtering. raylib's `SetShaderValue` binds the program
//! (`glUseProgram`) before every uniform and uploads it even when unchanged; some drivers charge
//! for both (Intel's on Windows: microseconds per call). A program keeps its uniforms until they
//! are set again, so an unchanged value need not be sent.
//!
//! ```text
//!  UniformCache (one per program) ─ bind ─▶ Uniforms ─ set(location, value)
//!                                                        ├─ same bytes as last time: skipped
//!                                                        └─ else: program bound once, uploaded
//! ```

use std::collections::HashMap;
use std::mem::size_of_val;

use raylib::core::shaders::ShaderV;
use raylib::prelude::*;

/// The values last uploaded to one program's uniforms, by location.
#[derive(Debug, Default)]
pub(crate) struct UniformCache {
    uploaded: HashMap<i32, Vec<u8>>,
}

impl UniformCache {
    /// Uniforms of `shader`, whose values this cache holds, to set.
    pub(crate) fn bind<'a>(&'a mut self, shader: &Shader) -> Uniforms<'a> {
        Uniforms {
            cache: self,
            program: shader.id,
            bound: false,
        }
    }

    /// Whether `bytes` differ from what `location` last took; remembers them if so.
    fn changed(&mut self, location: i32, bytes: &[u8]) -> bool {
        match self.uploaded.get_mut(&location) {
            Some(last) if last.as_slice() == bytes => false,
            Some(last) => {
                last.clear();
                last.extend_from_slice(bytes);
                true
            }
            None => {
                self.uploaded.insert(location, bytes.to_vec());
                true
            }
        }
    }
}

/// One program's uniforms being set: the program is bound at the first upload, once.
pub(crate) struct Uniforms<'a> {
    cache: &'a mut UniformCache,
    program: u32,
    bound: bool,
}

impl Uniforms<'_> {
    pub(crate) fn set<S: ShaderV + Copy>(&mut self, location: i32, value: S) {
        self.set_v(location, std::slice::from_ref(&value));
    }

    /// An array uniform. `S` must have no padding bytes: its bytes are compared (the uniform
    /// types here are `i32`, `f32` and arrays or vectors of them).
    pub(crate) fn set_v<S: ShaderV + Copy>(&mut self, location: i32, values: &[S]) {
        if location < 0 || values.is_empty() {
            return;
        }
        // SAFETY: `values` is a live slice of plain numbers without padding, read as bytes.
        #[allow(unsafe_code)]
        let bytes = unsafe {
            std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), size_of_val(values))
        };
        if !self.cache.changed(location, bytes) {
            return;
        }
        self.bind();
        // SAFETY: the program is bound; `values` holds `values.len()` uniforms of `S`'s type.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlSetUniform(
                location,
                values.as_ptr().cast(),
                S::UNIFORM_TYPE as i32,
                values.len() as i32,
            );
        }
    }

    /// Matrices that change at every draw (the wheels'): uploaded without comparing.
    pub(crate) fn set_matrices(&mut self, location: i32, matrices: &[Matrix]) {
        if location < 0 || matrices.is_empty() {
            return;
        }
        self.bind();
        // SAFETY: the program is bound; `matrices` holds as many as are uploaded.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlSetUniformMatrices(
                location,
                matrices.as_ptr().cast(),
                matrices.len() as i32,
            );
        }
    }

    fn bind(&mut self) {
        if !self.bound {
            // SAFETY: only binds a loaded program, as raylib's `SetShaderValue` does.
            #[allow(unsafe_code)]
            unsafe {
                raylib::ffi::rlEnableShader(self.program);
            }
            self.bound = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_values_are_filtered() {
        let mut cache = UniformCache::default();
        assert!(cache.changed(3, &[1, 2]));
        assert!(!cache.changed(3, &[1, 2]));
        assert!(cache.changed(3, &[1, 3]));
        assert!(!cache.changed(3, &[1, 3]));
        // Another location keeps its own value.
        assert!(cache.changed(4, &[1, 3]));
        // A shorter array is a change.
        assert!(cache.changed(3, &[1]));
    }
}
