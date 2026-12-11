//! The app's own model code (src/gfx/math.rs, mesh.rs, body.rs,
//! impostor.rs and, where it has them, buildings.rs, included as they are)
//! behind a few functions a web page can call.

#![allow(dead_code)]

// The aero road bike (build.sh sets lab_aero when the code has it).
#[cfg(lab_aero)]
#[path = "../../../src/gfx/aero_bike.rs"]
mod aero_bike;
// The climbing frame, built on the aero bike's code (build.sh sets
// lab_unlocks when the code has it).
#[cfg(lab_unlocks)]
#[path = "../../../src/gfx/climbing_bike.rs"]
mod climbing_bike;
#[path = "../../../src/gfx/body.rs"]
mod body;
// Farm buildings (build.sh sets lab_buildings when the code has them).
#[cfg(lab_buildings)]
#[path = "../../../src/gfx/buildings.rs"]
mod buildings;
// Walls and bales (build.sh sets lab_fields when the code has them).
#[cfg(lab_fields)]
#[path = "../../../src/gfx/fields.rs"]
mod fields;
#[path = "../../../src/gfx/impostor.rs"]
mod impostor;
// The Japanese scenery's trees and buildings (build.sh sets lab_japanese
// when the code has them).
#[cfg(lab_japanese)]
#[path = "../../../src/gfx/japanese.rs"]
mod japanese;
#[path = "../../../src/gfx/math.rs"]
mod math;
#[path = "../../../src/gfx/mesh.rs"]
mod mesh;
// The mountains beyond the distant land (build.sh sets lab_mountains when
// the code has them).
#[cfg(lab_mountains)]
#[path = "../../../src/gfx/mountains.rs"]
mod mountains;

// The club kits (build.sh sets lab_clubs when the relay's protocol crate has
// them). Its `Kit` is this stand-in, as the file only needs the fields.
#[cfg(lab_clubs)]
#[path = "../../../relay-wire/src/clubs.rs"]
mod clubs;
#[cfg(lab_clubs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kit {
    pub jersey: [u8; 3],
    pub helmet: [u8; 3],
    pub gloves: [u8; 3],
    pub socks: [u8; 3],
    pub shoes: [u8; 3],
    pub bottle: [u8; 3],
    pub frame: [u8; 3],
    pub bike: u8,
    pub club: u16,
    pub design: u8,
    pub second: [u8; 3],
    pub wheels: Option<u8>,
    pub workout: bool,
}

use math::*;
use std::cell::RefCell;

struct Lab {
    skin: Option<body::Skin>,
    /// The coarse body the app draws riders further off with, if built
    /// (`build_coarse`), posed with the full one.
    coarse: Option<body::Skin>,
    rest_inv: Option<[M4; body::BONES]>,
    /// The posed body: position, normal, colour, material (10 floats).
    body: Vec<f32>,
    body_coarse: Vec<f32>,
    /// Each vertex's jersey pattern coordinates (3 floats: along, across,
    /// and its share of the jersey colour, 0 off the jersey).
    pat: Vec<f32>,
    pat_coarse: Vec<f32>,
    bike: Vec<f32>,
    model: Vec<f32>,
    joints: Vec<f32>,
    card: Option<impostor::Atlas>,
}

thread_local! {
    static LAB: RefCell<Lab> = const { RefCell::new(Lab {
        skin: None,
        coarse: None,
        rest_inv: None,
        body: Vec::new(),
        body_coarse: Vec::new(),
        pat: Vec::new(),
        pat_coarse: Vec::new(),
        bike: Vec::new(),
        model: Vec::new(),
        joints: Vec::new(),
        card: None,
    }) };
}

/// Build the body with cells `cell` metres across (the app uses 0.01).
/// Returns the number of indices.
#[no_mangle]
pub extern "C" fn build_body(cell: f32) -> u32 {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        let skin = body::build(cell);
        let n = skin.indices.len() as u32;
        l.pat = patterns(&skin);
        l.skin = Some(skin);
        l.rest_inv = Some(body::rest_inverse());
        n
    })
}

