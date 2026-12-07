//! Draws the simulation: terrain, sea, sky, units and effects, in any of the three views.

pub mod camera;
pub mod gpu;
pub mod hud;
pub mod landscape;
pub mod mesh;
pub mod models;

use game_toolkit::prelude::Graphics;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::render::camera::{CameraFrame, View};
use crate::render::gpu::{DrawList, Globals, Gpu, Instance, Material, MeshId, ScenePass};
use crate::render::mesh::MeshBuilder;
use crate::sim::Sim;
use crate::sim::components::{TeamData, UnitKind};
use crate::sim::ecs::EntityAccess;
use crate::terrain::Terrain;

/// Mesh handles for everything the scene draws.
struct Meshes {
    /// Terrain chunks with their ground-plane centres.
    terrain: Vec<(MeshId, Vec2)>,
    /// Sea surface.
    water: MeshId,
    /// Deep seabed beyond the map.
    ocean_floor: MeshId,
    /// Player gunship airframe.
    gunship: MeshId,
    /// Enemy helicopter airframe.
    hind: MeshId,
    /// Four-blade main rotor.
    rotor: MeshId,
    /// Translucent rotor blur disc.
    rotor_disc: MeshId,
    /// Tail rotor.
    tail_rotor: MeshId,
}

/// Lighting and sky colours of the dusk palette.
#[derive(Debug, Clone, Copy)]
pub struct Atmosphere {
    /// Unit vector toward the sun.
    pub sun_dir: Vec3,
    /// Sun colour, sRGB.
    pub sun: [f32; 3],
    /// Ambient sky light, sRGB.
    pub ambient: [f32; 3],
    /// Horizon fog colour, sRGB.
    pub fog: [f32; 3],
    /// Fog density per metre.
    pub fog_density: f32,
    /// Sky colour straight up, sRGB.
    pub zenith: [f32; 3],
    /// Sky colour at the horizon, sRGB.
    pub horizon: [f32; 3],
}

/// Golden hour over the archipelago: a low amber sun, violet shadows, peach haze.
pub const DUSK: Atmosphere = Atmosphere {
    sun_dir: Vec3::new(-0.72, 0.24, 0.65),
    sun: [1.0, 0.72, 0.46],
    ambient: [0.5, 0.45, 0.66],
    fog: [0.96, 0.7, 0.6],
    fog_density: 0.000_32,
    zenith: [0.33, 0.38, 0.68],
    horizon: [0.98, 0.72, 0.58],
};

/// Terrain chunks further than this from the camera are skipped, in metres.
const CHUNK_CULL: f32 = 7000.0;

/// Owns GPU state and builds each frame's draw list.
pub struct Renderer {
    /// Pipelines and buffers.
    gpu: Gpu,
    /// Mesh handles.
    meshes: Meshes,
    /// Reused per-frame draw list.
    list: DrawList,
    /// Posterise levels for the pixel look; 0 disables it.
    pub posterize: f32,
}

impl Renderer {
    /// Builds every procedural mesh for `terrain` and uploads it.
    #[must_use]
    pub fn new(gfx: &Graphics, terrain: &Terrain) -> Self {
        let mut gpu = Gpu::new(gfx);
        let mut upload = |m: &MeshBuilder| gpu.upload(gfx, m);
        let terrain_meshes = landscape::chunks(terrain)
            .iter()
            .map(|c| (upload(&c.mesh), c.center))
            .collect();
        let meshes = Meshes {
            terrain: terrain_meshes,
            water: upload(&landscape::water()),
            ocean_floor: upload(&landscape::ocean_floor()),
            gunship: upload(&models::gunship(&models::PLAYER_LIVERY)),
            hind: upload(&models::gunship(&models::ENEMY_LIVERY)),
            rotor: upload(&models::rotor(7.2, 4)),
            rotor_disc: upload(&models::rotor_disc(7.2)),
            tail_rotor: upload(&models::tail_rotor(1.3)),
        };

        Self {
            gpu,
            meshes,
            list: DrawList::default(),
            posterize: 28.0,
        }
    }

