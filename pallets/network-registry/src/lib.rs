//! # Network Registry Pallet
//!
//! The authoritative on-chain registry of every network RakshaGrid supports. It is the first
//! pallet a new chain touches: nothing can be staked against, served, or contracted for until
//! its target network exists here.
//!
//! Design source: `Research/Stage4/pallet-network-registry-design.md`.
//!
//! Key decisions baked in:
//! - **Privileged-origin-gated** mutation via [`Config::RegistryOrigin`] — Sudo/Root in the
//!   bootstrap runtime, repointable to a governance track later with no pallet change.
//! - **Family-agnostic** identity: one [`ChainIdentity`] enum carries the canonical key for
//!   Substrate / EVM / Solana.
//! - The per-network "minimum DOT locked" is a **provider-collateral floor**
//!   ([`NetworkInfo::min_provider_stake`]) — a stored *value*, not funds held here.
//! - Removal is **deprecate-with-grace**, gated by a reference count of dependents.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub use pallet::*;

pub mod weights;
pub use weights::WeightInfo;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use frame::prelude::*;

// ---------------------------------------------------------------------------------------------
// Cross-pallet integration traits (consumed by provider-registry, service-contract, etc.)
// ---------------------------------------------------------------------------------------------

/// Read-only view into the registry for other pallets (e.g. `provider-registry` enforcing the
/// collateral floor, `sla-monitor` choosing probe dialects).
pub trait NetworkInspector<Balance> {
    fn exists(id: NetworkId) -> bool;
    fn is_active(id: NetworkId) -> bool;
    fn min_provider_stake(id: NetworkId) -> Option<Balance>;
    fn verification_mode(id: NetworkId) -> Option<VerificationMode>;
    fn family(id: NetworkId) -> Option<NetworkFamily>;
    fn rpc_dialect(id: NetworkId) -> Option<RpcDialect>;
}

/// Dependency reference counting, called by pallets that attach to a network (providers,
/// service contracts) so a network cannot be removed out from under them.
pub trait NetworkRefCounter {
    /// Increment the dependent count. Fails unless the network is `Active`.
    fn try_attach(id: NetworkId) -> DispatchResult;
    /// Decrement the dependent count (saturating).
    fn detach(id: NetworkId);
}

#[frame::pallet]
pub mod pallet {
    use super::*;

    /// Internal, monotonic primary key for a network.
    pub type NetworkId = u32;