/// Each vertex's jersey pattern coordinates, 3 floats (the app's shader
/// works them out from the rest-pose position the same way): metres along
/// the torso, across it, and the jersey's share of the vertex's colour (0
/// where it is not jersey). Builds before jersey designs have none.
fn patterns(skin: &body::Skin) -> Vec<f32> {
    let mut out = Vec::with_capacity(skin.vertices.len() / body::STRIDE * 3);
    for s in skin.vertices.chunks_exact(body::STRIDE) {
        #[cfg(lab_unlocks)]
        {
            let q = body::pattern_coords([s[0], s[1], s[2]]);
            let jersey = s[6] < 0.0 && s[7] < 0.5;
            out.extend_from_slice(&[q[0], q[1], if jersey { -s[6] } else { 0.0 }]);
        }
        #[cfg(not(lab_unlocks))]
        {
            let _ = s;
            out.extend_from_slice(&[0.0; 3]);
        }
    }
    out
}

/// Build the coarse body too (the app uses 0.03), posed along with the
/// full one. Returns the number of indices.
#[no_mangle]
pub extern "C" fn build_coarse(cell: f32) -> u32 {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        let skin = body::build(cell);
        let n = skin.indices.len() as u32;
        l.pat_coarse = patterns(&skin);
        l.coarse = Some(skin);
        n
    })
}

#[no_mangle]
pub extern "C" fn coarse_indices() -> *const u32 {
    LAB.with(|l| {
        l.borrow()
            .coarse
            .as_ref()
            .map_or(std::ptr::null(), |s| s.indices.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn coarse_vertex_count() -> u32 {
    LAB.with(|l| {
        l.borrow()
            .coarse
            .as_ref()
            .map_or(0, |s| (s.vertices.len() / body::STRIDE) as u32)
    })
}

#[no_mangle]
pub extern "C" fn coarse_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().body_coarse.as_ptr())
}

/// The jersey pattern coordinates of the full body's vertices (3 floats
/// each) and the coarse one's.
#[no_mangle]
pub extern "C" fn body_pat_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().pat.as_ptr())
}

#[no_mangle]
pub extern "C" fn coarse_pat_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().pat_coarse.as_ptr())
}