    /// Builds and uploads the scene as seen by `camera`; queue the result on the frame's
    /// painter with [`ScenePass::queue`].
    pub fn prepare(
        &mut self,
        gfx: &Graphics,
        sim: &Sim,
        camera: &CameraFrame,
        view: View,
        time: f32,
    ) -> ScenePass {
        self.list.clear();
        self.queue_landscape(camera.eye);
        self.queue_aircraft(sim, view);
        let (w, h) = gfx.size();
        let globals = globals(camera, time, [w, h], self.posterize);
        self.gpu.prepare(gfx, &globals, &mut self.list)
    }

    /// Queues terrain chunks near the camera, the seabed and the sea.
    fn queue_landscape(&mut self, eye: Vec3) {
        let ground = Vec2::new(eye.x, eye.z);
        for &(mesh, center) in &self.meshes.terrain {
            if center.distance(ground) < CHUNK_CULL {
                let inst = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Terrain);
                self.list.solid(mesh, inst);
            }
        }

        let floor = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Lit);
        self.list.solid(self.meshes.ocean_floor, floor);
        let sea = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Water);
        self.list.blend(self.meshes.water, sea);
    }

    /// Queues every helicopter with spinning rotors. The player's own airframe is hidden
    /// in the cockpit view (the 2D cockpit overlay stands in for it).
    fn queue_aircraft(&mut self, sim: &Sim, view: View) {
        let world = sim.world();
        for &id in sim.units() {
            let Some(e) = world.get_aircraft_entity(id) else {
                continue;
            };
            if view == View::Cockpit && Some(id) == sim.player {
                continue;
            }

            let body = match (e.body.kind, **e.team) {
                (UnitKind::Gunship, TeamData::Blue) => self.meshes.gunship,
                _ => self.meshes.hind,
            };
            let model = Mat4::from_rotation_translation(e.pose.rotation(), e.pose.pos);
            self.queue_helicopter(body, model, e.pilot.rotor);
        }
    }

    /// Queues an airframe at `model` with its rotors at angle `rotor`.
    fn queue_helicopter(&mut self, body: MeshId, model: Mat4, rotor: f32) {
        let m = &self.meshes;
        let lit = |mat: Mat4| Instance::new(mat, [1.0; 4], Material::Lit);
        let hub = model * Mat4::from_translation(models::ROTOR_HUB);
        let tail = model * Mat4::from_translation(models::TAIL_HUB);
        self.list.solid(body, lit(model));
        self.list
            .solid(m.rotor, lit(hub * Mat4::from_rotation_y(rotor)));
        self.list
            .solid(m.tail_rotor, lit(tail * Mat4::from_rotation_x(rotor * 2.3)));
        let disc = Instance::new(hub, [1.0; 4], Material::Lit);
        self.list.blend(m.rotor_disc, disc);
    }
}

/// Fills the uniform block for `camera` at `time` seconds.
fn globals(camera: &CameraFrame, time: f32, size: [u32; 2], posterize: f32) -> Globals {
    let a = DUSK;
    let rgb = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
    let px = |v: u32| f32::from(u16::try_from(v).unwrap_or(u16::MAX));
    Globals {
        view_proj: camera.view_proj.to_cols_array_2d(),
        inv_view_proj: camera.view_proj.inverse().to_cols_array_2d(),
        camera: camera.eye.extend(time).to_array(),
        sun_dir: a.sun_dir.normalize().extend(0.0).to_array(),
        sun_color: rgb(a.sun),
        ambient: rgb(a.ambient),
        fog: [a.fog[0], a.fog[1], a.fog[2], a.fog_density],
        sky_zenith: rgb(a.zenith),
        sky_horizon: rgb(a.horizon),
        screen: [px(size[0]), px(size[1]), posterize, camera.fog_start],
    }
}

/// A model matrix from position, rotation and uniform scale.
#[must_use]
pub fn transform(pos: Vec3, rot: Quat, scale: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, pos)
}
