//! Native eframe already owns the OpenGL context and the destination.
//! Draw directly into that viewport. Only the UI thread touches GL objects.
use super::*;
use eframe::{
    egui_glow,
    glow::{self as gl, HasContext},
};
use std::sync::Weak;

const VERT: &str = r#"#version 150
out vec2 uv;
void main() {
    vec2 q = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(2.0 * q - 1.0, 0.0, 1.0);
    uv = vec2(q.x, 1.0 - q.y);
}"#;

const FRAG: &str = r#"#version 150
in vec2 uv;
uniform sampler2D photo;
uniform float gain;
out vec4 colour;

vec3 encode(ivec2 p, ivec2 size) {
    vec3 v = clamp(texelFetch(photo, clamp(p, ivec2(0), size-1), 0).rgb * gain, 0.0, 1.0);
    vec3 srgb = mix(1.055 * pow(v, vec3(1.0 / 2.4)) - 0.055,
                    12.92 * v, lessThanEqual(v, vec3(0.0031308)));
    return floor(srgb * 255.0 + 0.5) / 255.0;
}

void main() {
    // Match the CPU preview: apply exposure and quantise each texel
    // before bilinear display interpolation, including at clipped edges.
    ivec2 size = textureSize(photo, 0);
    vec2 at = uv * vec2(size) - 0.5;
    ivec2 p = ivec2(floor(at));
    vec2 f = fract(at);
    vec3 a = mix(encode(p,size), encode(p+ivec2(1,0),size), f.x);
    vec3 b = mix(encode(p+ivec2(0,1),size), encode(p+ivec2(1,1),size), f.x);
    colour = vec4(mix(a,b,f.y), 1.0);
}"#;

#[derive(Default)]
struct State {
    disabled: bool,
    renderer: Option<Renderer>,
}

#[derive(Clone, Default)]
pub(crate) struct Device(Arc<Mutex<State>>);

fn id() -> egui::Id {
    egui::Id::new("kehpt.linear.exposure")
}

impl Device {
    pub(crate) fn install(ctx: &Context) -> Self {
        let device = Self::default();
        if cfg!(target_endian = "little")
            && std::env::var_os("KEHPT_DISABLE_PREVIEW_WORKER").is_none()
            && std::env::var("KEHPT_GPU_EXPOSURE").as_deref() == Ok("1")
        {
            ctx.data_mut(|d| d.insert_temp(id(), device.clone()));
        }
        device
    }

    pub(super) fn get(ctx: &Context) -> Option<Self> {
        let device = ctx.data(|d| d.get_temp::<Self>(id()))?;
        if device.0.lock().ok()?.disabled {
            return None;
        }
        Some(device)
    }

    pub(super) fn paint(
        self,
        painter: &egui::Painter,
        target: Rect,
        data: Arc<Vec<u8>>,
        gain: Option<f32>,
    ) {
        // A warm-up callback uploads once without touching the framebuffer.
        if gain.is_none()
            && self.0.lock().ok().is_some_and(|state| {
                state
                    .renderer
                    .as_ref()
                    .is_some_and(|r| r.resident.ptr_eq(&Arc::downgrade(&data)))
            })
        {
            return;
        }
        let ctx = painter.ctx().clone();
        let callback = egui_glow::CallbackFn::new(move |_, painter| {
            let Ok(mut state) = self.0.lock() else { return };
            if state.disabled {
                return;
            }
            let gl = painter.gl();
            // SAFETY: eframe has made its context current, set the viewport
            // and scissor, and restores its pipeline after this callback.
            let ok = unsafe {
                if state.renderer.is_none() {
                    state.renderer = Renderer::new(gl);
                }
                state
                    .renderer
                    .as_mut()
                    .is_some_and(|r| r.draw(gl, &data, gain))
            };
            if !ok {
                state.disabled = true;
                if trace::enabled() {
                    eprintln!("gpu exposure disabled");
                }
                ctx.request_repaint();
            }
        });
        painter.add(egui::PaintCallback {
            rect: target,
            callback: Arc::new(callback),
        });
    }

    pub(crate) fn shutdown(&self, gl: Option<&gl::Context>) {
        if let (Some(gl), Ok(mut state)) = (gl, self.0.lock()) {
            state.disabled = true;
            if let Some(renderer) = state.renderer.take() {
                // SAFETY: eframe calls on_exit before destroying the context.
                unsafe {
                    renderer.destroy(gl);
                }
            }
        }
    }
}

struct Renderer {
    program: gl::Program,
    array: gl::VertexArray,
    texture: gl::Texture,
    gain: gl::UniformLocation,
    resident: Weak<Vec<u8>>,
}

impl Renderer {
    unsafe fn new(gl: &gl::Context) -> Option<Self> {
        let version = gl.version();
        if version.is_embedded || (version.major, version.minor) < (3, 2) {
            return None;
        }
        let program = gl.create_program().ok()?;
        for (kind, source) in [(gl::VERTEX_SHADER, VERT), (gl::FRAGMENT_SHADER, FRAG)] {
            let Ok(shader) = gl.create_shader(kind) else {
                gl.delete_program(program);
                return None;
            };
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            gl.delete_program(program);
            return None;
        }
        let Some(gain) = gl.get_uniform_location(program, "gain") else {
            gl.delete_program(program);
            return None;
        };
        let Ok(array) = gl.create_vertex_array() else {
            gl.delete_program(program);
            return None;
        };
        let Ok(texture) = gl.create_texture() else {
            gl.delete_vertex_array(array);
            gl.delete_program(program);
            return None;
        };
        Some(Self {
            program,
            array,
            texture,
            gain,
            resident: Weak::new(),
        })
    }

    unsafe fn draw(&mut self, gl: &gl::Context, data: &Arc<Vec<u8>>, gain: Option<f32>) -> bool {
        gl.use_program(Some(self.program));
        gl.bind_vertex_array(Some(self.array));
        gl.active_texture(gl::TEXTURE0);
        gl.bind_texture(gl::TEXTURE_2D, Some(self.texture));
        if !self.resident.ptr_eq(&Arc::downgrade(data)) {
            let [w, h] = dimensions(data);
            if w.min(h) == 0 || w.max(h) > 800 || data.len() != 12 + 12 * w * h {
                return false;
            }
            gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
            gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
            // Tightly packed RGB32F rows always have a multiple of four bytes.
            gl.bind_buffer(gl::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(gl::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(gl::UNPACK_SKIP_ROWS, 0);
            gl.pixel_store_i32(gl::UNPACK_SKIP_PIXELS, 0);
            gl.pixel_store_i32(gl::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(
                gl::TEXTURE_2D,
                0,
                gl::RGB32F as i32,
                w as i32,
                h as i32,
                0,
                gl::RGB,
                gl::FLOAT,
                gl::PixelUnpackData::Slice(Some(&data[12..])),
            );
            if gl.get_error() != gl::NO_ERROR {
                return false;
            }
            self.resident = Arc::downgrade(data);
            if trace::enabled() {
                eprintln!("gpu upload bytes={}", data.len() - 12);
            }
        }
        if let Some(gain) = gain {
            gl.uniform_1_f32(Some(&self.gain), gain);
            gl.draw_arrays(gl::TRIANGLES, 0, 3);
        }
        gl.get_error() == gl::NO_ERROR
    }

    unsafe fn destroy(self, gl: &gl::Context) {
        gl.delete_texture(self.texture);
        gl.delete_vertex_array(self.array);
        gl.delete_program(self.program);
    }
}
