# RakshaGrid Parachain Template

## Para ID
`5201` on Paseo testnet

## Node Key
Generate once, keep for all restarts:
```bash
polkadot-omni-node key generate-node-key \
  --file ./data/chains/custom/network/secret_ed25519 \
  --chain specs/paseo/raw_chain_spec.json
```

## Starting the Collator

### Option 1 — External RPC (recommended, no local relay chain sync)
```bash
polkadot-omni-node --collator \
  --chain specs/paseo/raw_chain_spec.json \
  --base-path data \
  --port 40333 \
  --rpc-port 8845 \
  --force-authoring \
  --node-key-file ./data/chains/custom/network/secret_ed25519 \
  --relay-chain-rpc-urls wss://paseo.dotters.network
```

### Option 2 — Warp sync (embedded relay chain)
```bash
polkadot-omni-node --collator \
  --chain specs/paseo/raw_chain_spec.json \
  --base-path data \
  --port 40333 \
  --rpc-port 8845 \
  --force-authoring \
  --node-key-file ./data/chains/custom/network/secret_ed25519 \
  -- \
  --sync warp \
  --chain paseo \
  --port 50343 \
  --rpc-port 9988
```

## RPC Endpoints
| Endpoint | What it is |
|---|---|
| `ws://127.0.0.1:8845` | RakshaGrid parachain |
| `ws://127.0.0.1:9988` | Paseo relay chain (Option 2 only) |

## Building the Runtime
```bash
cargo build --release -p parachain-template-runtime
```

## Benchmarking (Weight Generation)

Follows the official Polkadot SDK flow (see the
[Benchmark Your Pallet tutorial](https://docs.polkadot.com/tutorials/polkadot-sdk/parachains/zero-to-hero/pallet-benchmarking/)).
Registered pallets live in `runtime/src/benchmarks.rs` (`define_benchmarks!`), currently including
`pallet_network_registry`. The benchmark code itself is in each pallet's `src/benchmarking.rs`
(gated behind `#[cfg(feature = "runtime-benchmarks")]`).

**Tooling:** the official benchmark tool is `frame-omni-bencher` (not `polkadot-omni-node`):
```bash
cargo install frame-omni-bencher --locked
```

### 1. Build the benchmarking runtime
```bash
SKIP_PALLET_REVIVE_FIXTURES=1 cargo build --release \
  -p parachain-template-runtime --features runtime-benchmarks
```

> **On `SKIP_PALLET_REVIVE_FIXTURES`:** the official docs build with a plain
> `cargo build --release --features runtime-benchmarks` and require no Solidity toolchain. Our
> build transitively pulls `pallet-revive-fixtures` (via the `polkadot-sdk/runtime-benchmarks`
> umbrella feature), whose build script invokes `solc` + `resolc`. RakshaGrid ships **no**
> `pallet-revive` (D-002: FRAME pallets, no contracts), so those fixtures are never benchmarked —
> `SKIP_PALLET_REVIVE_FIXTURES=1` is that dependency's own built-in bypass. **Do not install
> solc/resolc**; there is no benchmark here that needs them.

### 2. Generate weights for pallet-network-registry
Benchmarks run against the compiled WASM (note: plain `.wasm`, not `.compact.compressed.wasm`).

**Always pass `--template .maintain/frame-umbrella-weight-template.hbs`.** Our pallets use the
`frame` **umbrella** crate, so `weights.rs` must `use frame::weights_prelude::*` and define the
`WeightInfo` trait + `SubstrateWeight<T>` + `impl WeightInfo for ()` itself. The default
(non-umbrella) template emits `use frame_support::…` and a bare `WeightInfo` struct instead —
which does **not** compile here and silently drops the trait `lib.rs`/runtime/mock depend on.

```bash
frame-omni-bencher v1 benchmark pallet \
  --runtime ./target/release/wbuild/parachain-template-runtime/parachain_template_runtime.wasm \
  --pallet pallet_network_registry \
  --extrinsic '' \
  --steps 50 --repeat 20 \
  --template .maintain/frame-umbrella-weight-template.hbs \
  --output pallets/network-registry/src/weights.rs
```

`.maintain/frame-umbrella-weight-template.hbs` is vendored from polkadot-sdk
(`substrate/.maintain/`, tag `polkadot-stable2603-3`).

Weights for `pallet-network-registry` were generated 2026-06-02 on a Mac mini (arm64). Re-run on
the target reference hardware before mainnet, and after any change to the pallet's storage layout
or extrinsic logic.

## Generating the Chain Spec
```bash
# 1. Build plain spec (outputs to chain_spec.json, then move to specs/paseo/)
chain-spec-builder create -t development \
  --relay-chain paseo \
  --para-id 5201 \
  --runtime ./target/release/wbuild/parachain-template-runtime/parachain_template_runtime.compact.compressed.wasm \
  named-preset rakshagrid
mv chain_spec.json specs/paseo/chain_spec.json

# 2. Convert to raw
chain-spec-builder convert-to-raw specs/paseo/chain_spec.json
mv chain_spec_raw.json specs/paseo/raw_chain_spec.json
```

## Token
- **Symbol:** `RKGD`
- **Decimals:** `12`

## Stopping the Node
```bash
pkill -f polkadot-omni-node
```

## Logs
When running in background, logs are at `/tmp/rakshagrid-node.log`.

## Coretime Status

Para 5201 has bulk coretime on **cores 34 and 35**, activating at timeslice **150,812** (~2026-06-12).

**Current:** Running on **on-demand coretime** via `onDemand.placeOrderKeepAlive` on Paseo relay chain.
Each order produces one block. Place orders manually via Polkadot.js Apps → Developer → Extrinsics → onDemand → placeOrderKeepAlive.
- **maxAmount**: e.g. `1000000000000`
- **paraId**: `5201`

Once bulk coretime activates at timeslice 150,812, block production will switch automatically — no collator restart needed.

For how to check para lifecycle, workplan, and block-production readiness via raw RPC:
→ `../mastering/parachain-status-checks.md`
