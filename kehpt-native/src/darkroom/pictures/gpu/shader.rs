//! Native eframe already owns the OpenGL context and the destination.
//! Draw directly into that viewport. Only the UI thread touches GL objects.
use super::*;
use eframe::{
    egui_glow,
    glow::{self as gl, HasContext},
};
use std::sync::Weak;

const VERT: &str = r#"#version 150
void main() {
    vec2 q = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(2.0 * q - 1.0, 0.0, 1.0);
}"#;

const FRAG: &str = r#"#version 150
uniform vec4 bounds;
const bool linearFilter = LINEAR_FILTER;
uniform sampler2D photo;
uniform vec4 grade; // RGB multipliers, then highlight knee
out vec4 colour;

vec3 srgb(vec3 v) {
    return mix(1.055 * pow(v, vec3(1.0 / 2.4)) - 0.055,
               12.92 * v, lessThanEqual(v, vec3(0.0031308)));
}

// MIXER_FUNCTIONS

vec3 graded(ivec2 p, ivec2 size) {
    vec3 v = texelFetch(photo, clamp(p, ivec2(0), size-1), 0).rgb * grade.rgb;
    float knee = grade.a;
    float peak = max(v.r, max(v.g, v.b));
    if (knee < 1.0 && peak > knee) {
        float room = 1.0 - knee;
        v *= (knee + room * (peak - knee) / (room + peak - knee)) / peak;
    }
    v = clamp(v, 0.0, 1.0);
#ifdef COLOUR_MIXER
    vec3 encoded = mixColour(floor(srgb(v) * 255.0 + 0.5) / 255.0);
    return linearFilter ? decodeSrgb(encoded) : encoded;
#else
    if (linearFilter) return v;
    return floor(srgb(v) * 255.0 + 0.5) / 255.0;
#endif
}

