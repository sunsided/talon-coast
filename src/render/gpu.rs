//! wgpu resources for the 3D scene and the custom pass that draws it.
//!
//! The toolkit's built-in mesh path has one flat colour per instance and a fixed light. The
//! game needs vertex colours, materials, fog, a sky and blending, so it records its own pass
//! through [`Painter::custom`] at the bottom layer, under the 2D HUD.
//!
//! Per frame the renderer fills a [`DrawList`]; [`Gpu::prepare`] uploads the globals and all
//! instances with one `write_buffer` each (writes are not ordered with encoder commands, so
//! each buffer is written once per frame) and queues a closure that draws sky, opaque and
//! blended batches in that order.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{Graphics, Painter, wgpu};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::render::mesh::{MeshBuilder, Vertex};

/// Handle to a mesh uploaded with [`Gpu::upload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MeshId(u32);

/// Shading model of an instance; must match the `MAT_*` constants in `scene.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// Sun and sky lit.
    Lit = 0,
    /// Lit, with procedural window panes on the walls.
    Building = 1,
    /// Animated, reflective, translucent sea.
    Water = 2,
    /// Unlit and self-illuminated: fire, tracers, flashes.
    Glow = 3,
    /// Lit with a pixel speckle, for the ground.
    Terrain = 4,
}

/// Per-instance data: model matrix, tint and shading parameters.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    /// Column-major model-to-world matrix.
    pub model: [[f32; 4]; 4],
    /// Multiplies the vertex colour (sRGB) and alpha.
    pub tint: [f32; 4],
    /// x: emissive amount in `[0, 1]`, y: [`Material`] id, z: random seed, w: unused.
    pub extra: [f32; 4],
}

impl Instance {
    /// An instance with transform `model`, `tint` and `material`.
    #[must_use]
    pub fn new(model: Mat4, tint: [f32; 4], material: Material) -> Self {
        Self {
            model: model.to_cols_array_2d(),
            tint,
            extra: [0.0, f32::from(material as u8), 0.0, 0.0],
        }
    }

    /// Sets how strongly the instance glows.
    #[must_use]
    pub fn glow(mut self, amount: f32) -> Self {
        self.extra[0] = amount;
        self
    }

    /// Sets the per-instance random seed (window patterns and the like).
    #[must_use]
    pub fn seed(mut self, seed: f32) -> Self {
        self.extra[2] = seed;
        self
    }
}

/// Uniform block shared by all scene shaders; layout matches `Globals` in `scene.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
pub struct Globals {
    /// World to clip transform.
    pub view_proj: [[f32; 4]; 4],
    /// Clip to world transform, for sky rays.
    pub inv_view_proj: [[f32; 4]; 4],
    /// Camera position (xyz) and time in seconds (w).
    pub camera: [f32; 4],
    /// Unit vector toward the sun.
    pub sun_dir: [f32; 4],
    /// Sun colour (sRGB).
    pub sun_color: [f32; 4],
    /// Sky ambient colour (sRGB).
    pub ambient: [f32; 4],
    /// Horizon fog colour (sRGB) and density per metre (a).
    pub fog: [f32; 4],
    /// Sky colour straight up (sRGB).
    pub sky_zenith: [f32; 4],
    /// Sky colour at the horizon (sRGB).
    pub sky_horizon: [f32; 4],
    /// Target width, height, posterise levels (0 disables), fog start distance.
    pub screen: [f32; 4],
}

/// The instances queued for one frame, split into opaque and blended work.
#[derive(Debug, Default)]
pub struct DrawList {
    /// Opaque draws; sorted by mesh before upload.
    pub opaque: Vec<(MeshId, Instance)>,
    /// Blended draws (water, particles); drawn after opaque with depth writes off.
    pub blended: Vec<(MeshId, Instance)>,
}

impl DrawList {
    /// Queues an opaque instance of `mesh`.
    pub fn solid(&mut self, mesh: MeshId, instance: Instance) {
        self.opaque.push((mesh, instance));
    }

    /// Queues a blended instance of `mesh`.
    pub fn blend(&mut self, mesh: MeshId, instance: Instance) {
        self.blended.push((mesh, instance));
    }

    /// Empties both lists, keeping their allocations.
    pub fn clear(&mut self) {
        self.opaque.clear();
        self.blended.clear();
    }
}

/// An uploaded mesh.
#[derive(Debug)]
struct GpuMesh {
    /// Vertex buffer.
    vertices: wgpu::Buffer,
    /// 32-bit index buffer.
    indices: wgpu::Buffer,
    /// Number of indices.
    count: u32,
}

/// A run of instances of one mesh inside the instance buffer.
#[derive(Debug, Clone, Copy)]
struct Batch {
    /// Index into the mesh table.
    mesh: usize,
    /// First instance.
    start: u32,
    /// One past the last instance.
    end: u32,
}

