//! A small 3D view of your rider on the bike, on their own (Settings ›
//! Profile): no world around them, a soft studio light, turning when
//! dragged, so you see the kit and bike while choosing their colours.
//! After the preview in the redesign contributed by petiole-burst.

use super::*;
use crate::world::Look;

/// What the preview shows (colours in sRGB).
#[derive(Debug, Clone, Copy)]
pub struct Preview {
    pub jersey: [u8; 3],
    /// Helmet, gloves, socks and shoes.
    pub kit: [[u8; 3]; 4],
    /// The frame, painted `paint` (the classic bike is not painted).
    pub bike: Bike,
    pub paint: [u8; 3],
    /// The jersey's design and second colour, and the wheels.
    pub look: Look,
    pub bottle: [u8; 3],
    /// Angle round the rider: 0 from their right side, growing towards
    /// the front.
    pub yaw: f32,
    /// Seconds, for pedalling and breathing.
    pub time: f64,
}

/// One frame of the preview, worked out on the computer.
pub(super) struct PreviewFrame {
    vp: M4,
    cam: V3,
    bike: Vec<f32>,
    bones: [M4; body::BONES],
    kit: body::Kit,
}

/// The studio light: a warm key from above and in front, a cool fill, a
/// sky-and-floor ambient and a rim; no shadows or fog. (Its vertex shader
/// for the bike; the body uses the skinned one, which fills in the kit.)
pub(super) const PREVIEW_OBJ_VS: &str = r#"
in vec3 a_pos;
in vec3 a_nrm;
in vec3 a_col;
in float a_mat;
uniform mat4 u_vp;
out vec3 v_pos;
out vec3 v_nrm;
out vec3 v_col;
out float v_mat;
out float v_h;
out vec3 v_pat;
void main() {
    v_pat = vec3(0.0);
    v_pos = a_pos;
    v_nrm = a_nrm;
    v_col = a_col;
    v_mat = a_mat;
    v_h = 0.5;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

pub(super) const PREVIEW_FS: &str = r#"
in vec3 v_pos;
in vec3 v_nrm;
in vec3 v_col;
in float v_mat;
in float v_h;
in vec3 v_pat;
uniform vec3 u_cam;
uniform vec3 u_kit[7];
out vec4 frag;
void main() {
    vec3 albedo = v_col;
    // The jersey's design, as the road draws it (`JERSEY_PATTERN`).
    if (v_pat.z > 0.0 && u_kit[6].x > 0.5) {
        albedo = v_pat.z * mix(u_kit[0], u_kit[5], jersey_mask(u_kit[6].x, v_pat.xy));
    }
    vec3 n = normalize(v_nrm);
    vec3 v = normalize(u_cam - v_pos);
    if (dot(n, v) < 0.0) n = -n;
    vec3 key = normalize(vec3(0.45, 0.85, 0.35));
    vec3 fill = normalize(vec3(-0.6, 0.35, -0.5));
    float d = max(dot(n, key), 0.0);
    float f = max(dot(n, fill), 0.0);
    float hemi = 0.5 + 0.5 * n.y;
    bool gloss = abs(v_mat - 3.0) < 0.5;
    bool skin = abs(v_mat - 6.0) < 0.5;
    vec3 light = vec3(1.0, 0.96, 0.9) * d * 1.7
        + vec3(0.55, 0.62, 0.78) * f * 0.5
        + mix(vec3(0.14, 0.13, 0.12), vec3(0.4, 0.44, 0.52), hemi);
    vec3 col = albedo * light;
    // Light scattered under the skin softens its shadow side.
    if (skin) col += albedo * vec3(0.18, 0.06, 0.03) * (1.0 - d);
    float facing = max(dot(n, v), 0.0);
    col += pow(1.0 - facing, 3.0) * 0.16 * vec3(0.8, 0.86, 1.0);
    vec3 h = normalize(key + v);
    float shine = gloss ? 90.0 : (skin ? 20.0 : 10.0);
    col += pow(max(dot(n, h), 0.0), shine) * (gloss ? 0.7 : 0.05) * d;
    // Gloss paint reflects a soft studio sky.
    if (gloss) col += mix(vec3(0.05), vec3(0.45, 0.5, 0.58), hemi) * 0.35 * pow(1.0 - facing, 2.0);
    // Lamps glow.
    if (abs(v_mat - 2.0) < 0.5) col = col * 0.4 + albedo * 1.6;
    col = col / (1.0 + 0.12 * col);
    frag = vec4(pow(col, vec3(1.0 / 2.2)), 1.0);
}
"#;

/// Puts the smooth, multisampled preview on the screen, its edges blending
/// into the card behind it.
const PREVIEW_COPY_VS: &str = r#"
out vec2 v_uv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const PREVIEW_COPY_FS: &str = r#"
in vec2 v_uv;
uniform sampler2D u_tex;
out vec4 frag;
void main() {
    frag = texture(u_tex, v_uv);
}
"#;

/// Where the preview is drawn first: multisampled, so thin spokes and edges
/// come out smooth (the window itself may not be), then resolved into a
/// texture that goes on the screen.
pub(super) struct PreviewTarget {
    w: i32,
    h: i32,
    ms_fbo: glow::Framebuffer,
    ms_color: glow::Renderbuffer,
    ms_depth: glow::Renderbuffer,
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    vao: glow::VertexArray,
}

impl PreviewTarget {
    unsafe fn new(gl: &glow::Context, w: i32, h: i32) -> Result<PreviewTarget, String> {
        unsafe {
            let samples = 8.min(gl.get_parameter_i32(glow::MAX_SAMPLES).max(1));
            let ms_color = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(ms_color));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, glow::RGBA8, w, h);
            let ms_depth = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(ms_depth));
            gl.renderbuffer_storage_multisample(
                glow::RENDERBUFFER,
                samples,
                glow::DEPTH_COMPONENT24,
                w,
                h,
            );
            let ms_fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ms_fbo));
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(ms_color),
            );
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::DEPTH_ATTACHMENT,
                glow::RENDERBUFFER,
                Some(ms_depth),
            );
            let ok = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            let tex = GlState::texture(
                gl,
                w,
                h,
                glow::RGBA8,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::LINEAR,
            )?;
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            let ok =
                ok && gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            let vao = gl.create_vertex_array()?;
            let t = PreviewTarget {
                w,
                h,
                ms_fbo,
                ms_color,
                ms_depth,
                fbo,
                tex,
                vao,
            };
            if !ok {
                t.delete(gl);
                return Err("the preview's render target is not supported".into());
            }
            Ok(t)
        }
    }

    unsafe fn delete(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.ms_fbo);
            gl.delete_renderbuffer(self.ms_color);
            gl.delete_renderbuffer(self.ms_depth);
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.tex);
            gl.delete_vertex_array(self.vao);
        }
    }
}

