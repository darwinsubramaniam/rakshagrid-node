//! Benchmarking setup for `pallet-network-registry`.
//!
//! Worst-case construction notes:
//! - The `Substrate` [`ChainIdentity`] variant carries the most data, so all benchmarks use it.
//! - `name` and `metadata_uri` are filled to `MaxNameLen` / `MaxMetadataUriLen` so the bounded
//!   conversions and encoded-length costs are measured at their maximum.
//! - The privileged origin is obtained generically via [`EnsureOrigin::try_successful_origin`] so
//!   the benchmarks track whatever `RegistryOrigin` the runtime wires in (Root in bootstrap).

#![cfg(feature = "runtime-benchmarks")]

use super::*;
use alloc::{vec, vec::Vec};
use frame::{deps::frame_benchmarking::v2::*, prelude::*};

#[benchmarks]
mod benchmarks {
    use super::*;
    #[cfg(test)]
    use crate::Pallet as NetworkRegistry;

    /// A worst-case (largest) identity, parameterised by `seed` so independently-registered
    /// networks within one benchmark never collide on their canonical key.
    fn identity(seed: u8) -> ChainIdentity {
        ChainIdentity::Substrate {
            genesis_hash: [seed; 32],
            ss58_prefix: 42,
            relay: Some(RelayKind::Polkadot),
            light_client: LightClientSupport::Smoldot,
        }
    }

    fn max_name<T: Config>() -> Vec<u8> {
        vec![b'n'; T::MaxNameLen::get() as usize]
    }

    fn max_uri<T: Config>() -> Vec<u8> {
        vec![b'u'; T::MaxMetadataUriLen::get() as usize]
    }

    /// Pre-register one worst-case, `Active` network and return its id.
    fn seed_network<T: Config>(seed: u8) -> NetworkId {
        Pallet::<T>::do_register(
            max_name::<T>(),
            identity(seed),
            VerificationMode::TrustedAttestation,
            RpcDialect::SubstrateJsonRpc,
            Default::default(),
            BootstrapTier::None,
            Some(max_uri::<T>()),
        )
        .expect("benchmark setup: network registration must succeed")
    }

    fn registry_origin<T: Config>() -> Result<T::RuntimeOrigin, BenchmarkError> {
        T::RegistryOrigin::try_successful_origin().map_err(|_| BenchmarkError::Weightless)
    }

    #[benchmark]
    fn register_network() -> Result<(), BenchmarkError> {
        let origin = registry_origin::<T>()?;
        let key = ChainIdentity::canonical_key(&identity(7));

        #[extrinsic_call]
        _(
            origin as T::RuntimeOrigin,
            max_name::<T>(),
            identity(7),
            VerificationMode::TrustedAttestation,
            RpcDialect::SubstrateJsonRpc,
            Default::default(),
            BootstrapTier::None,
            Some(max_uri::<T>()),
        );

        assert!(NetworkKeyIndex::<T>::contains_key(key));
        Ok(())
    }

    #[benchmark]
    fn update_network() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        let origin = registry_origin::<T>()?;

        // Worst case: every optional field is `Some` and `name` is at its maximum length.
        #[extrinsic_call]
        _(
            origin as T::RuntimeOrigin,
            id,
            Some(max_name::<T>()),
            Some(VerificationMode::LightClient),
            Some(RpcDialect::EthJsonRpc),
            Some(Default::default()),
            Some(BootstrapTier::Tier1),
        );

        let info = Networks::<T>::get(id).expect("updated network must still exist");
        assert_eq!(info.verification, VerificationMode::LightClient);
        Ok(())
    }

    #[benchmark]
    fn set_min_provider_stake() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        let origin = registry_origin::<T>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, id, Default::default());

        assert!(Networks::<T>::contains_key(id));
        Ok(())
    }

    #[benchmark]
    fn suspend_network() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        let origin = registry_origin::<T>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, id);

        let info = Networks::<T>::get(id).expect("suspended network must still exist");
        assert_eq!(info.status, NetworkStatus::Suspended);
        Ok(())
    }

    #[benchmark]
    fn reactivate_network() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        Pallet::<T>::suspend_network(registry_origin::<T>()?, id)?;
        let origin = registry_origin::<T>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, id);

        let info = Networks::<T>::get(id).expect("reactivated network must still exist");
        assert_eq!(info.status, NetworkStatus::Active);
        Ok(())
    }

    #[benchmark]
    fn deprecate_network() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        let origin = registry_origin::<T>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, id, Some(T::DefaultGracePeriod::get()));

        let info = Networks::<T>::get(id).expect("deprecated network must still exist");
        assert!(matches!(info.status, NetworkStatus::Deprecated { .. }));
        Ok(())
    }

    #[benchmark]
    fn remove_network() -> Result<(), BenchmarkError> {
        let id = seed_network::<T>(1);
        // Deprecate with a zero grace window so the network is immediately removable at the
        // current (benchmark genesis) block, with no dependents attached.
        Pallet::<T>::deprecate_network(
            registry_origin::<T>()?,
            id,
            Some(BlockNumberFor::<T>::zero()),
        )?;
        let origin = registry_origin::<T>()?;

        #[extrinsic_call]
        _(origin as T::RuntimeOrigin, id);

        assert!(!Networks::<T>::contains_key(id));
        Ok(())
    }

    impl_benchmark_test_suite!(
        NetworkRegistry,
        crate::mock::new_test_ext(),
        crate::mock::Test
    );
}
