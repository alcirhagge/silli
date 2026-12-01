use eframe::egui;
use eframe::egui_glow::glow::HasContext;
use eframe::egui_glow::{glow, CallbackFn};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
    pub generation: u64,
}

#[derive(Default)]
struct GlState {
    program: Option<glow::Program>,
    vao: Option<glow::VertexArray>,
    y_texture: Option<glow::Texture>,
    uv_texture: Option<glow::Texture>,
    y_sampler: Option<glow::UniformLocation>,
    uv_sampler: Option<glow::UniformLocation>,
    generation: u64,
    size: (usize, usize),
    erro: Option<String>,
}

#[derive(Default)]
pub struct Renderer {
    state: Arc<Mutex<GlState>>,
}

impl Renderer {
    pub fn erro(&self) -> Option<String> {
        self.state.lock().unwrap().erro.clone()
    }

    pub fn paint(&self, painter: &egui::Painter, rect: egui::Rect, frame: Arc<Mutex<Frame>>) {
        let state = self.state.clone();
        let callback = CallbackFn::new(move |_info, painter| {
            let gl = painter.gl();
            let mut state = state.lock().unwrap();
            if state.erro.is_some() {
                return;
            }
            if state.program.is_none() {
                if let Err(e) = inicializa(gl, &mut state) {
                    eprintln!("shader NV12/OpenGL indisponivel: {e}");
                    state.erro = Some(e);
                    return;
                }
            }
            let frame = frame.lock().unwrap();
            let esperado = frame.width.saturating_mul(frame.height).saturating_mul(3) / 2;
            if frame.width == 0 || frame.height == 0 || frame.bytes.len() != esperado {
                return;
            }
            unsafe {
                if state.generation != frame.generation || state.size != (frame.width, frame.height)
                {
                    atualiza_texturas(gl, &mut state, &frame);
                }
                let program = state.program.unwrap();
                gl.use_program(Some(program));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, state.y_texture);
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, state.uv_texture);
                if let Some(s) = &state.y_sampler {
                    gl.uniform_1_i32(Some(s), 0);
                }
                if let Some(s) = &state.uv_sampler {
                    gl.uniform_1_i32(Some(s), 1);
                }
                gl.bind_vertex_array(state.vao);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                gl.bind_vertex_array(None);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.use_program(None);
            }
        });
        painter.add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        }));
    }
}

fn inicializa(gl: &glow::Context, state: &mut GlState) -> Result<(), String> {
    let es = unsafe { gl.get_parameter_string(glow::VERSION) }.contains("OpenGL ES");
    let (versao, precisao) = if es {
        ("#version 300 es\n", "precision highp float;\n")
    } else {
        ("#version 330 core\n", "")
    };
    let vert = format!(
        "{versao}{precisao}out vec2 uv;\nvoid main() {{\n  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));\n  uv = vec2(p.x, 1.0 - p.y);\n  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n}}\n"
    );
    let frag = format!(
        "{versao}{precisao}in vec2 uv;\nuniform sampler2D tex_y;\nuniform sampler2D tex_uv;\nout vec4 color;\nvoid main() {{\n  float y = (texture(tex_y, uv).r * 255.0 - 16.0) / 219.0;\n  vec2 c = (texture(tex_uv, uv).rg * 255.0 - vec2(128.0)) / 224.0;\n  float cb = c.x;\n  float cr = c.y;\n  vec3 rgb = vec3(y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb);\n  color = vec4(clamp(rgb, 0.0, 1.0), 1.0);\n}}\n"
    );
    unsafe {
        let vs = compila(gl, glow::VERTEX_SHADER, &vert)?;
        let fs = compila(gl, glow::FRAGMENT_SHADER, &frag)?;
        let program = gl.create_program()?;
        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.link_program(program);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(program) {
            let e = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(e);
        }
        let y_sampler = gl.get_uniform_location(program, "tex_y");
        let uv_sampler = gl.get_uniform_location(program, "tex_uv");
        let vao = gl.create_vertex_array()?;
        let y_texture = gl.create_texture()?;
        let uv_texture = gl.create_texture()?;
        for texture in [y_texture, uv_texture] {
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR_MIPMAP_LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        state.program = Some(program);
        state.vao = Some(vao);
        state.y_texture = Some(y_texture);
        state.uv_texture = Some(uv_texture);
        state.y_sampler = y_sampler;
        state.uv_sampler = uv_sampler;
    }
    Ok(())
}

unsafe fn compila(gl: &glow::Context, kind: u32, source: &str) -> Result<glow::Shader, String> {
    unsafe {
        let shader = gl.create_shader(kind)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let e = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            return Err(e);
        }
        Ok(shader)
    }
}

unsafe fn atualiza_texturas(gl: &glow::Context, state: &mut GlState, frame: &Frame) {
    unsafe {
        let y_size = frame.width * frame.height;
        let (y, uv) = frame.bytes.split_at(y_size);
        let realloca = state.size != (frame.width, frame.height);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.bind_texture(glow::TEXTURE_2D, state.y_texture);
        if realloca {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R8 as i32,
                frame.width as i32,
                frame.height as i32,
                0,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(y)),
            );
        } else {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                frame.width as i32,
                frame.height as i32,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(y)),
            );
        }
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.bind_texture(glow::TEXTURE_2D, state.uv_texture);
        if realloca {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RG8 as i32,
                (frame.width / 2) as i32,
                (frame.height / 2) as i32,
                0,
                glow::RG,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(uv)),
            );
        } else {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                (frame.width / 2) as i32,
                (frame.height / 2) as i32,
                glow::RG,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(uv)),
            );
        }
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        state.generation = frame.generation;
        state.size = (frame.width, frame.height);
    }
}