/// All GPU state for the scene.
pub struct Gpu {
    /// Draws the sky with a full-screen triangle.
    sky: wgpu::RenderPipeline,
    /// Depth-tested, depth-writing pipeline for opaque meshes.
    opaque: wgpu::RenderPipeline,
    /// Alpha-blended pipeline without depth writes.
    blended: wgpu::RenderPipeline,
    /// Uniform buffer holding [`Globals`].
    globals: wgpu::Buffer,
    /// Bind group for [`Self::globals`].
    bind_group: wgpu::BindGroup,
    /// Per-frame instance data; grows on demand.
    instances: wgpu::Buffer,
    /// Capacity of [`Self::instances`] in instances.
    capacity: usize,
    /// Uploaded meshes, indexed by [`MeshId`]; shared with the draw closure.
    meshes: Arc<Vec<GpuMesh>>,
    /// Meshes uploaded but not yet visible to the draw closure.
    pending: Vec<GpuMesh>,
}

/// Depth format the game asks the toolkit for; the pipelines must match it.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

impl Gpu {
    /// Creates pipelines and buffers for the toolkit's current target format.
    #[must_use]
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            clippy::arc_with_non_send_sync,
            reason = "wgpu handles are not Send on wasm, which runs on one thread anyway"
        )
    )]
    pub fn new(gfx: &Graphics) -> Self {
        let device = gfx.device();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene.shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let layout_bg = globals_layout(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene.layout"),
            bind_group_layouts: &[Some(&layout_bg)],
            immediate_size: 0,
        });
        let target = PipelineTarget {
            format: gfx.surface_format(),
            multisample: gfx.multisample(),
        };
        let globals = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene.globals"),
            contents: bytemuck::bytes_of(&Globals::default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene.globals"),
            layout: &layout_bg,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let capacity = 4096;

        Self {
            sky: sky_pipeline(device, &layout, &shader, &target),
            opaque: mesh_pipeline(device, &layout, &shader, &target, false),
            blended: mesh_pipeline(device, &layout, &shader, &target, true),
            globals,
            bind_group,
            instances: instance_buffer(device, capacity),
            capacity,
            meshes: Arc::new(Vec::new()),
            pending: Vec::new(),
        }
    }

    /// Uploads `mesh` and returns its handle. Empty meshes are allowed and draw nothing.
    ///
    /// # Panics
    ///
    /// Panics past `u32::MAX` meshes or indices, far beyond what the game builds.
    pub fn upload(&mut self, gfx: &Graphics, mesh: &MeshBuilder) -> MeshId {
        let device = gfx.device();
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene.mesh.vertices"),
            contents: &bytes_or_pad(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene.mesh.indices"),
            contents: &bytes_or_pad(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let id = MeshId(u32::try_from(self.meshes.len() + self.pending.len()).expect("mesh count"));
        self.pending.push(GpuMesh {
            vertices,
            indices,
            count: u32::try_from(mesh.indices.len()).expect("index count fits u32"),
        });
        id
    }

    /// Uploads this frame's globals and instances and returns the pass to queue on the
    /// painter with [`ScenePass::queue`].
    pub fn prepare(&mut self, gfx: &Graphics, globals: &Globals, list: &mut DrawList) -> ScenePass {
        self.flush_pending();
        list.opaque.sort_by_key(|(mesh, _)| *mesh);
        let opaque_count = list.opaque.len();
        let mut flat: Vec<Instance> = Vec::with_capacity(opaque_count + list.blended.len());
        flat.extend(list.opaque.iter().map(|(_, i)| *i));
        flat.extend(list.blended.iter().map(|(_, i)| *i));
        let opaque = batches(list.opaque.iter().map(|(m, _)| *m), 0);
        let blended = batches(list.blended.iter().map(|(m, _)| *m), opaque_count);

        self.ensure_capacity(gfx.device(), flat.len());
        let queue = gfx.queue();
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(globals));
        if !flat.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&flat));
        }

        ScenePass {
            sky: self.sky.clone(),
            opaque: self.opaque.clone(),
            blended: self.blended.clone(),
            bind_group: self.bind_group.clone(),
            instances: self.instances.clone(),
            meshes: Arc::clone(&self.meshes),
            batches: (opaque, blended),
        }
    }

    /// Moves meshes uploaded since the last frame into the shared table.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            clippy::arc_with_non_send_sync,
            reason = "wgpu handles are not Send on wasm, which runs on one thread anyway"
        )
    )]
    fn flush_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }

        let mut all: Vec<GpuMesh> = Arc::try_unwrap(std::mem::take(&mut self.meshes))
            .unwrap_or_else(|shared| shared.iter().map(GpuMesh::share).collect());
        all.append(&mut self.pending);
        self.meshes = Arc::new(all);
    }

    /// Grows the instance buffer to hold at least `needed` instances.
    fn ensure_capacity(&mut self, device: &wgpu::Device, needed: usize) {
        if needed <= self.capacity {
            return;
        }

        self.capacity = needed.next_power_of_two();
        self.instances = instance_buffer(device, self.capacity);
    }
}