#[no_mangle]
pub extern "C" fn body_indices() -> *const u32 {
    LAB.with(|l| {
        l.borrow()
            .skin
            .as_ref()
            .map_or(std::ptr::null(), |s| s.indices.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn body_vertex_count() -> u32 {
    LAB.with(|l| {
        l.borrow()
            .skin
            .as_ref()
            .map_or(0, |s| (s.vertices.len() / body::STRIDE) as u32)
    })
}

thread_local! {
    /// Which bike `pose` builds (0 the classic, 1 the aero bike, 2 the
    /// aero bike as seen far off), and the aero bike's paint.
    static BIKE: std::cell::Cell<(u32, V3)> = const { std::cell::Cell::new((0, [0.85, 0.86, 0.88])) };
}

thread_local! {
    /// The helmet, gloves, socks and shoes `pose` dresses the rider in
    /// (linear), as the app's own kit if they are not set.
    static KIT: std::cell::Cell<[V3; 4]> = const { std::cell::Cell::new([
        [0.86, 0.86, 0.88],
        [0.022, 0.022, 0.026],
        [0.82, 0.82, 0.82],
        [0.86, 0.86, 0.87],
    ]) };
    /// The club list as JSON, for the page.
    static CLUBS_JSON: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Colour slot 1 helmet, 2 gloves, 3 socks, 4 shoes (linear) for the
/// rider `pose` builds. Releases before kit colours ignore it.
#[no_mangle]
pub extern "C" fn set_kit(slot: u32, r: f32, g: f32, b: f32) {
    if (1..=4).contains(&slot) {
        KIT.with(|k| {
            let mut v = k.get();
            v[slot as usize - 1] = [r, g, b];
            k.set(v);
        });
    }
}

/// Build the club kits as JSON (sRGB bytes) for the page: returns the byte
/// count, 0 if this build has no club kits; the text is at `clubs_json_ptr`.
#[no_mangle]
pub extern "C" fn clubs_json() -> u32 {
    #[cfg(lab_clubs)]
    {
        let rgb = |c: [u8; 3]| format!("[{},{},{}]", c[0], c[1], c[2]);
        let items: Vec<String> = clubs::CLUBS
            .iter()
            .map(|c| {
                format!(
                    "{{\"id\":{},\"name\":\"{}\",\"short\":\"{}\",\"jersey\":{},\"helmet\":{},\"gloves\":{},\"socks\":{},\"shoes\":{},\"bottle\":{},\"frame\":{}}}",
                    c.id, c.name, c.short, rgb(c.jersey), rgb(c.helmet), rgb(c.gloves),
                    rgb(c.socks), rgb(c.shoes), rgb(c.bottle), rgb(c.frame)
                )
            })
            .collect();
        let json = format!("[{}]", items.join(","));
        CLUBS_JSON.with(|j| *j.borrow_mut() = json.clone());
        return json.len() as u32;
    }
    #[allow(unreachable_code)]
    0
}

#[no_mangle]
pub extern "C" fn clubs_json_ptr() -> *const u8 {
    CLUBS_JSON.with(|j| j.borrow().as_ptr())
}

/// Choose the bike `pose` builds: 0 the classic bike, 1 the aero bike, 2
/// the aero bike's lighter model for riders far off; its frame painted
/// `r`, `g`, `b` (linear). Returns whether this build has that bike.
#[no_mangle]
pub extern "C" fn set_bike(kind: u32, r: f32, g: f32, b: f32) -> u32 {
    BIKE.with(|c| c.set((kind, [r, g, b])));
    u32::from(kind == 0 || cfg!(lab_aero))
}

thread_local! {
    /// The frame (0 classic, 1 aero, 2 climbing), wheel set (the app's
    /// catalogue ids) and whether the lighter far-off model, if chosen
    /// (`set_bike_look`); it overrides `set_bike`, except for the paint.
    static LOOK: std::cell::Cell<Option<(u32, u32, bool)>> = const { std::cell::Cell::new(None) };
}

/// Choose the bike by frame and wheels: `frame` 0 classic, 1 aero, 2
/// climbing; `wheels` 0 shallow alloy, 1 30 mm carbon, 2 deep, 3 climbing;
/// `far` for the far-off model. A `frame` above 2 goes back to `set_bike`'s
/// choice. Returns whether this build has them.
#[no_mangle]
pub extern "C" fn set_bike_look(frame: u32, wheels: u32, far: u32) -> u32 {
    LOOK.with(|c| c.set((frame <= 2).then_some((frame, wheels, far != 0))));
    u32::from(cfg!(lab_unlocks))
}

/// The triangles in the bike of `set_bike_look`'s kind, at the lab's pose.
#[no_mangle]
pub extern "C" fn bike_triangles(frame: u32, wheels: u32, far: u32) -> u32 {
    #[cfg(lab_unlocks)]
    {
        let p = mesh::RiderPose {
            pos: [0.0; 3],
            fwd: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            right: [0.0, 0.0, 1.0],
            crank: 1.0,
            wheel: 0.0,
            jersey: [0.8, 0.3, 0.1],
            stand: 0.0,
            tuck: 0.0,
            effort: 1.0,
            time: 0.0,
        };
        let j = mesh::joints(&p);
        return (look_bike(&p, &j, [0.85, 0.86, 0.88], frame, wheels, far != 0).len() / 30) as u32;
    }
    #[allow(unreachable_code)]
    {
        let _ = (frame, wheels, far);
        0
    }
}

/// The bike for a frame and wheel set, as `set_bike_look` says.
#[cfg(lab_unlocks)]
fn look_bike(
    p: &mesh::RiderPose,
    j: &mesh::Joints,
    paint: V3,
    frame: u32,
    wheels: u32,
    far: bool,
) -> Vec<f32> {
    let set = aero_bike::Wheels::from_id(wheels as u8);
    match frame {
        0 => {
            // The classic bike's own wheels are the shallow alloy.
            let mut v = mesh::bike_with_wheels(p, j, [0.78; 3], wheels == 0).v;
            if wheels != 0 {
                v.extend(aero_bike::wheels_only(p, j, far, set).v);
            }
            v
        }
        f => {
            let model = if f == 2 {
                aero_bike::Model::Climbing
            } else {
                aero_bike::Model::Aero
            };
            aero_bike::bike(p, j, paint, far, model, set).v
        }
    }
}

/// Pose the rider and the bike. `lean` and `grade` are in degrees.
/// Afterwards `body_ptr` holds the bent body (10 floats a vertex, in the
/// same order as the indices refer to) and `bike_ptr`/`bike_len` the bike
/// (10 floats a vertex, plain triangles).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pose(
    crank: f32,
    stand: f32,
    tuck: f32,
    lean: f32,
    grade: f32,
    effort: f32,
    time: f32,
    r: f32,
    g: f32,
    b: f32,
) {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        let slope = (grade / 100.0).atan();
        let fwd = [slope.cos(), slope.sin(), 0.0];
        let flat_right = [0.0, 0.0, 1.0];
        let flat_up = cross(flat_right, fwd);
        let (ls, lc) = lean.to_radians().sin_cos();
        let up = add(scale(flat_up, lc), scale(flat_right, ls));
        let right = sub(scale(flat_right, lc), scale(flat_up, ls));
        let jersey = [r, g, b];
        let p = mesh::RiderPose {
            pos: [0.0; 3],
            fwd,
            up,
            right,
            crank,
            wheel: crank * 2.4,
            jersey,
            stand,
            tuck,
            effort,
            time,
        };
        let j = mesh::joints(&p);
        l.bike = match BIKE.with(|b| b.get()) {
            #[cfg(lab_unlocks)]
            (_, paint) if LOOK.with(|c| c.get()).is_some() => {
                let (f, w, far) = LOOK.with(|c| c.get()).unwrap_or_default();
                look_bike(&p, &j, paint, f, w, far)
            }
            #[cfg(lab_aero)]
            (kind @ 1..=2, paint) => aero_bike::aero_bike(&p, &j, paint, kind == 2).v,
            _ => mesh::bike(&p, &j).v,
        };
        l.joints.clear();
        for v in [j.hips, j.shoulders, j.head]
            .iter()
            .chain(&j.hip)
            .chain(&j.knee)
            .chain(&j.ankle)
            .chain(&j.shoulder)
            .chain(&j.elbow)
            .chain(&j.wrist)
        {
            l.joints.extend_from_slice(v);
        }
        let (Some(skin), Some(rest_inv)) = (l.skin.as_ref(), l.rest_inv.as_ref()) else {
            return;
        };
        let m = body::skinning(rest_inv, &j);
        let out = bend(skin, &m, jersey);
        let coarse = l.coarse.as_ref().map(|c| bend(c, &m, jersey));
        l.body = out;
        if let Some(c) = coarse {
            l.body_coarse = c;
        }
    })
}

/// A body bent to the pose whose bones are `m`: position, normal, colour
/// and material, 10 floats a vertex.
fn bend(skin: &body::Skin, m: &[M4; body::BONES], jersey: V3) -> Vec<f32> {
    let [r, g, b] = jersey;
    let n = skin.vertices.len() / body::STRIDE;
    let mut out = Vec::with_capacity(n * 10);
    for s in skin.vertices.chunks_exact(body::STRIDE) {
        let mut pp = [0.0f32; 3];
        let mut nn = [0.0f32; 3];
        for k in 0..4 {
            let w = s[14 + k];
            if w == 0.0 {
                continue;
            }
            let mm = &m[s[10 + k] as usize];
            let tp = transform(mm, [s[0], s[1], s[2], 1.0]);
            let tn = transform(mm, [s[3], s[4], s[5], 0.0]);
            pp = add(pp, scale([tp[0], tp[1], tp[2]], w));
            nn = add(nn, scale([tn[0], tn[1], tn[2]], w));
        }
        let nn = norm(nn);
        // Kit colours (here the jersey chosen, the rest as they come).
        #[cfg(lab_kit)]
        let c = {
            let mut kit = body::DEFAULT_KIT;
            kit[0] = [r, g, b];
            kit[1..5].copy_from_slice(&KIT.with(|k| k.get()));
            body::kit_colour([s[6], s[7], s[8]], &kit)
        };
        // Releases before kit colours: negative colours are shares of
        // the jersey.
        #[cfg(not(lab_kit))]
        let c = if s[6] < 0.0 {
            [-s[6] * r, -s[7] * g, -s[8] * b]
        } else {
            [s[6], s[7], s[8]]
        };
        out.extend_from_slice(&[
            pp[0], pp[1], pp[2], nn[0], nn[1], nn[2], c[0], c[1], c[2], s[9],
        ]);
    }
    out
}

#[no_mangle]
pub extern "C" fn body_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().body.as_ptr())
}