impl GpuWorld {
    /// Draw the preview into `rect`.
    pub fn draw_preview(&mut self, painter: &egui::Painter, rect: Rect, look: &Preview) {
        let s = |c: [u8; 3]| srgb(c[0], c[1], c[2]);
        // The rider at the origin, pedalling gently.
        let crank = (look.time * 1.6) as f32 % std::f32::consts::TAU;
        let jersey = s(look.jersey);
        let pose = mesh::RiderPose {
            pos: [0.0; 3],
            fwd: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            right: [0.0, 0.0, 1.0],
            crank,
            wheel: crank * 2.6,
            jersey,
            stand: 0.0,
            tuck: 0.0,
            effort: 0.6,
            time: (look.time % 3600.0) as f32,
        };
        let joints = mesh::joints(&pose);
        let mut bike = Vec::new();
        let model = match look.bike {
            Bike::Aero => Some(aero_bike::Model::Aero),
            Bike::Climbing => Some(aero_bike::Model::Climbing),
            Bike::Classic => None,
        };
        let wheels = aero_bike::Wheels::ridden(look.look.wheels, model);
        match model {
            Some(model) => {
                let pieces = self.aero_pieces(look.bottle, model, wheels);
                pieces[0].place(&pose, &joints, s(look.paint), &mut bike);
            }
            None if wheels == aero_bike::Wheels::Alloy => {
                bike = mesh::bike_with(&pose, &joints, s(look.bottle)).v
            }
            None => {
                bike = mesh::bike_with_wheels(&pose, &joints, s(look.bottle), false).v;
                let pieces = self.aero_pieces(look.bottle, aero_bike::Model::Aero, wheels);
                pieces[0].place_wheels(&pose, &joints, &mut bike);
            }
        }
        let mut kit = body::DEFAULT_KIT;
        kit[body::JERSEY] = jersey;
        kit[body::SECOND] = s(look.look.second);
        kit[body::DESIGN] = [f32::from(look.look.design), 0.0, 0.0];
        for (slot, c) in look.kit.iter().enumerate() {
            kit[slot + 1] = s(*c);
        }
        // A camera going round the middle of rider and bike.
        // Far enough that rider and bike fit whichever way they face.
        let centre = [0.05, 0.76, 0.0];
        let dist = 4.4;
        let (sy, cy) = look.yaw.sin_cos();
        let cam = add(centre, [sy * dist, 0.5, cy * dist]);
        let view = look_at(cam, centre, [0.0, 1.0, 0.0]);
        let aspect = rect.width() / rect.height().max(1.0);
        let vp = mul(&perspective(0.5, aspect, 0.1, 50.0), &view);
        let frame = Arc::new(PreviewFrame {
            vp,
            cam,
            bike,
            bones: body::skinning(&self.rest_inverse, &joints),
            kit,
        });
        let state = self.gl.clone();
        let cb = egui_glow::CallbackFn::new(move |info, p| {
            if let Ok(mut st) = state.lock() {
                st.paint_preview(p.gl(), &info, &frame);
            }
        });
        painter.add(egui::PaintCallback {
            rect,
            callback: Arc::new(cb),
        });
    }