impl GpuMesh {
    /// A second handle to the same GPU buffers.
    fn share(&self) -> Self {
        Self {
            vertices: self.vertices.clone(),
            indices: self.indices.clone(),
            count: self.count,
        }
    }
}

/// One frame's scene draw, cloned out of [`Gpu`] so the painter closure is `'static`.
pub struct ScenePass {
    /// Sky pipeline.
    sky: wgpu::RenderPipeline,
    /// Opaque mesh pipeline.
    opaque: wgpu::RenderPipeline,
    /// Blended mesh pipeline.
    blended: wgpu::RenderPipeline,
    /// Globals bind group.
    bind_group: wgpu::BindGroup,
    /// This frame's instance data.
    instances: wgpu::Buffer,
    /// Mesh table.
    meshes: Arc<Vec<GpuMesh>>,
    /// Opaque and blended batches.
    batches: (Vec<Batch>, Vec<Batch>),
}

impl ScenePass {
    /// Queues the scene under everything else the painter draws this frame.
    pub fn queue(self, painter: &mut Painter<'_>) {
        painter.custom(i16::MIN, move |custom| self.record(custom));
    }

    /// Records sky, opaque and blended draws into the painter's target.
    fn record(&self, custom: &mut game_toolkit::prelude::CustomPass<'_>) {
        let mut rp = custom.begin_render_pass("scene.pass");
        rp.set_bind_group(0, &self.bind_group, &[]);
        rp.set_pipeline(&self.sky);
        rp.draw(0..3, 0..1);
        rp.set_vertex_buffer(1, self.instances.slice(..));
        rp.set_pipeline(&self.opaque);
        self.draw_batches(&mut rp, &self.batches.0);
        rp.set_pipeline(&self.blended);
        self.draw_batches(&mut rp, &self.batches.1);
    }

    /// Issues one instanced draw per batch.
    fn draw_batches(&self, rp: &mut wgpu::RenderPass<'_>, batches: &[Batch]) {
        for b in batches {
            let Some(mesh) = self.meshes.get(b.mesh) else {
                continue;
            };
            if mesh.count == 0 {
                continue;
            }

            rp.set_vertex_buffer(0, mesh.vertices.slice(..));
            rp.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..mesh.count, 0, b.start..b.end);
        }
    }
}

/// Groups consecutive equal meshes into batches, numbering instances from `offset`.
fn batches(meshes: impl Iterator<Item = MeshId>, offset: usize) -> Vec<Batch> {
    let mut out: Vec<Batch> = Vec::new();
    for (i, mesh) in meshes.enumerate() {
        let index = u32::try_from(offset + i).expect("instance count fits u32");
        let mesh = mesh.0 as usize;
        match out.last_mut() {
            Some(last) if last.mesh == mesh && last.end == index => last.end += 1,
            _ => out.push(Batch {
                mesh,
                start: index,
                end: index + 1,
            }),
        }
    }

    out
}

/// The bytes of `data`, or a few zero bytes when it is empty: wgpu rejects zero-sized
/// buffers, and an empty mesh still needs valid handles.
fn bytes_or_pad<T: Pod>(data: &[T]) -> std::borrow::Cow<'_, [u8]> {
    if data.is_empty() {
        std::borrow::Cow::Owned(vec![0; 32])
    } else {
        std::borrow::Cow::Borrowed(bytemuck::cast_slice(data))
    }
}

/// Creates the instance vertex buffer for `capacity` instances.
fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene.instances"),
        size: (capacity * size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Bind group layout with the [`Globals`] uniform at binding 0.
fn globals_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scene.globals"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// Colour format and multisampling of the painter's target.
struct PipelineTarget {
    /// Colour format.
    format: wgpu::TextureFormat,
    /// Multisample state.
    multisample: wgpu::MultisampleState,
}

/// Depth state: test against the scene, optionally writing.
fn depth(write: bool, compare: wgpu::CompareFunction) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The sky pipeline: no vertex buffers, never touches depth.
fn sky_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    target: &PipelineTarget,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene.sky"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_sky"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_sky"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(depth(false, wgpu::CompareFunction::Always)),
        multisample: target.multisample,
        multiview_mask: None,
        cache: None,
    })
}

/// Vertex buffer layouts: per-vertex [`Vertex`] and per-instance [`Instance`].
const VERTEX_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4];

/// Attribute layout of [`Instance`].
const INSTANCE_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4
];

/// A mesh pipeline; `blend` selects alpha blending without depth writes.
fn mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    target: &PipelineTarget,
    blend: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if blend {
            "scene.blended"
        } else {
            "scene.opaque"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &VERTEX_ATTRS,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &INSTANCE_ATTRS,
                }),
            ],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        // No culling: procedural models are not wound consistently, and the depth test hides
        // back faces of closed meshes anyway.
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(depth(!blend, wgpu::CompareFunction::Less)),
        multisample: target.multisample,
        multiview_mask: None,
        cache: None,
    })
}