#[no_mangle]
pub extern "C" fn bike_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().bike.as_ptr())
}

#[no_mangle]
pub extern "C" fn bike_len() -> u32 {
    LAB.with(|l| l.borrow().bike.len() as u32)
}

/// Joint positions (hips, shoulders, head, then hip, knee, ankle, shoulder,
/// elbow, wrist for each side), 3 floats each.
#[no_mangle]
pub extern "C" fn joints_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().joints.as_ptr())
}

/// Build one of the scenery models: 0 pine, 1 broadleaf, 2 birch, 3 bush,
/// 4 rock, 5 house, 6 far pine, 7 far broadleaf, 11 barn, 12 shed,
/// 13 two-storey house, 14 oak, 15 maple, 16 a piece of stone wall,
/// 17 a bale, 18 cherry, 19 Japanese maple, 20 Japanese cedar, 21 black
/// pine, 22 thatched farmhouse, 23 shrine gate, 24 stone lantern, 25
/// pagoda, 26 a row of tea. Returns
/// the float count.
#[no_mangle]
pub extern "C" fn model(kind: u32) -> u32 {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        let m = match kind {
            0 => mesh::pine(),
            1 => mesh::broadleaf(),
            2 => mesh::birch(),
            3 => mesh::bush(),
            4 => mesh::rock(),
            #[cfg(lab_buildings)]
            5 => buildings::farmhouse(),
            #[cfg(not(lab_buildings))]
            5 => mesh::house(),
            6 => mesh::pine_far(),
            7 => mesh::broadleaf_far(),
            // Middle-distance trees, which releases before 1.6.8 drew (build.sh
            // sets lab_mid when the released code still has them).
            #[cfg(lab_mid)]
            8 => mesh::pine_mid(),
            #[cfg(lab_mid)]
            9 => mesh::broadleaf_mid(),
            #[cfg(lab_mid)]
            10 => mesh::birch_mid(),
            #[cfg(not(lab_mid))]
            8 => mesh::pine(),
            #[cfg(not(lab_mid))]
            9 => mesh::broadleaf(),
            #[cfg(lab_buildings)]
            11 => buildings::barn(),
            #[cfg(lab_buildings)]
            12 => buildings::shed(),
            #[cfg(lab_buildings)]
            13 => buildings::townhouse(),
            #[cfg(not(lab_buildings))]
            11..=13 => mesh::house(),
            #[cfg(lab_oak)]
            14 => mesh::oak(),
            #[cfg(lab_oak)]
            15 => mesh::maple(),
            #[cfg(lab_fields)]
            16 => fields::stone_wall(),
            #[cfg(lab_fields)]
            17 => fields::hay_bale(),
            #[cfg(lab_japanese)]
            18 => japanese::sakura(),
            #[cfg(lab_japanese)]
            19 => japanese::momiji(),
            #[cfg(lab_japanese)]
            20 => japanese::sugi(),
            #[cfg(lab_japanese)]
            21 => japanese::kuromatsu(),
            #[cfg(lab_japanese)]
            22 => japanese::minka(),
            #[cfg(lab_japanese)]
            23 => japanese::torii(),
            #[cfg(lab_japanese)]
            24 => japanese::toro(),
            #[cfg(lab_japanese)]
            25 => japanese::pagoda(),
            #[cfg(lab_japanese)]
            26 => japanese::tea_row(),
            // The far wall; releases without one show the full wall.
            #[cfg(all(lab_fields, lab_wall_far))]
            27 => fields::stone_wall_far(),
            #[cfg(all(lab_fields, not(lab_wall_far)))]
            27 => fields::stone_wall(),
            _ => mesh::birch(),
        };
        l.model = m.v;
        l.model.len() as u32
    })
}

