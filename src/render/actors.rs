//! Queues the moving and fighting parts of the world: aircraft, installations,
//! projectiles and particles.

use glam::{Mat4, Quat, Vec3};

use crate::render::Renderer;
use crate::render::camera::View;
use crate::render::gpu::{Instance, Material, MeshId};
use crate::render::models;
use crate::sim::Sim;
use crate::sim::components::{ParticleData, ParticleKind, TeamData, UnitKind, WeaponKind};
use crate::sim::ecs::EntityAccess;
use crate::sim::effects::{growth, opacity};

/// An opaque, lit instance of a model at `model` with no tint.
fn lit(model: Mat4) -> Instance {
    Instance::new(model, [1.0; 4], Material::Lit)
}

impl Renderer {
    /// Queues every helicopter with spinning rotors. The player's own airframe is hidden
    /// in the cockpit view (the 2D cockpit overlay stands in for it).
    pub(super) fn queue_aircraft(&mut self, sim: &Sim, view: View) {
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
        let hub = model * Mat4::from_translation(models::ROTOR_HUB);
        let tail = model * Mat4::from_translation(models::TAIL_HUB);
        self.list.solid(body, lit(model));
        self.list
            .solid(m.rotor, lit(hub * Mat4::from_rotation_y(rotor)));
        self.list
            .solid(m.tail_rotor, lit(tail * Mat4::from_rotation_x(rotor * 2.3)));
        self.list.blend(m.rotor_disc, lit(hub));
    }

    /// Queues ground installations, or their rubble once destroyed.
    pub(super) fn queue_structures(&mut self, sim: &Sim) {
        let world = sim.world();
        for &id in sim.units() {
            let Some(e) = world.get_structure_entity(id) else {
                continue;
            };
            let model =
                Mat4::from_rotation_translation(Quat::from_rotation_y(e.pose.yaw), e.pose.pos);
            let mesh = if e.health.alive() {
                self.structure_mesh(e.body.kind)
            } else {
                self.meshes.rubble
            };
            self.list.solid(mesh, lit(model));
        }
    }

    /// The intact model of a ground installation kind.
    #[expect(
        clippy::match_single_binding,
        reason = "the depot is the only installation model until the enemy roster lands"
    )]
    fn structure_mesh(&self, kind: UnitKind) -> MeshId {
        match kind {
            _ => self.meshes.depot,
        }
    }

    /// Queues projectiles: glowing tracers, rockets and missiles with motor glow.
    pub(super) fn queue_shots(&mut self, sim: &Sim) {
        let world = sim.world();
        for &id in sim.shots() {
            let Some(e) = world.get_shot_entity(id) else {
                continue;
            };
            let model = Mat4::from_rotation_translation(e.pose.rotation(), e.pose.pos);
            let m = &self.meshes;
            match e.projectile.kind {
                WeaponKind::Gatling | WeaponKind::Flak => {
                    let tint = if e.projectile.team == TeamData::Blue {
                        [1.0, 0.85, 0.5, 1.0]
                    } else {
                        [1.0, 0.45, 0.3, 1.0]
                    };
                    self.list.blend(
                        m.tracer,
                        Instance::new(model, tint, Material::Glow).glow(1.0),
                    );
                }
                WeaponKind::Rockets => self.queue_motor(m.rocket, model),
                _ => self.queue_motor(m.missile, model),
            }
        }
    }

    /// Queues a powered projectile body plus the glow of its motor behind it.
    fn queue_motor(&mut self, body: MeshId, model: Mat4) {
        self.list.solid(body, lit(model));
        let flame = model
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(0.7),
                Quat::IDENTITY,
                Vec3::new(0.0, 0.0, 1.3),
            );
        let glow = Instance::new(flame, [1.0, 0.7, 0.3, 0.9], Material::Glow).glow(1.0);
        self.list.blend(self.meshes.octahedron, glow);
    }

    /// Queues every live particle, sized and faded by age.
    pub(super) fn queue_effects(&mut self, sim: &Sim) {
        let world = sim.world();
        for &id in sim.effects() {
            let Some(e) = world.get_effect_entity(id) else {
                continue;
            };
            let p = **e.particle;
            let size = p.size * growth(&p);
            let spin = Quat::from_euler(
                glam::EulerRot::YXZ,
                p.spin * 6.0 + p.age * 2.0,
                p.spin * 3.0,
                p.age,
            );
            let model = Mat4::from_scale_rotation_translation(Vec3::splat(size), spin, e.pose.pos);
            self.queue_particle(&p, model);
        }
    }

    /// Queues one particle with its kind's mesh, colour and material.
    fn queue_particle(&mut self, p: &ParticleData, model: Mat4) {
        let a = opacity(p);
        let t = (p.age / p.life).clamp(0.0, 1.0);
        let m = &self.meshes;
        match p.kind {
            ParticleKind::Smoke => {
                let grey = 0.62 + 0.18 * p.spin;
                let inst = Instance::new(
                    model,
                    [grey, grey * 0.97, grey * 0.95, a * 0.7],
                    Material::Lit,
                );
                self.list.blend(m.octahedron, inst);
            }
            ParticleKind::Fire => {
                let color = [1.0, 0.75 - 0.45 * t, 0.3 - 0.25 * t, a];
                self.list.blend(
                    m.octahedron,
                    Instance::new(model, color, Material::Glow).glow(1.0 - t),
                );
            }
            ParticleKind::Flash => {
                let inst = Instance::new(model, [1.0, 0.92, 0.7, a], Material::Glow).glow(1.0);
                self.list.blend(m.octahedron, inst);
            }
            ParticleKind::Spark => {
                let inst = Instance::new(model, [1.0, 0.9, 0.5, a], Material::Glow).glow(1.0);
                self.list.blend(m.cube, inst);
            }
            ParticleKind::Debris => {
                self.list.solid(
                    m.cube,
                    Instance::new(model, [0.25, 0.22, 0.2, 1.0], Material::Lit),
                );
            }
            ParticleKind::Splash => {
                self.list.blend(
                    m.octahedron,
                    Instance::new(model, [0.9, 0.95, 1.0, a], Material::Lit),
                );
            }
        }
    }
}
