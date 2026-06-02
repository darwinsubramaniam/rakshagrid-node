//! Scenario tests for `pallet-network-registry`.
//!
//! Each test validates one clearly-scoped behaviour from the design doc
//! (`Research/Stage4/pallet-network-registry-design.md`).

use crate::{mock::*, *};
use frame::testing_prelude::*;

// ----------------------------------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------------------------------

fn substrate_identity(seed: u8) -> ChainIdentity {
	ChainIdentity::Substrate {
		genesis_hash: [seed; 32],
		ss58_prefix: 42,
		relay: Some(RelayKind::Polkadot),
		light_client: LightClientSupport::Smoldot,
	}
}

fn evm_identity(chain_id: u64) -> ChainIdentity {
	ChainIdentity::Evm { chain_id, genesis_hash: None }
}

fn solana_identity(seed: u8) -> ChainIdentity {
	ChainIdentity::Solana { genesis_hash: [seed; 32], cluster: ClusterKind::Mainnet }
}

/// Register a network as Root with sensible defaults.
fn register(
	identity: ChainIdentity,
	verification: VerificationMode,
	rpc_dialect: RpcDialect,
	min_stake: u128,
) -> DispatchResult {
	NetworkRegistry::register_network(
		RuntimeOrigin::root(),
		b"net".to_vec(),
		identity,
		verification,
		rpc_dialect,
		min_stake,
		BootstrapTier::None,
		None,
	)
}

// ----------------------------------------------------------------------------------------------
// Registration
// ----------------------------------------------------------------------------------------------

#[test]
fn registers_substrate_evm_and_solana() {
	new_test_ext().execute_with(|| {
		// Substrate → LightClient, EVM → ProofBased, Solana → TrustedAttestation.
		assert_ok!(register(
			substrate_identity(1),
			VerificationMode::LightClient,
			RpcDialect::SubstrateJsonRpc,
			5_000,
		));
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			3_000,
		));
		assert_ok!(register(
			solana_identity(9),
			VerificationMode::TrustedAttestation,
			RpcDialect::SolanaJsonRpc,
			2_000,
		));

		// Ids assigned monotonically 0,1,2.
		assert_eq!(NextNetworkId::<Test>::get(), 3);
		assert_eq!(Networks::<Test>::count(), 3);

		// Each row carries the right family + Active status.
		assert_eq!(Networks::<Test>::get(0).unwrap().family, NetworkFamily::Substrate);
		assert_eq!(Networks::<Test>::get(1).unwrap().family, NetworkFamily::Evm);
		assert_eq!(Networks::<Test>::get(2).unwrap().family, NetworkFamily::Solana);
		assert!(matches!(Networks::<Test>::get(0).unwrap().status, NetworkStatus::Active));

		// The last registration emits the expected event.
		System::assert_last_event(RuntimeEvent::NetworkRegistry(Event::NetworkRegistered {
			id: 2,
		}));
	});
}

#[test]
fn registration_requires_privileged_origin() {
	new_test_ext().execute_with(|| {
		// A signed (non-root) origin cannot curate the registry.
		assert_noop!(
			NetworkRegistry::register_network(
				RuntimeOrigin::signed(1),
				b"net".to_vec(),
				evm_identity(1),
				VerificationMode::ProofBased,
				RpcDialect::EthJsonRpc,
				1_000,
				BootstrapTier::None,
				None,
			),
			DispatchError::BadOrigin
		);
		assert_eq!(Networks::<Test>::count(), 0);
	});
}

#[test]
fn duplicate_identity_is_rejected() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		// Same canonical key (EVM chain_id 1) — rejected even with different params.
		assert_noop!(
			register(
				evm_identity(1),
				VerificationMode::TrustedAttestation,
				RpcDialect::EthJsonRpc,
				9_999,
			),
			Error::<Test>::NetworkAlreadyExists
		);
		assert_eq!(Networks::<Test>::count(), 1);
	});
}

#[test]
fn cross_family_keys_never_collide() {
	new_test_ext().execute_with(|| {
		// A Substrate genesis hash of all-1s and a Solana genesis hash of all-1s must NOT collide,
		// because the CanonicalKey variant tag distinguishes them.
		assert_ok!(register(
			substrate_identity(1),
			VerificationMode::LightClient,
			RpcDialect::SubstrateJsonRpc,
			1_000,
		));
		assert_ok!(register(
			solana_identity(1),
			VerificationMode::TrustedAttestation,
			RpcDialect::SolanaJsonRpc,
			1_000,
		));
		assert_eq!(Networks::<Test>::count(), 2);
	});
}

