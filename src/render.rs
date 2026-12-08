//! Draws the simulation: terrain, sea, sky, units and effects, in any of the three views.

mod actors;
pub mod camera;
pub mod gpu;
pub mod hud;
pub mod landscape;
pub mod mesh;
pub mod models;
pub mod scenery;
pub mod screens;

use game_toolkit::prelude::Graphics;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::render::camera::{CameraFrame, View};
use crate::render::gpu::{DrawList, Globals, Gpu, Instance, Material, MeshId, ScenePass};
use crate::render::mesh::MeshBuilder;
use crate::render::models::enemies;
use crate::sim::Sim;
use crate::terrain::Terrain;

/// Mesh handles for everything the scene draws.
struct Meshes {
    /// Terrain chunks with their ground-plane centres.
    terrain: Vec<(MeshId, Vec2)>,
    /// Sea surface.
    water: MeshId,
    /// Deep seabed beyond the map.
    ocean_floor: MeshId,
    /// City and base buildings.
    buildings: MeshId,
    /// Streets and the helipad.
    props: MeshId,
    /// Tree patches with their centres.
    trees: Vec<(MeshId, Vec2)>,
    /// Landing lights.
    lights: MeshId,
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
    /// Unit cube (debris, sparks).
    cube: MeshId,
    /// Unit octahedron (fire, smoke, flashes).
    octahedron: MeshId,
    /// Tracer streak.
    tracer: MeshId,
    /// Unguided rocket.
    rocket: MeshId,
    /// Guided missile.
    missile: MeshId,
    /// Fuel and ammunition depot.
    depot: MeshId,
    /// Rubble of a destroyed installation.
    rubble: MeshId,
    /// Enemy jet fighter.
    fighter: MeshId,
    /// Radar hut and mast.
    radar_base: MeshId,
    /// Rotating radar dish.
    radar_dish: MeshId,
    /// SAM site chassis.
    sam_base: MeshId,
    /// Turning SAM launcher.
    sam_launcher: MeshId,
    /// Flak site emplacement.
    flak_base: MeshId,
    /// Turning twin flak guns.
    flak_guns: MeshId,
    /// Concrete pillbox.
    bunker: MeshId,
    /// Missile frigate.
    frigate: MeshId,
    /// Patrol boat.
    patrol_boat: MeshId,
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

/// Default distance in metres from the camera to a tree patch's centre within which
/// it is drawn: about two patches, a little beyond the trees' visible size.
pub const TREE_RANGE: f32 = 1700.0;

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
    /// Distance in metres up to which tree patches are drawn; lowered on slow machines.
    pub tree_range: f32,
}

impl Renderer {
    /// Builds every procedural mesh for `terrain` and uploads it.
    #[must_use]
    pub fn new(gfx: &Graphics, terrain: &Terrain) -> Self {
        let mut gpu = Gpu::new(gfx);
        let scenery = scenery::build(terrain, &unit_sites(terrain));
        let mut upload = |m: &MeshBuilder| gpu.upload(gfx, m);
        let terrain_meshes = landscape::chunks(terrain)
            .iter()
            .map(|c| (upload(&c.mesh), c.center))
            .collect();
        let meshes = Meshes {
            terrain: terrain_meshes,
            water: upload(&landscape::water()),
            ocean_floor: upload(&landscape::ocean_floor()),
            buildings: upload(&scenery.buildings),
            props: upload(&scenery.props),
            trees: scenery.trees.iter().map(|(m, c)| (upload(m), *c)).collect(),
            lights: upload(&scenery.lights),
            gunship: upload(&models::gunship(&models::PLAYER_LIVERY)),
            hind: upload(&models::gunship(&models::ENEMY_LIVERY)),
            rotor: upload(&models::rotor(7.2, 4)),
            rotor_disc: upload(&models::rotor_disc(7.2)),
            tail_rotor: upload(&models::tail_rotor(1.3)),
            cube: upload(&models::cube()),
            octahedron: upload(&models::octahedron()),
            tracer: upload(&models::tracer()),
            rocket: upload(&models::rocket()),
            missile: upload(&models::missile()),
            depot: upload(&models::depot()),
            rubble: upload(&models::rubble()),
            fighter: upload(&enemies::fighter()),
            radar_base: upload(&enemies::radar_base()),
            radar_dish: upload(&enemies::radar_dish()),
            sam_base: upload(&enemies::sam_base()),
            sam_launcher: upload(&enemies::sam_launcher()),
            flak_base: upload(&enemies::flak_base()),
            flak_guns: upload(&enemies::flak_guns()),
            bunker: upload(&enemies::bunker()),
            frigate: upload(&enemies::frigate()),
            patrol_boat: upload(&enemies::patrol_boat()),
        };

        Self {
            gpu,
            meshes,
            list: DrawList::default(),
            posterize: 28.0,
            tree_range: TREE_RANGE,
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
        self.queue_structures(sim);
        self.queue_ships(sim);
        self.queue_shots(sim);
        self.queue_effects(sim);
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
        let m = &self.meshes;
        let city = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Building);
        self.list.solid(m.buildings, city);
        self.list.solid(m.props, floor);
        for &(mesh, center) in &m.trees {
            if center.distance(ground) < self.tree_range {
                self.list.solid(mesh, floor);
            }
        }

        let lights = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Glow).glow(1.0);
        self.list.solid(m.lights, lights);
        let sea = Instance::new(Mat4::IDENTITY, [1.0; 4], Material::Water);
        self.list.blend(self.meshes.water, sea);
    }
}

/// Every spot where a unit spawns, for scenery to keep clear of; moving units may still
/// pass through scenery later.
fn unit_sites(terrain: &Terrain) -> Vec<Vec2> {
    let garrison = crate::sim::garrison::sites(terrain)
        .into_iter()
        .map(|s| s.1);
    let range = crate::sim::range_sites(terrain.base_center);
    garrison.chain(range).collect()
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