/// Build grass tuft variant `kind` (0..4, as the app's meadow uses them):
/// position and colour, 6 floats a vertex. Returns the float count; the
/// floats are at `model_ptr`.
#[no_mangle]
pub extern "C" fn grass(kind: u32) -> u32 {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        l.model = match kind {
            0 => mesh::grass_tuft(6, 0, false, 1),
            1 => mesh::grass_tuft(7, 0, false, 2),
            2 => mesh::grass_tuft(5, 0, true, 3),
            3 => mesh::grass_tuft(4, 2, false, 4),
            // The sparse ring's tufts.
            4 => mesh::grass_tuft(4, 0, false, 5),
            _ => mesh::grass_tuft(5, 0, true, 6),
        };
        l.model.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn model_ptr() -> *const f32 {
    LAB.with(|l| l.borrow().model.as_ptr())
}

/// Make the card pictures of tree `kind` (0 pine, 1 broadleaf, 2 birch,
/// 3 oak, 4 maple, 5 cherry, 6 Japanese maple, 7 cedar, 8 black pine) as
/// the app does (`impostor::bake`). Returns the number of mipmap levels;
/// `card_size`, `card_albedo`, `card_normal` and `card_depth` give each.
#[no_mangle]
pub extern "C" fn card_bake(kind: u32) -> u32 {
    LAB.with(|l| {
        let mut l = l.borrow_mut();
        let m = match kind {
            0 => mesh::pine(),
            1 => mesh::broadleaf(),
            #[cfg(lab_oak)]
            3 => mesh::oak(),
            #[cfg(lab_oak)]
            4 => mesh::maple(),
            #[cfg(lab_japanese)]
            5 => japanese::sakura(),
            #[cfg(lab_japanese)]
            6 => japanese::momiji(),
            #[cfg(lab_japanese)]
            7 => japanese::sugi(),
            #[cfg(lab_japanese)]
            8 => japanese::kuromatsu(),
            _ => mesh::birch(),
        };
        let a = impostor::bake(&m.v);
        let n = a.levels.len() as u32;
        l.card = Some(a);
        n
    })
}

fn card_level<T>(level: u32, f: impl Fn(&impostor::Level) -> T, none: T) -> T {
    LAB.with(|l| {
        let l = l.borrow();
        l.card
            .as_ref()
            .and_then(|a| a.levels.get(level as usize))
            .map(f)
            .unwrap_or(none)
    })
}

#[no_mangle]
pub extern "C" fn card_size(level: u32) -> u32 {
    card_level(level, |l| l.size as u32, 0)
}

#[no_mangle]
pub extern "C" fn card_albedo(level: u32) -> *const u8 {
    card_level(level, |l| l.albedo.as_ptr(), std::ptr::null())
}

#[no_mangle]
pub extern "C" fn card_normal(level: u32) -> *const u8 {
    card_level(level, |l| l.normal.as_ptr(), std::ptr::null())
}

#[no_mangle]
pub extern "C" fn card_depth(level: u32) -> *const u8 {
    card_level(level, |l| l.depth.as_ptr(), std::ptr::null())
}

// ---- mountains --------------------------------------------------------

#[cfg(lab_mountains)]
thread_local! {
    /// The land under the mesh's vertices (height, forest), then the
    /// distant land's normals along its edge (3 floats each); the mesh.
    static MOUNTAINS: RefCell<(Vec<f32>, Vec<f32>, Vec<u32>)> = const { RefCell::new((Vec::new(), Vec::new(), Vec::new())) };
}

/// Room for the mountains' input: `floats` floats, filled by the page.
#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_input(floats: u32) -> *mut f32 {
    MOUNTAINS.with(|m| {
        let mut m = m.borrow_mut();
        m.0 = vec![0.0; floats as usize];
        m.0.as_mut_ptr()
    })
}

