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
