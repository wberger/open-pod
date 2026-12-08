// SPDX-License-Identifier: GPL-3.0-or-later
//! Raylib's default shader for 2-D textured draws, sampling inside the quad: the HUD's and menus'
//! glyphs and pictures, the videos, the 3dfx flare.

use raylib::prelude::*;

/// Raylib's default vertex shader, its texture coordinate `centroid` (see the crate's tests).
pub(crate) const SPRITE_VS: &str = r"#version 330
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in vec4 vertexColor;
uniform mat4 mvp;
centroid out vec2 fragTexCoord;
out vec4 fragColor;
void main() {
    fragTexCoord = vertexTexCoord;
    fragColor = vertexColor;
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
";

/// Raylib's default fragment shader, its texture coordinate `centroid`.
pub(crate) const SPRITE_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
uniform sampler2D texture0;
uniform vec4 colDiffuse;
out vec4 finalColor;
void main() {
    finalColor = texture(texture0, fragTexCoord) * colDiffuse * fragColor;
}
";

/// The shader for 2-D textured draws: draw them within [`SpriteShader::begin`].
pub struct SpriteShader(Shader);

impl SpriteShader {
    /// Compiles it.
    pub fn load(rl: &mut RaylibHandle, thread: &RaylibThread) -> Self {
        Self(rl.load_shader_from_memory(thread, Some(SPRITE_VS), Some(SPRITE_FS)))
    }

    /// Draws with it until the returned handle drops.
    pub fn begin<'a, D: RaylibShaderModeExt>(
        &'a mut self,
        d: &'a mut D,
    ) -> RaylibShaderMode<'a, 'a, D> {
        d.begin_shader_mode(&mut self.0)
    }
}