#[test]
fn rejects_overlong_name_and_metadata() {
	new_test_ext().execute_with(|| {
		// Name 65 bytes > MaxNameLen (64).
		assert_noop!(
			NetworkRegistry::register_network(
				RuntimeOrigin::root(),
				vec![b'x'; 65],
				evm_identity(1),
				VerificationMode::ProofBased,
				RpcDialect::EthJsonRpc,
				1_000,
				BootstrapTier::None,
				None,
			),
			Error::<Test>::NameTooLong
		);

		// Metadata 257 bytes > MaxMetadataUriLen (256).
		assert_noop!(
			NetworkRegistry::register_network(
				RuntimeOrigin::root(),
				b"net".to_vec(),
				evm_identity(1),
				VerificationMode::ProofBased,
				RpcDialect::EthJsonRpc,
				1_000,
				BootstrapTier::None,
				Some(vec![b'u'; 257]),
			),
			Error::<Test>::MetadataUriTooLong
		);
	});
}

// ----------------------------------------------------------------------------------------------
// Update
// ----------------------------------------------------------------------------------------------

#[test]
fn update_mutates_only_provided_fields() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::TrustedAttestation,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		System::set_block_number(5);

		assert_ok!(NetworkRegistry::update_network(
			RuntimeOrigin::root(),
			0,
			Some(b"ethereum".to_vec()),
			Some(VerificationMode::ProofBased),
			None,
			Some(7_500),
			Some(BootstrapTier::Tier2),
		));

		let info = Networks::<Test>::get(0).unwrap();
		assert_eq!(info.name.to_vec(), b"ethereum".to_vec());
		assert_eq!(info.verification, VerificationMode::ProofBased);
		assert_eq!(info.rpc_dialect, RpcDialect::EthJsonRpc); // untouched (None)
		assert_eq!(info.min_provider_stake, 7_500);
		assert_eq!(info.bootstrap_tier, BootstrapTier::Tier2);
		assert_eq!(info.last_updated, 5);
		// Identity / family are immutable and unchanged.
		assert_eq!(info.family, NetworkFamily::Evm);
	});
}

#[test]
fn set_min_provider_stake_works() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		assert_ok!(NetworkRegistry::set_min_provider_stake(RuntimeOrigin::root(), 0, 4_242));
		assert_eq!(Networks::<Test>::get(0).unwrap().min_provider_stake, 4_242);
	});
}

#[test]
fn update_unknown_network_fails() {
	new_test_ext().execute_with(|| {
		assert_noop!(
			NetworkRegistry::set_min_provider_stake(RuntimeOrigin::root(), 99, 1),
			Error::<Test>::NetworkNotFound
		);
	});
}

// ----------------------------------------------------------------------------------------------
// Lifecycle: suspend / reactivate
// ----------------------------------------------------------------------------------------------

#[test]
fn suspend_and_reactivate() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		assert!(NetworkRegistry::is_active(0));

		assert_ok!(NetworkRegistry::suspend_network(RuntimeOrigin::root(), 0));
		assert!(!NetworkRegistry::is_active(0));
		assert!(matches!(Networks::<Test>::get(0).unwrap().status, NetworkStatus::Suspended));

		assert_ok!(NetworkRegistry::reactivate_network(RuntimeOrigin::root(), 0));
		assert!(NetworkRegistry::is_active(0));
	});
}

// ----------------------------------------------------------------------------------------------
// Lifecycle: deprecate-with-grace → remove
// ----------------------------------------------------------------------------------------------

#[test]
fn cannot_remove_active_network() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		assert_noop!(
			NetworkRegistry::remove_network(RuntimeOrigin::root(), 0),
			Error::<Test>::NetworkNotDeprecated
		);
	});
}