    /// The aero bike's pieces for this bottle colour: the full bike, and the
    /// lighter one other riders ride. Every frame and wheels pair is built
    /// the first time (about 8 ms for all 16, 15 MB), so a rider turning up
    /// on a pair nobody has ridden yet cannot hitch a frame. The frame is
    /// painted as it is placed.
    pub(super) fn aero_pieces(
        &mut self,
        bottle: [u8; 3],
        model: aero_bike::Model,
        wheels: aero_bike::Wheels,
    ) -> &[aero_bike::Pieces; 2] {
        if self.aero.as_ref().is_none_or(|a| a.0 != bottle) {
            let linear = srgb(bottle[0], bottle[1], bottle[2]);
            let all = aero_bike::Model::ALL
                .into_iter()
                .flat_map(|m| aero_bike::Wheels::ALL.into_iter().map(move |w| (m, w)))
                .map(|(m, w)| {
                    let pair = [
                        aero_bike::Pieces::with(linear, false, m, w),
                        aero_bike::Pieces::with(linear, true, m, w),
                    ];
                    ((m, w), pair)
                })
                .collect();
            self.aero = Some((bottle, all));
        }
        &self.aero.as_ref().unwrap().1[&(model, wheels)]
    }
}

impl GlState {
    /// Draw the preview where egui has put it (the viewport and scissor are
    /// already set to it), over the card behind it.
    pub(super) fn paint_preview(
        &mut self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        f: &PreviewFrame,
    ) {
        if self.error.is_some() {
            return;
        }
        unsafe {
            // Where egui is drawing, noted before making the target below
            // (which leaves its own framebuffer bound).
            let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            if !self.ready {
                if let Err(e) = self.init(gl) {
                    self.error = Some(e);
                    return;
                }
                self.ready = true;
            }
            if !self.skin_tried {
                if let Some(skin) = SKIN.get() {
                    self.skin_tried = true;
                    self.skin = Self::upload_skin(gl, skin).ok();
                }
            }
            if !self.programs.contains_key("preview_obj") {
                let attribs = ["a_pos", "a_nrm", "a_col", "a_mat"];
                let skinned = ["a_pos", "a_nrm", "a_col", "a_mat", "a_bones", "a_weights"];
                if let Err(e) = self
                    .compile(
                        gl,
                        "preview_obj",
                        &[PREVIEW_OBJ_VS],
                        &[shaders::JERSEY_MASK, PREVIEW_FS],
                        &attribs,
                    )
                    .and_then(|_| {
                        self.compile(
                            gl,
                            "preview_skin",
                            &[shaders::SKINNED_VS],
                            &[shaders::JERSEY_MASK, PREVIEW_FS],
                            &skinned,
                        )
                    })
                    .and_then(|_| {
                        self.compile(
                            gl,
                            "preview_copy",
                            &[PREVIEW_COPY_VS],
                            &[PREVIEW_COPY_FS],
                            &[],
                        )
                    })
                {
                    self.error = Some(e);
                    return;
                }
            }
            // The bike, made afresh each frame (its wheels and cranks turn).
            match &self.preview_bike {
                Some(b) => {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.bike), glow::DYNAMIC_DRAW);
                }
                None => match Self::buffers(
                    gl,
                    &[(3, 0), (3, 3), (3, 6), (1, 9)],
                    mesh::VERTEX_STRIDE as i32,
                    &f.bike,
                    None,
                ) {
                    Ok(b) => self.preview_bike = Some(b),
                    Err(e) => {
                        self.error = Some(e);
                        return;
                    }
                },
            }
            let count = (f.bike.len() / mesh::VERTEX_STRIDE) as i32;

