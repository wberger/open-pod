// SPDX-License-Identifier: GPL-3.0-or-later
use raylib::core::error::{GenMeshError, LoadModelError, LoadTextureError, UpdateTextureError};

/// Failure while uploading geometry or textures to the GPU.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// raylib meshes use 16-bit indices.
    #[error("mesh has {0} vertices, more than 16-bit indices can address")]
    TooManyVertices(usize),
    /// raylib rejected the mesh data.
    #[error("mesh upload failed: {0}")]
    Mesh(#[from] GenMeshError),
    /// raylib could not create a model from the mesh.
    #[error("model creation failed: {0}")]
    Model(#[from] LoadModelError),
    /// raylib could not create the texture.
    #[error("texture creation failed: {0}")]
    Texture(#[from] LoadTextureError),
    /// raylib could not upload the texture pixels.
    #[error("texture upload failed: {0}")]
    TextureUpdate(#[from] UpdateTextureError),
}
