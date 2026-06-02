//! Weight definitions for `pallet-network-registry`.
//!
//! These are placeholder weights for the Stage 6 first cut. Real values must be produced by
//! FRAME benchmarking before any production deployment (tracked as a Stage 4/6 follow-up).

use frame::prelude::*;

/// Weight functions needed for the dispatchables in this pallet.
pub trait WeightInfo {
	fn register_network() -> Weight;
	fn update_network() -> Weight;
	fn set_min_provider_stake() -> Weight;
	fn suspend_network() -> Weight;
	fn reactivate_network() -> Weight;
	fn deprecate_network() -> Weight;
	fn remove_network() -> Weight;
}

/// Weights expressed in terms of the runtime's `DbWeight` (placeholder compute component).
pub struct SubstrateWeight<T>(core::marker::PhantomData<T>);

impl<T: frame_system::Config> WeightInfo for SubstrateWeight<T> {
	fn register_network() -> Weight {
		Weight::from_parts(20_000, 0).saturating_add(T::DbWeight::get().reads_writes(2, 3))
	}
	fn update_network() -> Weight {
		Weight::from_parts(15_000, 0).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	fn set_min_provider_stake() -> Weight {
		Weight::from_parts(12_000, 0).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	fn suspend_network() -> Weight {
		Weight::from_parts(12_000, 0).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	fn reactivate_network() -> Weight {
		Weight::from_parts(12_000, 0).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	fn deprecate_network() -> Weight {
		Weight::from_parts(12_000, 0).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	fn remove_network() -> Weight {
		Weight::from_parts(18_000, 0).saturating_add(T::DbWeight::get().reads_writes(2, 3))
	}
}

/// Unit weights for testing / mock runtimes.
impl WeightInfo for () {
	fn register_network() -> Weight {
		Weight::zero()
	}
	fn update_network() -> Weight {
		Weight::zero()
	}
	fn set_min_provider_stake() -> Weight {
		Weight::zero()
	}
	fn suspend_network() -> Weight {
		Weight::zero()
	}
	fn reactivate_network() -> Weight {
		Weight::zero()
	}
	fn deprecate_network() -> Weight {
		Weight::zero()
	}
	fn remove_network() -> Weight {
		Weight::zero()
	}
}