void main() {
    // Match egui_glow's interpolation space. An sRGB texture is
    // decoded to linear before filtering, then encoded for display.
    // In that case keep the original precision through filtering.
    ivec2 size = textureSize(photo, 0);
    vec2 uv = (gl_FragCoord.xy - bounds.xy) * bounds.zw;
    vec2 at = uv * vec2(size) - 0.5;
    ivec2 p = ivec2(floor(at));
    vec2 f = fract(at);
    vec3 a = mix(graded(p,size), graded(p+ivec2(1,0),size), f.x);
    vec3 b = mix(graded(p+ivec2(0,1),size), graded(p+ivec2(1,1),size), f.x);
    vec3 rgb = mix(a,b,f.y);
    colour = vec4(linearFilter ? srgb(rgb) : rgb, 1.0);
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

// eframe rounds and clips its GL viewport to physical pixels. The CPU
// texture quad still uses the original fractional Fit rectangle. Sample
// from pixel centres in that rectangle to avoid shifting edges on release.
fn bounds(info: &egui::PaintCallbackInfo) -> [f32; 4] {
    let scale = info.pixels_per_point;
    let rect = info.viewport;
    [
        rect.left() * scale,
        info.screen_size_px[1] as f32 - rect.top() * scale,
        1. / (rect.width() * scale),
        -1. / (rect.height() * scale),
    ]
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
        grade: Option<PreviewGrade>,
    ) {
        // A warm-up callback uploads once without touching the framebuffer.
        if grade.is_none()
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
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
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
                    .is_some_and(|r| r.draw(gl, &data, grade, bounds(&info)))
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

struct Program {
    handle: gl::Program,
    grade: gl::UniformLocation,
    bounds: gl::UniformLocation,
    mixer: Option<(gl::UniformLocation, gl::UniformLocation)>,
}

impl Program {
    unsafe fn new(gl: &gl::Context, mixer: bool) -> Option<Self> {
        let program = gl.create_program().ok()?;
        // Mirror the desktop sRGB texture selection in egui_glow 0.31.
        let srgb = gl.supported_extensions().iter().any(|e| e.contains("sRGB"));
        let mut fragment = FRAG.replace("LINEAR_FILTER", if srgb { "true" } else { "false" });
        if mixer {
            fragment = fragment.replace(
                "// MIXER_FUNCTIONS",
                concat!("#define COLOUR_MIXER\n", include_str!("mixer.glsl")),
            );
        }
        for (kind, source) in [
            (gl::VERTEX_SHADER, VERT),
            (gl::FRAGMENT_SHADER, fragment.as_str()),
        ] {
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
        let (Some(grade), Some(bounds)) = (
            gl.get_uniform_location(program, "grade"),
            gl.get_uniform_location(program, "bounds"),
        ) else {
            gl.delete_program(program);
            return None;
        };
        let mixer = if mixer {
            let (Some(bands), Some(vibrance)) = (
                gl.get_uniform_location(program, "bands[0]"),
                gl.get_uniform_location(program, "vibranceSkin"),
            ) else {
                gl.delete_program(program);
                return None;
            };
            Some((bands, vibrance))
        } else {
            None
        };
        Some(Self {
            handle: program,
            grade,
            bounds,
            mixer,
        })
    }
}

struct Renderer {
    basic: Program,
    mixer: Option<Program>,
    array: gl::VertexArray,
    texture: gl::Texture,
    resident: Weak<Vec<u8>>,
}

impl Renderer {
    unsafe fn new(gl: &gl::Context) -> Option<Self> {
        let version = gl.version();
        if version.is_embedded || (version.major, version.minor) < (3, 2) {
            return None;
        }
        let basic = Program::new(gl, false)?;
        let Ok(array) = gl.create_vertex_array() else {
            gl.delete_program(basic.handle);
            return None;
        };
        let Ok(texture) = gl.create_texture() else {
            gl.delete_vertex_array(array);
            gl.delete_program(basic.handle);
            return None;
        };
        Some(Self {
            basic,
            mixer: None,
            array,
            texture,
            resident: Weak::new(),
        })
    }

    unsafe fn draw(
        &mut self,
        gl: &gl::Context,
        data: &Arc<Vec<u8>>,
        grade: Option<PreviewGrade>,
        bounds: [f32; 4],
    ) -> bool {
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
        if let Some(grade) = grade {
            // Keep ordinary exposure draws on the small program. Both paths
            // sample the same texture, including when a band returns to zero.
            let program = if let Some(params) = grade.mixer {
                if self.mixer.is_none() {
                    self.mixer = Program::new(gl, true);
                }
                let Some(program) = &self.mixer else {
                    return false;
                };
                let Some((bands, vibrance)) = &program.mixer else {
                    return false;
                };
                gl.use_program(Some(program.handle));
                gl.uniform_4_f32_slice(Some(bands), params.bands.as_flattened());
                gl.uniform_2_f32(Some(vibrance), params.vibrance, params.skin);
                program
            } else {
                gl.use_program(Some(self.basic.handle));
                &self.basic
            };
            let [r, g, b] = grade.linear.gain;
            gl.uniform_4_f32_slice(Some(&program.bounds), &bounds);
            gl.uniform_4_f32(Some(&program.grade), r, g, b, grade.linear.knee);
            gl.draw_arrays(gl::TRIANGLES, 0, 3);
        }
        gl.get_error() == gl::NO_ERROR
    }

    unsafe fn destroy(self, gl: &gl::Context) {
        gl.delete_texture(self.texture);
        gl.delete_vertex_array(self.array);
        gl.delete_program(self.basic.handle);
        if let Some(mixer) = self.mixer {
            gl.delete_program(mixer.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_sliders_only_select_the_shader_for_supported_recipes_on_a_live_device() {
        let ctx = Context::default();
        let row = json!({"stamp":[34,12],"settings":{"linear":{"gains":[1.,0.95,1.15]}}});
        let device = Device::default();
        ctx.data_mut(|data| data.insert_temp(id(), device.clone()));
        for control in ["warmth", "tint", "rolloff"] {
            let mut next = row["settings"].clone();
            assert!(!colour_drag(&ctx, &row, &next));
            next["linear"][control] = json!(41);
            assert!(colour_drag(&ctx, &row, &next));
            next["crop"] = json!([0.1, 0.1, 0.8, 0.9]);
            assert!(!colour_drag(&ctx, &row, &next));
        }
        device.0.lock().unwrap().disabled = true;
        assert!(!colour_drag(&ctx, &row, &json!({"linear":{"warmth":20}})));
    }

    #[test]
    fn mixer_drags_use_the_same_bands_and_respect_bypass() {
        let ctx = Context::default();
        let row = json!({"stamp":[21,12],"settings":{"linear":{}}});
        ctx.data_mut(|data| data.insert_temp(id(), Device::default()));
        let mut bands = [[0.; 3]; 8];
        let mut next = row["settings"].clone();
        for (i, name) in [
            "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
        ]
        .iter()
        .enumerate()
        {
            for (j, component) in ["hue", "saturation", "luminance"].iter().enumerate() {
                let field = format!("{component}_{name}");
                let n = 3 * i + j + 1;
                next[&field] = json!(n);
                bands[i][j] = n as f32;
                assert!(colour_drag(&ctx, &row, &next));
                assert_eq!(
                    parameters(&next).unwrap().mixer,
                    MixerParams::new(0., bands)
                );
            }
        }
        next["enable_mixer"] = json!(false);
        assert!(!colour_drag(&ctx, &row, &next));
        assert_eq!(parameters(&next).unwrap().mixer, None);
        next["vibrance"] = json!(-45);
        assert!(colour_drag(&ctx, &row, &next));
        assert_eq!(
            parameters(&next).unwrap().mixer,
            MixerParams::new(-45., [[0.; 3]; 8])
        );
        next["gradients"] = json!([]);
        assert!(!colour_drag(&ctx, &row, &next));
    }

    #[test]
    fn fractional_and_clipped_quads_keep_the_same_pixel_centres_as_fit() {
        let rect = Rect::from_min_max(pos2(-7.2, 51.3), pos2(603.15, 447.75));
        for scale in [1., 1.25, 1.5, 2.] {
            let info = egui::PaintCallbackInfo {
                viewport: rect,
                clip_rect: rect,
                pixels_per_point: scale,
                screen_size_px: [900, 720],
            };
            let [x, y, sx, sy] = bounds(&info);
            for [px, py] in [[0.5, 120.5], [311.5, 316.5], [599.5, 443.5]] {
                let uv = vec2((px - x) * sx, (720. - py - y) * sy);
                let expected = (pos2(px / scale, py / scale) - rect.min) / rect.size();
                assert!((uv - expected).length() < 0.000001);
            }
        }
    }
}

#[cfg(all(test, target_os = "linux", target_endian = "little"))]
mod offscreen;
