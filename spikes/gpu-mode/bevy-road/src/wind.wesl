// Wind for trees and grass: Bevy's own mesh vertex shaders with the
// world position pushed downwind. One file serves the main pass and the
// prepass (depth, motion vectors, deferred G-buffer and shadows).

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex};

// The clock: Bevy's globals uniform. The main pass has it at binding 11 of
// the view group, the prepass (and shadows) at binding 1.
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::globals;
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: bevy_render::globals::Globals;

struct Wind {
    // x strength, y mode (0 tree: sway grows with model height, 1 grass:
    // with uv.y along the blade), zw unused.
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: Wind;

fn weight(v: UncompressedVertex) -> f32 {
    var w = 0.0;
    if (wind.params.y < 0.5) {
        let h = max(v.position.y, 0.0);
        w = h * h * 0.004;
    } else {
        @if(VERTEX_UVS_A) {
            w = v.uv.y * v.uv.y * 0.3;
        }
    }
    return w * wind.params.x;
}

fn sway(p: vec3<f32>, w: f32, t: f32) -> vec3<f32> {
    let dir = vec2<f32>(0.8, 0.6);
    let along = dot(p.xz, dir);
    let gust = (sin(along * 0.11 - t * 1.7) * 0.5 + 0.5) * 0.65 + 0.35;
    let flutter = sin(t * 2.3 + p.x * 0.7 + p.z * 0.9) * 0.15;
    let s = (gust + flutter) * w;
    return vec3<f32>(dir.x * s, -abs(s) * 0.15, dir.y * s);
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let base = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.world_position = vec4<f32>(base.xyz + sway(base.xyz, weight(v), globals.time), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    @if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vertex_in.instance_index);
    @if(VERTEX_UVS_A)
    out.uv = v.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = v.uv_b;
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, v.tangent, vertex_in.instance_index);
    @if(VERTEX_COLORS)
    out.color = v.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let w = weight(v);
    let base = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.world_position = vec4<f32>(base.xyz + sway(base.xyz, w, globals.time), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = v.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = v.uv_b;
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
        @if(VERTEX_NORMALS)
        out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vertex_in.instance_index);
        @if(VERTEX_TANGENTS)
        out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, v.tangent, vertex_in.instance_index);
    }
    @if(VERTEX_COLORS)
    out.color = v.color;
    @if(MOTION_VECTOR_PREPASS) {
        let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
        let pb = mesh_functions::mesh_position_local_to_world(prev_model, vec4<f32>(v.position, 1.0));
        out.previous_world_position = vec4<f32>(pb.xyz + sway(pb.xyz, w, globals.time - globals.delta_time), 1.0);
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);
    return out;
}