    /// The family a network belongs to. Treated as open/extensible.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum NetworkFamily {
        Substrate,
        Evm,
        Solana,
    }

    /// Which relay a Substrate chain anchors to (informational).
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum RelayKind {
        Polkadot,
        Kusama,
        Paseo,
        Solo,
    }

    /// Light-client maturity for a Substrate chain.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum LightClientSupport {
        Smoldot,
        Full,
        None,
    }

    /// Solana cluster.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum ClusterKind {
        Mainnet,
        Testnet,
        Devnet,
    }

    /// Family-specific canonical identity plus the metadata needed to connect to / verify a chain.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum ChainIdentity {
        Substrate {
            genesis_hash: [u8; 32],
            ss58_prefix: u16,
            relay: Option<RelayKind>,
            light_client: LightClientSupport,
        },
        Evm {
            chain_id: u64,
            genesis_hash: Option<[u8; 32]>,
        },
        Solana {
            genesis_hash: [u8; 32],
            cluster: ClusterKind,
        },
    }

    /// The uniqueness key derived from a [`ChainIdentity`]. The variant tag prevents cross-family
    /// collisions (e.g. an EVM `chain_id` can never alias a Substrate genesis hash).
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum CanonicalKey {
        Substrate([u8; 32]),
        Evm(u64),
        Solana([u8; 32]),
    }

    impl ChainIdentity {
        /// The family implied by this identity variant.
        pub fn family(&self) -> NetworkFamily {
            match self {
                ChainIdentity::Substrate { .. } => NetworkFamily::Substrate,
                ChainIdentity::Evm { .. } => NetworkFamily::Evm,
                ChainIdentity::Solana { .. } => NetworkFamily::Solana,
            }
        }

        /// The uniqueness key for this identity.
        pub fn canonical_key(&self) -> CanonicalKey {
            match self {
                ChainIdentity::Substrate { genesis_hash, .. } => {
                    CanonicalKey::Substrate(*genesis_hash)
                }
                ChainIdentity::Evm { chain_id, .. } => CanonicalKey::Evm(*chain_id),
                ChainIdentity::Solana { genesis_hash, .. } => CanonicalKey::Solana(*genesis_hash),
            }
        }
    }

    /// How strongly a developer can trust a provider's responses for this network.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum VerificationMode {
        /// Cryptographic verification client-side (e.g. Smoldot).
        LightClient,
        /// Verifiable via proofs but not a full light client.
        ProofBased,
        /// No native verification — trust backed by stake + SLA + slashing.
        TrustedAttestation,
    }

    /// RPC method namespace a network speaks (drives SLA probing and contract semantics).
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum RpcDialect {
        SubstrateJsonRpc,
        EthJsonRpc,
        SolanaJsonRpc,
    }

    /// Handle into `pallet-incentive`'s cross-subsidy tier system.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum BootstrapTier {
        None,
        Tier1,
        Tier2,
        Tier3,
    }

    /// Lifecycle status of a network. Generic over block number to stay `T`-free.
    #[derive(
        Clone,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEq,
        Eq,
        RuntimeDebug,
        TypeInfo,
        MaxEncodedLen,
    )]
    pub enum NetworkStatus<BlockNumber> {
        /// Serviceable; new dependents allowed.
        Active,
        /// Emergency stop; blocks new dependents but does not start the removal clock.
        Suspended,
        /// Winding down; removable once `grace_until` passes and no dependents remain.
        Deprecated {
            since: BlockNumber,
            grace_until: BlockNumber,
        },
    }

    /// The stored record for a single network.
    #[derive(
        CloneNoBound,
        Encode,
        Decode,
        DecodeWithMemTracking,
        PartialEqNoBound,
        EqNoBound,
        RuntimeDebugNoBound,
        TypeInfo,
        MaxEncodedLen,
    )]
    #[scale_info(skip_type_params(T))]
    pub struct NetworkInfo<T: Config> {
        pub name: BoundedVec<u8, T::MaxNameLen>,
        pub family: NetworkFamily,
        pub identity: ChainIdentity,
        pub verification: VerificationMode,
        pub rpc_dialect: RpcDialect,
        pub min_provider_stake: T::Balance,
        pub status: NetworkStatus<BlockNumberFor<T>>,
        pub bootstrap_tier: BootstrapTier,
        pub metadata_uri: Option<BoundedVec<u8, T::MaxMetadataUriLen>>,
        pub registered_at: BlockNumberFor<T>,
        pub last_updated: BlockNumberFor<T>,
    }

    #[pallet::config]
    pub trait Config: frame_system::Config {
        /// The overarching runtime event type.
        #[allow(deprecated)]
        type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;

        /// Origin permitted to curate the registry. Bootstrap: Sudo/Root; later: a governance track.
        type RegistryOrigin: EnsureOrigin<Self::RuntimeOrigin>;

        /// Balance type used to express the per-network provider-collateral floor (a stored value).
        type Balance: Parameter + Member + MaxEncodedLen + Copy + Default;

        /// Maximum length of a network's human-readable name.
        #[pallet::constant]
        type MaxNameLen: Get<u32>;

        /// Maximum length of a network's `metadata_uri`.
        #[pallet::constant]
        type MaxMetadataUriLen: Get<u32>;

        /// Default grace window applied by `deprecate_network` when none is supplied.
        #[pallet::constant]
        type DefaultGracePeriod: Get<BlockNumberFor<Self>>;

        /// Dispatchable weights.
        type WeightInfo: WeightInfo;
    }

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    /// Allocator for the next [`NetworkId`].
    #[pallet::storage]
    pub type NextNetworkId<T> = StorageValue<_, NetworkId, ValueQuery>;

    /// The registry: `NetworkId -> NetworkInfo`.
    #[pallet::storage]
    pub type Networks<T: Config> =
        CountedStorageMap<_, Blake2_128Concat, NetworkId, NetworkInfo<T>, OptionQuery>;

    /// Uniqueness guard: `CanonicalKey -> NetworkId`.
    #[pallet::storage]
    pub type NetworkKeyIndex<T> =
        StorageMap<_, Blake2_128Concat, CanonicalKey, NetworkId, OptionQuery>;

    /// Count of dependents (providers + contracts) attached to a network; gates removal.
    #[pallet::storage]
    pub type NetworkRefCount<T> = StorageMap<_, Blake2_128Concat, NetworkId, u32, ValueQuery>;

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        /// A network was registered.
        NetworkRegistered { id: NetworkId },
        /// A network's mutable metadata was updated.
        NetworkUpdated { id: NetworkId },
        /// A network's lifecycle status changed (suspended / reactivated).
        NetworkStatusChanged { id: NetworkId },
        /// A network entered the deprecation grace window.
        NetworkDeprecated {
            id: NetworkId,
            grace_until: BlockNumberFor<T>,
        },
        /// A network was removed from the registry.
        NetworkRemoved { id: NetworkId },
        /// A network's provider-collateral floor changed.
        MinProviderStakeChanged { id: NetworkId },
    }

    #[pallet::error]
    pub enum Error<T> {
        /// A network with this canonical identity already exists.
        NetworkAlreadyExists,
        /// No network with this id.
        NetworkNotFound,
        /// The network is not in the `Active` state required for this action.
        NetworkNotActive,
        /// The network name exceeds `MaxNameLen`.
        NameTooLong,
        /// The metadata URI exceeds `MaxMetadataUriLen`.
        MetadataUriTooLong,
        /// The network must be `Deprecated` before it can be removed.
        NetworkNotDeprecated,
        /// The deprecation grace window has not yet elapsed.
        GracePeriodNotElapsed,
        /// The network still has dependents attached.
        NetworkInUse,
    }

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        /// Register a new network. Privileged origin only.
        #[pallet::call_index(0)]
        #[pallet::weight(T::WeightInfo::register_network())]
        pub fn register_network(
            origin: OriginFor<T>,
            name: Vec<u8>,
            identity: ChainIdentity,
            verification: VerificationMode,
            rpc_dialect: RpcDialect,
            min_provider_stake: T::Balance,
            bootstrap_tier: BootstrapTier,
            metadata_uri: Option<Vec<u8>>,
        ) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            let id = Self::do_register(
                name,
                identity,
                verification,
                rpc_dialect,
                min_provider_stake,
                bootstrap_tier,
                metadata_uri,
            )?;
            Self::deposit_event(Event::NetworkRegistered { id });
            Ok(())
        }

        /// Update a network's mutable metadata. `identity` and `family` are immutable.
        #[pallet::call_index(1)]
        #[pallet::weight(T::WeightInfo::update_network())]
        pub fn update_network(
            origin: OriginFor<T>,
            id: NetworkId,
            name: Option<Vec<u8>>,
            verification: Option<VerificationMode>,
            rpc_dialect: Option<RpcDialect>,
            min_provider_stake: Option<T::Balance>,
            bootstrap_tier: Option<BootstrapTier>,
        ) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            Networks::<T>::try_mutate(id, |maybe| -> DispatchResult {
                let info = maybe.as_mut().ok_or(Error::<T>::NetworkNotFound)?;
                if let Some(n) = name {
                    info.name = n.try_into().map_err(|_| Error::<T>::NameTooLong)?;
                }
                if let Some(v) = verification {
                    info.verification = v;
                }
                if let Some(d) = rpc_dialect {
                    info.rpc_dialect = d;
                }
                if let Some(s) = min_provider_stake {
                    info.min_provider_stake = s;
                }
                if let Some(t) = bootstrap_tier {
                    info.bootstrap_tier = t;
                }
                info.last_updated = frame_system::Pallet::<T>::block_number();
                Ok(())
            })?;
            Self::deposit_event(Event::NetworkUpdated { id });
            Ok(())
        }

        /// Convenience setter for the provider-collateral floor.
        #[pallet::call_index(2)]
        #[pallet::weight(T::WeightInfo::set_min_provider_stake())]
        pub fn set_min_provider_stake(
            origin: OriginFor<T>,
            id: NetworkId,
            amount: T::Balance,
        ) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            Networks::<T>::try_mutate(id, |maybe| -> DispatchResult {
                let info = maybe.as_mut().ok_or(Error::<T>::NetworkNotFound)?;
                info.min_provider_stake = amount;
                info.last_updated = frame_system::Pallet::<T>::block_number();
                Ok(())
            })?;
            Self::deposit_event(Event::MinProviderStakeChanged { id });
            Ok(())
        }

        /// Emergency stop: `Active -> Suspended`.
        #[pallet::call_index(3)]
        #[pallet::weight(T::WeightInfo::suspend_network())]
        pub fn suspend_network(origin: OriginFor<T>, id: NetworkId) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            Networks::<T>::try_mutate(id, |maybe| -> DispatchResult {
                let info = maybe.as_mut().ok_or(Error::<T>::NetworkNotFound)?;
                info.status = NetworkStatus::Suspended;
                info.last_updated = frame_system::Pallet::<T>::block_number();
                Ok(())
            })?;
            Self::deposit_event(Event::NetworkStatusChanged { id });
            Ok(())
        }

        /// Resume a suspended network: `Suspended -> Active`.
        #[pallet::call_index(4)]
        #[pallet::weight(T::WeightInfo::reactivate_network())]
        pub fn reactivate_network(origin: OriginFor<T>, id: NetworkId) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            Networks::<T>::try_mutate(id, |maybe| -> DispatchResult {
                let info = maybe.as_mut().ok_or(Error::<T>::NetworkNotFound)?;
                info.status = NetworkStatus::Active;
                info.last_updated = frame_system::Pallet::<T>::block_number();
                Ok(())
            })?;
            Self::deposit_event(Event::NetworkStatusChanged { id });
            Ok(())
        }

        /// Begin winding a network down: `-> Deprecated { grace_until }`.
        #[pallet::call_index(5)]
        #[pallet::weight(T::WeightInfo::deprecate_network())]
        pub fn deprecate_network(
            origin: OriginFor<T>,
            id: NetworkId,
            grace_period: Option<BlockNumberFor<T>>,
        ) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            let now = frame_system::Pallet::<T>::block_number();
            let grace = grace_period.unwrap_or_else(T::DefaultGracePeriod::get);
            let grace_until = now.saturating_add(grace);
            Networks::<T>::try_mutate(id, |maybe| -> DispatchResult {
                let info = maybe.as_mut().ok_or(Error::<T>::NetworkNotFound)?;
                info.status = NetworkStatus::Deprecated {
                    since: now,
                    grace_until,
                };
                info.last_updated = now;
                Ok(())
            })?;
            Self::deposit_event(Event::NetworkDeprecated { id, grace_until });
            Ok(())
        }

        /// Remove a deprecated network once its grace window has elapsed and it has no dependents.
        #[pallet::call_index(6)]
        #[pallet::weight(T::WeightInfo::remove_network())]
        pub fn remove_network(origin: OriginFor<T>, id: NetworkId) -> DispatchResult {
            T::RegistryOrigin::ensure_origin(origin)?;
            let info = Networks::<T>::get(id).ok_or(Error::<T>::NetworkNotFound)?;
            match info.status {
                NetworkStatus::Deprecated { grace_until, .. } => {
                    let now = frame_system::Pallet::<T>::block_number();
                    ensure!(now >= grace_until, Error::<T>::GracePeriodNotElapsed);
                }
                _ => return Err(Error::<T>::NetworkNotDeprecated.into()),
            }
            ensure!(NetworkRefCount::<T>::get(id) == 0, Error::<T>::NetworkInUse);
            NetworkKeyIndex::<T>::remove(info.identity.canonical_key());
            Networks::<T>::remove(id);
            NetworkRefCount::<T>::remove(id);
            Self::deposit_event(Event::NetworkRemoved { id });
            Ok(())
        }
    }

    impl<T: Config> Pallet<T> {
        /// Shared registration logic (used by the extrinsic; reusable by genesis later).
        pub fn do_register(
            name: Vec<u8>,
            identity: ChainIdentity,
            verification: VerificationMode,
            rpc_dialect: RpcDialect,
            min_provider_stake: T::Balance,
            bootstrap_tier: BootstrapTier,
            metadata_uri: Option<Vec<u8>>,
        ) -> Result<NetworkId, DispatchError> {
            let key = identity.canonical_key();
            ensure!(
                !NetworkKeyIndex::<T>::contains_key(&key),
                Error::<T>::NetworkAlreadyExists
            );

            let bounded_name: BoundedVec<u8, T::MaxNameLen> =
                name.try_into().map_err(|_| Error::<T>::NameTooLong)?;
            let bounded_uri = match metadata_uri {
                Some(u) => Some(
                    BoundedVec::<u8, T::MaxMetadataUriLen>::try_from(u)
                        .map_err(|_| Error::<T>::MetadataUriTooLong)?,
                ),
                None => None,
            };

            let now = frame_system::Pallet::<T>::block_number();
            let id = NextNetworkId::<T>::get();
            let info = NetworkInfo::<T> {
                name: bounded_name,
                family: identity.family(),
                identity: identity.clone(),
                verification,
                rpc_dialect,
                min_provider_stake,
                status: NetworkStatus::Active,
                bootstrap_tier,
                metadata_uri: bounded_uri,
                registered_at: now,
                last_updated: now,
            };

            Networks::<T>::insert(id, info);
            NetworkKeyIndex::<T>::insert(key, id);
            NextNetworkId::<T>::put(id.saturating_add(1));
            Ok(id)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Integration trait implementations for downstream pallets.
// ---------------------------------------------------------------------------------------------

impl<T: Config> NetworkInspector<T::Balance> for Pallet<T> {
    fn exists(id: NetworkId) -> bool {
        Networks::<T>::contains_key(id)
    }

    fn is_active(id: NetworkId) -> bool {
        matches!(
            Networks::<T>::get(id).map(|n| n.status),
            Some(NetworkStatus::Active)
        )
    }

    fn min_provider_stake(id: NetworkId) -> Option<T::Balance> {
        Networks::<T>::get(id).map(|n| n.min_provider_stake)
    }

    fn verification_mode(id: NetworkId) -> Option<VerificationMode> {
        Networks::<T>::get(id).map(|n| n.verification)
    }

    fn family(id: NetworkId) -> Option<NetworkFamily> {
        Networks::<T>::get(id).map(|n| n.family)
    }

    fn rpc_dialect(id: NetworkId) -> Option<RpcDialect> {
        Networks::<T>::get(id).map(|n| n.rpc_dialect)
    }
}

impl<T: Config> NetworkRefCounter for Pallet<T> {
    fn try_attach(id: NetworkId) -> DispatchResult {
        let info = Networks::<T>::get(id).ok_or(Error::<T>::NetworkNotFound)?;
        ensure!(
            matches!(info.status, NetworkStatus::Active),
            Error::<T>::NetworkNotActive
        );
        NetworkRefCount::<T>::mutate(id, |c| *c = c.saturating_add(1));
        Ok(())
    }

    fn detach(id: NetworkId) {
        NetworkRefCount::<T>::mutate(id, |c| *c = c.saturating_sub(1));
    }
}
