use bevy::app::{App, Plugin};
use bevy::ecs::world::World;
use bevy::reflect::Reflect;
use serde::{Deserialize, Serialize};
use traffloat_util::noise;

use crate::types;

pub mod generator;

pub struct Plug;

impl Plugin for Plug {
    fn build(&self, app: &mut App) { types::init::<Def>(app); }
}

types::define_type! {
    "field", "field:type", Def;
    TypeId, PersistDeps, Types, PersistTypes, TypesGeneration;
    depends {
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(from_reflect = false)]
pub struct Def {
    pub name:      String,
    #[reflect(ignore)]
    pub generator: noise::NonValidatedPipeline,
    /// Some effects are defined in the field definition.
    /// Others may be defined in reactions.
    pub effects:   Vec<Effect>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
pub enum Effect {
    VehicleDragConstant { multiplier: f32 },
    VehicleDragDot { multiplier: f32 },

    FluidViscosity { multiplier: f32 },
    FluidAdvectionDot { multiplier: f32 },
}