            // Into the multisampled target, the size of the preview on the
            // screen in pixels.
            // The whole preview in pixels, even where it runs off the window
            // as the page scrolls (egui's own viewport stops at the window's
            // edge, which would squeeze the picture into what is left); the
            // scissor egui has set keeps it to the part that shows.
            let ppp = info.pixels_per_point;
            let r = info.viewport;
            let left = (r.min.x * ppp).round() as i32;
            let top = (r.min.y * ppp).round() as i32;
            let (w, h) = (
                (((r.max.x * ppp).round() as i32) - left).max(1),
                (((r.max.y * ppp).round() as i32) - top).max(1),
            );
            let from_bottom = info.screen_size_px[1] as i32 - top - h;
            if self
                .preview_target
                .as_ref()
                .is_none_or(|t| (t.w, t.h) != (w, h))
            {
                if let Some(t) = self.preview_target.take() {
                    t.delete(gl);
                }
                match PreviewTarget::new(gl, w, h) {
                    Ok(t) => self.preview_target = Some(t),
                    Err(e) => {
                        gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
                        self.error = Some(e);
                        return;
                    }
                }
            }
            let (ms_fbo, fbo, tex, vao) = {
                let t = self.preview_target.as_ref().unwrap();
                (t.ms_fbo, t.fbo, t.tex, t.vao)
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ms_fbo));
            gl.viewport(0, 0, w, h);
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);

            let p = self.programs.get_mut("preview_obj").unwrap();
            gl.use_program(Some(p.id));
            p.m4(gl, "u_vp", &f.vp);
            p.v3(gl, "u_cam", f.cam);
            if let Some(b) = &self.preview_bike {
                gl.bind_vertex_array(Some(b.vao));
                gl.draw_arrays(glow::TRIANGLES, 0, count);
            }
            if let Some((vao, n)) = self.skin.as_ref().map(|b| (b.vao, b.count)) {
                let p = self.programs.get_mut("preview_skin").unwrap();
                gl.use_program(Some(p.id));
                p.m4(gl, "u_vp", &f.vp);
                p.v3(gl, "u_cam", f.cam);
                let flat: Vec<f32> = f.bones.iter().flatten().copied().collect();
                gl.uniform_matrix_4_f32_slice(p.loc(gl, "u_bones"), false, &flat);
                let colours: Vec<f32> = f.kit.iter().flatten().copied().collect();
                gl.uniform_3_f32_slice(p.loc(gl, "u_kit"), &colours);
                gl.bind_vertex_array(Some(vao));
                gl.draw_elements(glow::TRIANGLES, n, glow::UNSIGNED_INT, 0);
            }
            // Resolve the samples, then lay the picture on the screen where
            // egui put the preview (its edges blending into the card).
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(ms_fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fbo));
            gl.blit_framebuffer(
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
            gl.viewport(left, from_bottom, w, h);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            let p = self.programs.get_mut("preview_copy").unwrap();
            gl.use_program(Some(p.id));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.uniform_1_i32(p.loc(gl, "u_tex"), 0);
            gl.bind_vertex_array(Some(vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            // Back as egui left it.
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}
