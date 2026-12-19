pub mod actions;
pub mod avatar_manifest;
pub mod body;
pub mod first_person;
pub mod fitting;
pub mod gltf_loader;
mod hand_ik;
pub mod hands;
mod idle;
#[cfg(test)]
mod idle_tests;
pub mod tracking_view;
pub use tracking_view::TrackingView;
pub mod materials;
pub mod mesh;
pub mod physics_config;
pub mod physics_solver;
pub mod rig_anim;
pub mod skeleton;
pub mod tracking_types;

pub use avatar_manifest::{
    AvatarExpressionDef, AvatarManifest, AvatarToggleDef, CameraPresetDef, ModelKind, RigMapping,
};
pub mod package;
pub use materials::MatSpec;
pub use mesh::{LoadedModel, MorphTargetData, PrimitiveData, Vertex};
pub use package::AvatarPackage;
pub use physics_config::{
    ColliderConfig, ColliderKind, ConstraintConfig, PhysBoneConfig, PhysicsConfig,
};
pub use physics_solver::{ColliderShape, PhysCollider, PhysicsSystem};
pub use rig_anim::RigAnimState;
pub use skeleton::{Bone, Skeleton};
pub use tracking_types::{parse_osc_packet, FaceFrame, FaceSignals, OneEuro};

pub mod strict_json;
mod validation;
