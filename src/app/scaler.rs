//! Draws the remote screen at the size of the window without losing details.
//!
//! The usual bilinear filter reads four pixels: it blurs an enlarged screen and, below half
//! size, skips whole lines, so that thin text breaks up. Here every pixel of the window is the
//! average of exactly the remote pixels it covers. At the original size that is the exact copy.
use eframe::{
    egui::{self, TextureId},
    egui_glow::{self, ShaderVersion},
    glow::{self, HasContext as _},
};
use std::sync::Arc;

/// One triangle over the whole window: `egui` has already limited drawing to the visible part.
const VERTEX: &str = "
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    gl_Position = vec4(corner * 4.0 - 1.0, 0.0, 1.0);
}";
const FRAGMENT: &str = "
uniform sampler2D u_screen;
uniform vec2 u_size;
uniform vec2 u_covered;
uniform vec2 u_corner; // Top left of the image, in window pixels from the bottom left.
uniform float u_opacity;
out vec4 color;
void main() {
    vec2 center = vec2(gl_FragCoord.x - u_corner.x, u_corner.y - gl_FragCoord.y) * u_covered;
    if (any(lessThan(center, vec2(0.0))) || any(greaterThan(center, u_size))) {
        discard;
    }
    vec3 sum = vec3(0.0);
    if (u_covered == vec2(1.0)) {
        sum = texelFetch(u_screen, ivec2(center), 0).rgb;
    } else {
        vec2 from = max(center - u_covered * 0.5, vec2(0.0));
        vec2 to = min(center + u_covered * 0.5, u_size);
        ivec2 first = ivec2(from);
        ivec2 last = min(ivec2(ceil(to)), ivec2(u_size));
        for (int y = first.y; y < last.y; y++) {
            float height = min(to.y, float(y + 1)) - max(from.y, float(y));
            for (int x = first.x; x < last.x; x++) {
                float width = min(to.x, float(x + 1)) - max(from.x, float(x));
                sum += texelFetch(u_screen, ivec2(x, y), 0).rgb * (width * height);
            }
        }
        sum /= (to.x - from.x) * (to.y - from.y);
    }
    color = vec4(sum * u_opacity, u_opacity);
}";

/// Left, top, width and height in window pixels. Unlike `viewport_in_pixels`, the parts outside
/// the window count too: at 100% the image is often larger than the window.
fn in_pixels(rect: egui::Rect, pixels_per_point: f32) -> [f32; 4] {
    let min = (rect.min.to_vec2() * pixels_per_point).round();
    let max = (rect.max.to_vec2() * pixels_per_point).round();
    [min.x, min.y, max.x - min.x, max.y - min.y]
}

pub(super) struct Scaler {
    program: glow::Program,
    vertices: glow::VertexArray,
}
impl Scaler {
    /// `None` on old graphics drivers: the caller then draws a plain image.
    pub fn new(gl: &glow::Context) -> Option<Arc<Self>> {
        let version = ShaderVersion::get(gl);
        let header = match version {
            ShaderVersion::Gl140 => "",
            ShaderVersion::Es300 => "precision highp float;\nprecision highp int;\n",
            ShaderVersion::Gl120 | ShaderVersion::Es100 => return None,
        };
        // SAFETY: called with the window's context current, as every `glow` call requires.
        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = Vec::new();
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, FRAGMENT),
            ] {
                if let Ok(shader) = gl.create_shader(kind) {
                    let declaration = version.version_declaration();
                    gl.shader_source(shader, &format!("{declaration}{header}{source}"));
                    gl.compile_shader(shader);
                    gl.attach_shader(program, shader);
                    shaders.push(shader);
                }
            }
            gl.link_program(program);
            for shader in &shaders {
                gl.detach_shader(program, *shader);
                gl.delete_shader(*shader);
            }
            // A shader that does not compile makes the link fail too.
            let ready = shaders.len() == 2 && gl.get_program_link_status(program);
            let vertices = if ready {
                gl.create_vertex_array().ok()
            } else {
                None
            };
            let Some(vertices) = vertices else {
                gl.delete_program(program);
                return None;
            };
            Some(Arc::new(Self { program, vertices }))
        }
    }
    /// The shape that shows the whole texture, of `size` pixels, inside `rect`.
    pub fn shape(
        self: &Arc<Self>,
        rect: egui::Rect,
        texture: TextureId,
        size: [usize; 2],
        opacity: f32,
    ) -> egui::Shape {
        let scaler = self.clone();
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            if let Some(texture) = painter.texture(texture) {
                scaler.paint(painter.gl(), texture, size, &info, opacity);
            }
        });
        egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        }
        .into()
    }
    /// `egui_glow` has already set clipping and blending, and restores its own state afterwards.
    fn paint(
        &self,
        gl: &glow::Context,
        texture: glow::Texture,
        [w, h]: [usize; 2],
        info: &egui::PaintCallbackInfo,
        opacity: f32,
    ) {
        let [left, top, shown_w, shown_h] = in_pixels(info.viewport, info.pixels_per_point);
        if shown_w <= 0. || shown_h <= 0. {
            return;
        }
        let (w, h) = (w as f32, h as f32);
        let [window_w, window_h] = info.screen_size_px;
        // SAFETY: the context is current while painting; program, vertex array and texture
        // belong to it and are alive.
        unsafe {
            // `egui_glow` has set the visible part of the image: the shader wants the window.
            gl.viewport(0, 0, window_w as i32, window_h as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertices));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            let uniform = |name| gl.get_uniform_location(self.program, name);
            gl.uniform_1_i32(uniform("u_screen").as_ref(), 0);
            gl.uniform_2_f32(uniform("u_size").as_ref(), w, h);
            gl.uniform_2_f32(uniform("u_covered").as_ref(), w / shown_w, h / shown_h);
            gl.uniform_2_f32(uniform("u_corner").as_ref(), left, window_h as f32 - top);
            gl.uniform_1_f32(uniform("u_opacity").as_ref(), opacity);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }
    pub fn destroy(&self, gl: &glow::Context) {
        // SAFETY: called once, on exit, with the context current.
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vertices);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_larger_than_the_window_keeps_its_size() {
        let rect = |x, y, w, h| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
        // Scrolled to the right and down.
        assert_eq!(
            in_pixels(rect(-300., -56., 2560., 1440.), 1.),
            [-300., -56., 2560., 1440.]
        );
        // With the Windows scale at 150% a screen as large as the monitor is copied exactly.
        assert_eq!(
            in_pixels(rect(0., 0., 2560. / 1.5, 1440. / 1.5), 1.5),
            [0., 0., 2560., 1440.]
        );
    }
}