#[test]
fn deprecate_then_remove_after_grace() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));

		// Deprecate at block 1 with a 50-block grace → grace_until = 51.
		assert_ok!(NetworkRegistry::deprecate_network(RuntimeOrigin::root(), 0, Some(50)));
		assert!(matches!(
			Networks::<Test>::get(0).unwrap().status,
			NetworkStatus::Deprecated { grace_until: 51, .. }
		));

		// Too early → grace period not elapsed.
		assert_noop!(
			NetworkRegistry::remove_network(RuntimeOrigin::root(), 0),
			Error::<Test>::GracePeriodNotElapsed
		);

		// After the window, removal succeeds and storage is cleared.
		System::set_block_number(51);
		assert_ok!(NetworkRegistry::remove_network(RuntimeOrigin::root(), 0));
		assert!(!Networks::<Test>::contains_key(0));
		System::assert_last_event(RuntimeEvent::NetworkRegistry(Event::NetworkRemoved { id: 0 }));

		// Key index is freed, so the same identity can be registered again (new id).
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		assert_eq!(NextNetworkId::<Test>::get(), 2);
	});
}

#[test]
fn deprecate_uses_default_grace_when_unspecified() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		// None → DefaultGracePeriod (100) → grace_until = 1 + 100 = 101.
		assert_ok!(NetworkRegistry::deprecate_network(RuntimeOrigin::root(), 0, None));
		assert!(matches!(
			Networks::<Test>::get(0).unwrap().status,
			NetworkStatus::Deprecated { grace_until: 101, .. }
		));
	});
}

// ----------------------------------------------------------------------------------------------
// Reference counting (removal safety for dependents)
// ----------------------------------------------------------------------------------------------

#[test]
fn cannot_remove_network_with_dependents() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));

		// A dependent (e.g. a provider) attaches.
		assert_ok!(<NetworkRegistry as NetworkRefCounter>::try_attach(0));
		assert_eq!(NetworkRefCount::<Test>::get(0), 1);

		// Deprecate and pass the grace window.
		assert_ok!(NetworkRegistry::deprecate_network(RuntimeOrigin::root(), 0, Some(10)));
		System::set_block_number(11);

		// Still in use → cannot remove.
		assert_noop!(
			NetworkRegistry::remove_network(RuntimeOrigin::root(), 0),
			Error::<Test>::NetworkInUse
		);

		// Dependent detaches → removal now succeeds.
		<NetworkRegistry as NetworkRefCounter>::detach(0);
		assert_eq!(NetworkRefCount::<Test>::get(0), 0);
		assert_ok!(NetworkRegistry::remove_network(RuntimeOrigin::root(), 0));
	});
}

#[test]
fn try_attach_requires_active_network() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		assert_ok!(NetworkRegistry::suspend_network(RuntimeOrigin::root(), 0));

		// Cannot attach a dependent to a non-active network.
		assert_noop!(
			<NetworkRegistry as NetworkRefCounter>::try_attach(0),
			Error::<Test>::NetworkNotActive
		);
	});
}

#[test]
fn detach_saturates_at_zero() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			evm_identity(1),
			VerificationMode::ProofBased,
			RpcDialect::EthJsonRpc,
			1_000,
		));
		// Detaching with no attachments must not underflow.
		<NetworkRegistry as NetworkRefCounter>::detach(0);
		assert_eq!(NetworkRefCount::<Test>::get(0), 0);
	});
}

// ----------------------------------------------------------------------------------------------
// Inspector reads (consumed by downstream pallets)
// ----------------------------------------------------------------------------------------------

#[test]
fn inspector_exposes_network_facts() {
	new_test_ext().execute_with(|| {
		assert_ok!(register(
			substrate_identity(7),
			VerificationMode::LightClient,
			RpcDialect::SubstrateJsonRpc,
			6_000,
		));

		assert!(NetworkRegistry::exists(0));
		assert!(!NetworkRegistry::exists(1));
		assert!(NetworkRegistry::is_active(0));
		assert_eq!(NetworkRegistry::min_provider_stake(0), Some(6_000));
		assert_eq!(NetworkRegistry::verification_mode(0), Some(VerificationMode::LightClient));
		assert_eq!(NetworkRegistry::family(0), Some(NetworkFamily::Substrate));
		assert_eq!(NetworkRegistry::rpc_dialect(0), Some(RpcDialect::SubstrateJsonRpc));

		// Unknown id → None / false.
		assert_eq!(NetworkRegistry::min_provider_stake(1), None);
		assert!(!NetworkRegistry::is_active(1));
	});
}