/// The app's mountain mesh (`mountains::build`) beyond a distant land
/// `half` metres from its centre to its edge with `cells` cells along a
/// side, from the input. Returns the number of floats.
#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_build(kind: u32, min_ele: f64, max_ele: f64, water: f64, snow: f64, half: f64, cells: u32) -> u32 {
    use mountains::*;
    let p = Params {
        kind: match kind {
            1 => Kind::Lake,
            2 => Kind::Alpine,
            3 => Kind::Coast,
            // Japan's mountains, in code that has them (build.sh sets
            // lab_volcano).
            #[cfg(lab_volcano)]
            4 => Kind::Japan,
            _ => Kind::Hills,
        },
        seed: 0,
        min_ele,
        max_ele,
        water: if water.is_nan() { None } else { Some(water) },
        snow,
        // The volcano's heights come with the land the page is given.
        #[cfg(lab_volcano)]
        volcano: None,
    };
    let seam = seam(half, cells as usize);
    let pts = points(&seam);
    MOUNTAINS.with(|m| {
        let mut m = m.borrow_mut();
        let ground: Vec<Ground> = (0..pts.len())
            .map(|i| Ground { h: m.0[2 * i] as f64, forest: m.0[2 * i + 1] as f64 })
            .collect();
        let at = 2 * pts.len();
        let edge: Vec<[f32; 3]> = (0..seam.len()).map(|j| [m.0[at + 3 * j], m.0[at + 3 * j + 1], m.0[at + 3 * j + 2]]).collect();
        m.1 = build(&p, &pts, &ground, &edge);
        m.2 = indices(seam.len());
        m.1.len() as u32
    })
}

#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_ptr() -> *const f32 {
    MOUNTAINS.with(|m| m.borrow().1.as_ptr())
}

#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_indices() -> *const u32 {
    MOUNTAINS.with(|m| m.borrow().2.as_ptr())
}

#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_index_count() -> u32 {
    MOUNTAINS.with(|m| m.borrow().2.len() as u32)
}

#[cfg(lab_mountains)]
#[no_mangle]
pub extern "C" fn mountains_stride() -> u32 {
    mountains::STRIDE as u32
}

thread_local! {
    static NOISE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// The app's noise texture (`noise_values` in src/gfx/mod.rs, the same
/// splitmix64 of each texel's index): `size` by `size` bytes.
#[no_mangle]
pub extern "C" fn noise_texture(size: u32) -> *const u8 {
    NOISE.with(|n| {
        let mut n = n.borrow_mut();
        *n = (0..(size as u64) * (size as u64))
            .map(|i| {
                let mut z = i.wrapping_add(0x9e37_79b9_7f4a_7c15);
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                ((z ^ (z >> 31)) >> 56) as u8
            })
            .collect();
        n.as_ptr()
    })
}
