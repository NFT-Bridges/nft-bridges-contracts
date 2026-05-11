# Solana Bridge Operational Guide

> **Audience.** Whoever owns this codebase now (you and Claude) needs to be able to read this and run the system without help from the original author. Companion to `BRIDGE_INTERFACE.md` (the design spec) and `DEVNET.md` (the current devnet state).
>
> **Date.** 2026-05-11. Source-of-truth snapshot is the `solana-bridge-codex-build-test` branch of `NFT-Bridges/nft-bridges-contracts`, identical to local `~/Desktop/shared-with-claude/Solana_Bridge/`.

## 1. What this system is

Two Anchor programs on Solana that together act as the Solana end of an EVM-Solana NFT bridge using Chainlink CCIP for transport and Metaplex Bubblegum for compressed-NFT custody.

```
                ┌───────────────────────────────────────────┐
                │                CHAINLINK CCIP             │
                │   (router on each chain, off-chain DON    │
                │     delivers messages between chains)     │
                └────────────┬──────────────────┬───────────┘
                             │                  │
        EVM->Solana          │                  │       Solana->EVM
        Chainlink DON        │                  │       handled by
        delivers             ▼                  │       Program B
        directly                                │       (direct CCIP send)
                  ┌────────────────────┐        │
                  │  Program A         │        │
                  │  ccip_basic_       │        │
                  │  receiver          │        │
                  │  2Mh7a7oB...52N9   │        │
                  │                    │        │
                  │  - verify offramp  │        │
                  │  - verify route    │        │
                  │  - decode SBV1     │        │
                  │  - replay receipt  │        │
                  │  - [TODO] CPI to B │        │
                  └─────────┬──────────┘        │
                            │ CPI (gated by      │
                            │ caller_state PDA)  │
                            ▼                    │
                  ┌────────────────────┐         │
                  │  Program B         │         │
                  │  business_logic    │         │
                  │  whQQhsqB...vepx   │◄────────┘
                  │                    │   user signs
                  │  - cNFT mint via   │   push_to_bridge_mod
                  │  - Bubblegum       │
                  │  - cNFT release    │
                  │  - vault, fees     │
                  │  - direct CCIP     │
                  │    send for        │
                  │    outbound        │
                  └────────────────────┘
```

**Key insight.** Program A does the trust boundary (offramp auth, route auth, replay). Program B owns Bubblegum and lamport custody. The split is intentional: Bubblegum's account list is heavy and the CCIP receiver authority should be a small audit surface.

## 2. Live state on Solana devnet (as of 2026-05-11)

All addresses verified by RPC `getAccountInfo` on devnet. Values come from `DEVNET.md` plus a fresh audit; addresses confirmed executable / present.

| Component | Pubkey | Status |
|---|---|---|
| Receiver program (Program A) | `2Mh7a7oB7JAZPTpHXAf1xaNDK1ecPv3yLptQfHPV52N9` | Deployed, executable |
| Asset program (Program B) | `whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx` | Deployed, executable |
| Upgrade authority (both programs) | `6CP9PQgEnBrrWGWXsn5Do6KQLqzH9i39WvZiKEfd2HjG` | Selvanath's local key. **Not in our hands.** |
| Receiver `state` PDA | derived from `[STATE_SEED]` under Program A | Initialized (owner = Selvanath, router = CCIP router, asset_program = B) |
| Receiver `messages_storage` PDA | derived from `[MESSAGES_STORAGE_SEED]` | Initialized |
| Receiver `caller_state` PDA | derived from `[ccip_router_state]` under A | Initialized. **Critical**: this PDA is the signer for the CPI from A to B. |
| Receiver `route_config` for Base Sepolia + OLD sender | derived from `[route, selector_le, 0x...e23ec...29494]` | Initialized. **Points at a defunct V2 deployment, not ours.** |
| Asset `owner` PDA | `[Owner]` | Initialized (owner = Selvanath) |
| Asset `vault` PDA (lamport custody) | `[VAULT]` | Initialized |
| Asset `fee_details` PDA | `[Fee_Details]` | Initialized |
| Asset `bridge_pda` (cNFT custodian) | `[Bridge]` | Initialized (created lazily by `create_collection_nft2`) |
| Bubblegum tree | `AHNt1T5zEjTGj3uxxpxyBj56brcyxziun5rKgbS5WVC9` | Created, depth 14, buffer 64 |
| Wrapped collection mint | `SPNN4XeMu8KSaQ8R9ocjaBCyzTLqpaZbA6JBw2E8fXW` | Created (for `0xffde8c9f...999065`, **not our test NFT**) |
| Collection metadata | `Cti7pD9ewBxM8sWdkPQw1pa3BZRdTVCWFyVnnhQhN7mk` | Created |
| Master edition | `AE4RFfNEKFLLpV2R2sZJ3AbqweL5U35LJt9pM4BH6YKN` | Created |
| `collection_info` PDA | `FmhpTY69wdjFzyLZW5WCNSgmp9DbvjaryAydyWDanmiM` | Created, points at the above |

### What this means for "is the Solana side ready?"

**No.** Three concrete blockers, ordered by severity:

1. **Program A does not actually mint anything on inbound.** `src/instructions/ccip_receive.rs` lines 113-122 carry a `TODO(issue-4 / issue-5): dispatch to asset program` and `Ok(())`. Today an inbound EVM->Solana message decodes successfully, writes a replay receipt, emits events, and returns. **No wrapped cNFT is minted.** This is the single biggest gap.
2. **The route on the receiver points at the WRONG EVM V2 sender.** `0xe23ecedbc10b3bf4846ad882b90740d577a29494` is a defunct UUPS proxy on Base Sepolia (verified: bytecode is OZ ERC1967Proxy boilerplate; the current V2 BridgeManager is at `0x9C7B3b8eCc09f5961C9F25b7f66aCce69b032651`). Until we add a route for the live sender, all inbound CCIP messages from the live V2 revert with `RouteNotAllowed`.
3. **The wrapped collection is registered for a different origin contract.** `0xffde8c9f6a465aadb726f0d400f8d8ce3f999065` (the `devnet_setup.sh` default), not `0x51FEE499baD37DDAF9958a0ddc6EEAB7A7811A60` (our TestBridgeNFT). The asset program keys collections by `(origin_chain, origin_contract_address)` hash; our address has no `collection_info` PDA.

Plus, several softer issues (security holes in `pull_from_bridge`, duplicated functions, dead `business_logic_src/`) covered in §7.

## 3. Program A: `ccip_basic_receiver` (`src/`)

Anchor program, 13 files, ~1,300 LOC including tests. Lives at `2Mh7a7oB7JAZPTpHXAf1xaNDK1ecPv3yLptQfHPV52N9` on devnet.

### Files

| File | Lines | What it holds |
|---|---|---|
| `src/lib.rs` | 101 | `#[program]` mod, the 7 instruction entry points |
| `src/state.rs` | 117 | `BaseState`, `MessagesStorage`, `Any2SVMMessage`, `RouteConfig`, `MessageReceipt`, `ExecutionStatus` enum |
| `src/wire.rs` | 478 | SBV1 codec. The trust boundary with the EVM side. Heavily tested. |
| `src/context.rs` | 293 | All `#[derive(Accounts)]` structs and PDA seed wiring |
| `src/constants.rs` | 25 | Seed constants |
| `src/error.rs` | 50 | `CCIPReceiverError` variants |
| `src/events.rs` | 62 | `ReceiverInitialized`, `MessageReceived`, `RouteConfigured`, `MessageStatusChanged`, etc. |
| `src/instructions/initialize.rs` | 29 | Owner + router + asset_program |
| `src/instructions/initialize_resources.rs` | 13 | Messages storage + token_admin + caller_state |
| `src/instructions/set_route.rs` | 28 | Per-(selector, sender) route config |
| `src/instructions/ccip_receive.rs` | 123 | **The inbound path. Has TODO.** |
| `src/instructions/get_latest_message.rs` | 17 | Read-only debug helper |
| `src/instructions/withdraw_tokens.rs` | 58 | Owner-only token rescue from receiver-owned ATAs |
| `tests/receiver_integration.rs` | (not yet read) | Local-validator integration tests |

### Instructions

#### `initialize(router, asset_program)`

Inits the `state` PDA. Stores `owner = payer`, `router = CCIP router program id`, `asset_program = Program B id`. Called once. PDA seed: `[STATE_SEED]` (`b"state"`).

#### `initialize_resources()`

Inits `messages_storage`, `token_admin`, `caller_state` PDAs. `caller_state` is critical: it's the PDA at seed `[b"ccip_router_state"]` under Program A, and Program B verifies CPI from A by checking the signer matches this PDA. Called once.

#### `set_route(source_chain_selector, sender, enabled)`

Owner-gated. Creates or updates a `route_config` PDA at seed `[b"route", selector_le, sender]`. The receiver later checks that any inbound CCIP message hits this exact PDA, so the route must be added for every (chain_selector, sender_bytes) pair we want to accept. For EVM senders, `sender` is the 32-byte zero-padded EVM address.

**Operational note.** Setting `enabled = false` later doesn't delete the PDA; it just flips the flag. There's no instruction to close a route_config PDA, but a follow-up `set_route(..., false)` works.

#### `ccip_receive(message: Any2SVMMessage)` — the trust boundary

Account list (from `src/context.rs`):
- `authority` (signer) — PDA derived as `[EXTERNAL_EXECUTION_CONFIG_SEED, crate::ID]` under the offramp program. Only Chainlink's offramp can sign as this PDA.
- `offramp_program` — used to derive the above PDA + the `allowed_offramp` PDA.
- `allowed_offramp` — PDA derived as `[ALLOWED_OFFRAMP, selector_le, offramp]` under the **router** program. Must be owned by the router. If it isn't, the router has not whitelisted this offramp; reverts.
- `state` — Program A's `[STATE_SEED]` PDA.
- `route_config` — must exist (was set via `set_route`) and have `enabled == true`.
- `messages_storage` — observability scratch.
- `message_receipt` — `init_if_needed` PDA at seed `[receipt, message_id]`. Replay protection.
- `caller_state` — Program A's signer PDA (for CPI to Program B; will be needed once issue 4/5 lands).
- `asset_program` — must equal `state.asset_program`.
- `destination_owner` — final cNFT recipient.
- `fee_payer` — pays rent for `message_receipt`.
- `system_program`.

The handler today (after issue 1's SBV1 work):
1. Bounds-checks `message.data.len()`, `message.token_amounts.len()`, `message.sender.len()`.
2. Decodes `message.data` as SBV1. Logs payload fields.
3. Emits `MessageReceived`.
4. Asserts the `message_receipt` is brand-new (uninitialized); else `MessageAlreadyProcessed`.
5. Writes receipt fields: source_chain_selector, status = Received, sender, sender_len.
6. Emits `MessageStatusChanged { status: 0 /* Received */ }`.
7. **TODO** — does NOT call into Program B. Should: dispatch based on `payload.token_standard` and call `asset_program::mint_compressed_nft` (or `pull_from_bridge` for return path), then update receipt status to `Executed` or `Failed`.

#### `get_latest_message()` — read-only view of `messages_storage`.

#### `withdraw_tokens(amount, decimals)`

Owner-only. Rescue tokens from a program-owned ATA via the `token_admin` PDA signer. Unused in the bridge flow proper.

#### `close_storage()` — Anchor closes `state` and `messages_storage`, refunds rent to owner. For tear-down.

### PDAs (Program A)

| PDA | Seeds | Purpose |
|---|---|---|
| `state` | `[b"state"]` | Owner, router, asset_program pointer |
| `messages_storage` | `[b"messages_storage"]` | Last message + count (debug only) |
| `token_admin` | `[b"token_admin"]` | Holds authority over receiver-owned token accounts |
| `caller_state` | `[b"ccip_router_state"]` | **Signer for CPI from A to B**. Trust transfer to asset side. |
| `route_config` | `[b"route", selector_le, sender]` | Allowlisted (source_chain, sender) pairs |
| `message_receipt` | `[b"receipt", message_id]` | Replay protection per inbound message |

### SBV1 wire format (`src/wire.rs`)

This is the trust boundary with the EVM side. **Do not change it without paired EVM PR.** Layout for EVM -> Solana direction (read by `Sbv1Message::decode`):

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic = `"SBV1"` (0x53425631) |
| 4 | 1 | version (must be 1) |
| 5 | 20 | `source_collection` (EVM address) |
| 25 | 32 | `dest_collection` (Solana pubkey) |
| 57 | 1 | `token_standard` (0=ERC721, 1=ERC1155, 2=RWA) |
| 58 | 4 | `token_ids.len` (u32 LE) |
| 62 | 32*N | `token_ids` (each: 32-byte uint256 LE) |
| ... | 4 | `amounts.len` (u32 LE) |
| ... | 32*M | `amounts` |
| ... | 20 | `sender` (EVM address) |
| ... | 32 | `receiver` (Solana pubkey) |
| ... | 4 | `bridge_tx_id.len` |
| ... | K | `bridge_tx_id` (UTF-8) |
| ... | 4 | `rwa_standard_id` (u32 LE) |

Round-tripped in 10 unit tests including a golden-payload test. **EVM-side encoder lives in `Bridge_EVM_SOL/src/libraries/BridgeUtils.sol`**; field order and types match.

## 4. Program B: `anchor_compressed_nft` (`business_logic/`)

Anchor program, ~2,000 LOC. Lives at `whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx` on devnet.

### Instructions

| Instruction | Caller | Purpose |
|---|---|---|
| `initialize(new_owner, fee_receiver, fee_lamports, fund_amount)` | anyone (one-shot) | Creates owner_pda, fee_details, vault. Requires `authority` signer to equal `new_owner`. |
| `create_vault(fund_amount)` | owner | Idempotent vault recreation + optional fund. |
| `withdraw_from_vault(amount)` | owner | Pull lamports out of `[VAULT]`. Keeps at least 1 lamport. |
| `init_owner(new_owner)` | anyone (one-shot) | Sets the owner PDA. Older path; superseded by `initialize`. |
| `transfer_ownership(new_owner)` | current owner | Rotate the owner pubkey. |
| `create_fee_details_handler(fee_receiver, fee_lamports)` | owner | Initial fee config. |
| `update_fee_details_handler(new_fee_receiver?, new_fee_lamports?)` | owner | Update fee config. |
| `create_message_new(nftid, src_coll_address, status, destination_address)` | **receiver's `caller_state` PDA** | Inbound message bookkeeping. **Idempotent.** Account constraint: `owner = CCIP_RECIEVER_PROGRAM` on `caller_state`. |
| `delete_message(id, src_coll_address)` | (placeholder) | **No-op currently.** Function body is `Ok(())`. Probably for future cleanup. |
| `store_collection_info(collection_mint, merkle_tree, collection_metadata, collection_master_edition, origin_chain, origin_contract_address, base_uri, base_name, symbol, src_chain)` | anyone with `user` signer | Creates `collection_info` PDA at `[Collection_Info, origin_chain, hash(origin_contract_address.lowercase())]`. |
| `create_collection_nft2(uri, name, symbol, origin_chain, origin_contract_address)` | owner | Creates the collection mint + metadata account (Metaplex). |
| `mint_collection_token(origin_chain, origin_contract_address)` | owner | Mints 1 collection token to `collection_token_account`. |
| `create_collection_master_edition(origin_chain, origin_contract_address)` | owner | Creates the master edition. |
| `mint_compressed_nft(nftid, origin_chain, origin_contract_address)` | **receiver's `caller_state` PDA** (signer) | **Inbound mint of wrapped cNFT** via Bubblegum `MintToCollectionV1`. Reverts if `collection_info.src_chain == "SOL"` (can't mint a Solana-origin cNFT on Solana). |
| `push_to_bridge_mod(root, data_hash, creator_hash, nonce, index, router_ix_data, amount)` | leaf_owner + leaf_delegate (signers) | **Outbound: user transfers cNFT to `bridge_pda` custody, pays `amount` to fee `to`, then directly invokes the Solana CCIP router's `ccip_send` with `router_ix_data`. 18 account metas to the router. Authority signer is the user.** |
| `push_to_bridge_modified` | same as above | **DUPLICATE of `push_to_bridge_mod` with one tweak**: the router CPI is signed by `vault_pda` (via `invoke_signed`) instead of by the user. Almost identical otherwise. Code smell. |
| `pull_from_bridge(root, data_hash, creator_hash, nonce, index, nftid, origin_chain, origin_contract_address)` | **anyone** | **Return path: bridge releases cNFT from `bridge_pda` custody back to `new_leaf_owner`. Authorization checks are COMMENTED OUT (lines 1122-1145). SECURITY HOLE.** |

### PDAs (Program B)

| PDA | Seeds | Purpose |
|---|---|---|
| `owner` | `[b"Owner"]` | Single-owner gate for admin ops |
| `vault` | `[b"VAULT"]` | Lamport custody (system account) |
| `fee_details` | `[b"Fee_Details"]` | Fee config |
| `bridge_pda` | `[b"Bridge"]` | cNFT custodian + collection mint authority |
| `collection_mint` | `[b"Collection", origin_chain, hash(origin_contract.lower())]` | Per-collection wrapped mint |
| `collection_info` | `[b"Collection_Info", origin_chain, hash(origin_contract.lower())]` | Stores the 4 collection pubkeys + base_uri/name/symbol/src_chain |
| `message_pda` | `[b"Msg", nftid_le, hash(src_coll_address.lower())]` | Per-message bookkeeping (created via CPI from receiver) |

### Outbound CCIP send (Solana -> EVM)

The Solana side **directly** builds and dispatches the CCIP `ccip_send` instruction via `solana_program::program::invoke` (or `invoke_signed`). The 18-account list expected by the Chainlink router on Solana is hardcoded in `push_to_bridge_mod` (lines 1029-1070) and `push_to_bridge_modified` (lines 864-905). The client passes pre-encoded `router_ix_data: Vec<u8>` as the instruction body.

**This is implemented.** Outbound Solana -> EVM should work end-to-end once the user wallet has the right inputs and the route is wired on the EVM side. It needs:
- A live, owned cNFT in the source tree.
- Leaf proof inputs (`root`, `data_hash`, `creator_hash`, `nonce`, `index`).
- A correctly-encoded `router_ix_data` that's a Borsh-encoded `ccip_send` arg.
- The 18 router-context accounts derived for the destination selector and fee mode.

That last bit is the operational pain point: the client (or us) has to derive all 18 PDAs correctly. There's no SDK in the repo yet. **Building that SDK is one of the next concrete tasks.**

### Security holes (must fix before going live)

1. **`pull_from_bridge` has no caller authorization** (lines 1122-1145 commented out). Anyone who knows or can fetch a leaf's proof can pull a custodied cNFT to themselves. **This is the equivalent of "anyone can withdraw."** Must re-enable: signer match, nftid match, origin_contract match, plus add a `caller_state` signer check so only CPI from receiver can trigger releases. See §8 for the fix plan.
2. **`pull_from_bridge` PDA has no replay protection.** Even with the above fixed, a Bubblegum tree write to an unstable leaf could be invoked twice. The receipt PDA from Program A's side provides this if releases are gated on a receiver CPI, which is what the fix in #1 should enforce.
3. **`create_message_new` is idempotent and "soft" on mismatch** (lines 256-282). If a replayed message PDA's stored data doesn't match the incoming params, it logs and silently returns `Ok(())`. This is intentional (prevents stuck retries) but means the receiver can't tell whether the message bookkeeping succeeded vs. was a duplicate. Worth knowing.

## 5. Dependencies and pinning

From `Cargo.toml` of both programs:

| Dep | Pin | Notes |
|---|---|---|
| `anchor-lang` | 0.30.1 | Anchor framework |
| `anchor-spl` | 0.30.1 | SPL token + metadata helpers |
| `borsh` | 0.10.4 | Borsh for SBV1 codec |
| `mpl-bubblegum` | (in `Cargo.lock`) | Bubblegum compressed-NFT CPIs |
| `mpl-token-metadata` | (in `Cargo.lock`) | Metaplex token metadata |
| `spl-account-compression` | (in `Cargo.lock`) | Concurrent merkle tree |
| `solana-program` | 1.18.26 (dev only) | Pinned via dev-deps |
| `solana-sdk` | 1.18.26 (dev only) | Tests |
| `tokio` | 1 | Tests |

**Action item.** The exact `mpl-bubblegum` and `spl-account-compression` versions are in `Cargo.lock` but not surfaced as constraints. When we redeploy fresh under our keys, lock these explicitly in `Cargo.toml` to avoid silent upgrades during a future `cargo update`.

## 6. Operational tooling: `devnet_admin` CLI

Rust binary at `devnet_admin/`, ~661 LOC. Build with `cargo build --manifest-path devnet_admin/Cargo.toml`. Binary path: `devnet_admin/target/debug/solana-bridge-devnet-admin`.

### Subcommands (all positional args)

| Command | Args | Purpose |
|---|---|---|
| `receiver-init <rpc> <keypair> <router_pubkey> <asset_program_pubkey>` | one-shot | Init Program A state |
| `receiver-init-resources <rpc> <keypair>` | one-shot | Init messages_storage, token_admin, caller_state |
| `receiver-set-route <rpc> <keypair> <selector> <sender_hex_or_utf8> <enabled>` | per route | Add or flip a route_config |
| `asset-init <rpc> <keypair> <fee_receiver> <fee_lamports> <fund_amount>` | one-shot | Init Program B owner + fee + vault |
| `asset-bootstrap-owner <rpc> <keypair> <fee_receiver> <fee_lamports>` | idempotent | Either init or update owner + fee, depending on what already exists |
| `tree-create <rpc> <keypair> <tree_keypair_path> [depth] [buffer]` | per tree | Bubblegum tree create. Saves keypair to `tree_keypair_path`. Default depth=14, buffer=64. |
| `asset-create-collection <rpc> <keypair> <uri> <name> <symbol> <origin_chain> <origin_contract>` | per collection | `create_collection_nft2` |
| `asset-mint-collection-token <rpc> <keypair> <origin_chain> <origin_contract>` | per collection | Mint 1 collection token |
| `asset-create-master-edition <rpc> <keypair> <origin_chain> <origin_contract>` | per collection | Master edition |
| `asset-store-collection-info <rpc> <keypair> <tree> <origin_chain> <origin_contract> <base_uri> <base_name> <symbol> <src_chain>` | per collection | Store collection_info PDA |

### Wrapper script

`scripts/devnet_setup.sh` runs all of the above in the correct order for a fresh devnet bring-up. Env vars to override defaults:

```
RPC_URL                  default https://api.devnet.solana.com
KEYPAIR                  default ~/.config/solana/id.json
ROUTER_PROGRAM           default Ccip842gzYHhvdDkSyi2YVCoAWPbYJoApMFzSxQroE9C
ASSET_PROGRAM            default whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx
SOURCE_CHAIN_SELECTOR    default 10344971235874465080 (Base Sepolia)
SOURCE_SENDER_HEX        default empty (skips set_route)
FEE_RECEIVER             default = solana address of $KEYPAIR
FEE_LAMPORTS             default 1000000 (0.001 SOL)
FUND_AMOUNT              default 10000000 (0.01 SOL)
TREE_KEYPAIR             default scripts/devnet-tree-base-sepolia.json
TREE_MAX_DEPTH           default 14
TREE_MAX_BUFFER_SIZE     default 64
ORIGIN_CHAIN             default 10344971235874465080 (selector as STRING)
ORIGIN_CONTRACT_ADDRESS  default 0xffde8c9f6a465aadb726f0d400f8d8ce3f999065
COLLECTION_URI           default "https://example.com/base-sepolia-collection.json"
COLLECTION_NAME          default "Base Sepolia Bridge Collection"
COLLECTION_SYMBOL        default BSBC
BASE_URI                 default "https://example.com/base-sepolia/"
BASE_NAME                default "Base Sepolia Bridge NFT"
SRC_CHAIN_KIND           default EVM
```

### Sanity check tool

`scripts/devnet_readiness.sh` verifies that the on-disk deploy keypairs match the `declare_id!` constants, then runs `cargo test` + `cargo build-sbf` for both programs. Run this before any deploy.

### `business_logic_src/` is dead code

The directory contains an older snapshot of Program B (declare_id `4SNoCE7JVrUVMkCnqJCd2pUMu3h677V7vZjaU9EsBnCY`, no longer deployed). Diff vs. `business_logic/src/lib.rs` shows it predates the current vault PDA design and the caller_state CPI gate. **Should be deleted in our first cleanup PR.** Keeping it confuses Cargo (multiple `Cargo.toml`s) and confuses any future audit.

## 7. Fresh devnet bring-up (the operational runbook)

When we redeploy under our own keys (see §8 plan), the order is:

1. **Generate fresh program keypairs.**
   ```bash
   solana-keygen new -o ~/.solana-keys/bridge-receiver.json
   solana-keygen new -o ~/.solana-keys/bridge-asset.json
   ```

2. **Update `declare_id!` in source.** Edit `src/lib.rs` and `business_logic/src/lib.rs`, plus the `CCIP_RECIEVER_PROGRAM` constant in `business_logic/src/lib.rs`. Verify with `scripts/devnet_readiness.sh`.

3. **Build and deploy.**
   ```bash
   cargo build-sbf --manifest-path Cargo.toml
   cargo build-sbf --manifest-path business_logic/Cargo.toml
   solana program deploy target/deploy/ccip_basic_receiver.so \
     --keypair ~/.solana-keys/upgrade-authority.json \
     --program-id ~/.solana-keys/bridge-receiver.json \
     --url https://api.devnet.solana.com
   solana program deploy business_logic/target/deploy/anchor_compressed_nft.so \
     --keypair ~/.solana-keys/upgrade-authority.json \
     --program-id ~/.solana-keys/bridge-asset.json \
     --url https://api.devnet.solana.com
   ```
   Costs ~3-5 SOL each (deploys reserve rent based on bytecode size, depth-of-program). The upgrade authority key from step 1 stays in your hands.

4. **Run `scripts/devnet_setup.sh`** with environment overrides for our V2 sender and our TestBridgeNFT:
   ```bash
   export ASSET_PROGRAM=<new receiver pubkey>
   export SOURCE_SENDER_HEX=0x0000000000000000000000009c7b3b8ecc09f5961c9f25b7f66acce69b032651
   export ORIGIN_CONTRACT_ADDRESS=0x51FEE499baD37DDAF9958a0ddc6EEAB7A7811A60
   export COLLECTION_NAME="TBNFT Bridge Collection"
   export COLLECTION_SYMBOL="TBNFT-W"
   export BASE_NAME="TBNFT Wrapped"
   ./scripts/devnet_setup.sh
   ```
   Captures the new tree pubkey + new collection mint.

5. **Re-wire the EVM side.** Three admin txs on Base Sepolia BridgeManager:
   - `setSolanaCcipReceiver(<new Program A bytes32>)`
   - `setSolanaCcipSender(<new Program A bytes32>)`
   - `setCcipSolanaCollection(0x51FEE499..., <new collection_info PDA bytes32>)`

   Plus on `SvmRouteEngine`: `setCollectionConfig` with the new compute_units, writableBitmap, tokenReceiver, and common accounts list.

6. **First inbound canary**: send a CCIP message from Base Sepolia. Watch the receiver logs for the `MessageReceived` event. **Until issue 4/5 lands, the wrapped cNFT will NOT be minted.** Use this canary to verify the receiver path itself (route, replay, decode).

7. **First outbound canary** (after we own a cNFT in the tree): call `push_to_bridge_mod` from a test wallet. Should custody the cNFT in `bridge_pda` and emit a CCIP message that the EVM side receives and processes.

## 8. Outstanding work (the plan-of-record)

Ordered roughly by dependency. Each item gets a separate PR.

### Stage 1 - take ownership (1-2 days)

| # | Task | Files | Risk |
|---|---|---|---|
| 1.1 | Generate fresh upgrade-authority keypair (NOT in repo; private) | n/a | Low |
| 1.2 | Generate fresh program keypairs for receiver + asset | n/a | Low |
| 1.3 | Update `declare_id!` in `src/lib.rs` and `business_logic/src/lib.rs` + `CCIP_RECIEVER_PROGRAM` const | 2 files | Low |
| 1.4 | Delete `business_logic_src/` (dead older copy) | dir | Low |
| 1.5 | Delete `push_to_bridge_modified` (duplicate of `push_to_bridge_mod`) | `business_logic/src/lib.rs` | Low (verify no callers) |
| 1.6 | Add explicit version pins for `mpl-bubblegum` and `spl-account-compression` in `Cargo.toml` | 2 files | Low |
| 1.7 | Build + deploy both programs to devnet under our keys | bytecode | Low (devnet) |
| 1.8 | Update `DEVNET.md` with new addresses + ownership note | 1 file | Low |

### Stage 2 - close the inbound trust hole (3-5 days, **critical path**)

| # | Task | Files | Risk |
|---|---|---|---|
| 2.1 | Implement `ccip_receive` dispatch to Program B for ERC-721 single-token inbound | `src/instructions/ccip_receive.rs`, `src/context.rs` (accounts struct) | **High** - trust boundary |
| 2.2 | Translate SBV1 `token_ids[0]` (32-byte LE) to `nftid: u64` for Program B; reject overflow | same | Medium |
| 2.3 | Pass `remaining_accounts` from `ccip_receive` to Program B's `mint_compressed_nft` (14 accounts per the BRIDGE_INTERFACE spec) | same | Medium |
| 2.4 | Update receipt status to `Executed` on success, `Failed` on CPI revert | same | Low |
| 2.5 | Write a bankrun integration test: full SBV1 payload -> CPI -> Bubblegum mint -> verify leaf | `tests/` | Medium |

### Stage 3 - close the outbound trust hole (2-3 days)

| # | Task | Files | Risk |
|---|---|---|---|
| 3.1 | Re-enable `pull_from_bridge` auth checks: destination_owner = expected, nftid match, origin_contract match | `business_logic/src/lib.rs` lines 1122-1145 | **High** - currently anyone can pull |
| 3.2 | Add `caller_state` PDA signer gate to `pull_from_bridge` (only CPI from receiver allowed) | same + accounts struct | High |
| 3.3 | Add `delete_message` real implementation (currently no-op) to close `message_pda` after Executed | same | Low |
| 3.4 | Bankrun test: unauthorized `pull_from_bridge` reverts; CPI-from-receiver `pull_from_bridge` succeeds | `tests/` | Medium |

### Stage 4 - operational SDK (3-5 days)

| # | Task | Files | Risk |
|---|---|---|---|
| 4.1 | TypeScript helper to derive all 18 router-context accounts for `push_to_bridge_mod` | new `sdk/` dir | Medium |
| 4.2 | TypeScript helper to encode `router_ix_data` (Borsh `ccip_send` args) | same | Medium |
| 4.3 | TypeScript helper to fetch Bubblegum leaf proof for a given asset | same | Low |
| 4.4 | TS CLI: `bridge-cli send-to-evm --collection ... --token-id ... --recipient ...` | same | Medium |
| 4.5 | TS CLI: `bridge-cli setup-collection` (replaces the bash + Rust admin combo) | same | Medium |

### Stage 5 - end-to-end canaries (2-3 days)

| # | Task |
|---|---|
| 5.1 | First Base Sepolia -> Solana devnet send. Verify wrapped cNFT minted to test wallet. |
| 5.2 | Second send with different token id. Verify two distinct leaves in the tree. |
| 5.3 | First Solana -> Base Sepolia send (return path). Verify cNFT custodied in `bridge_pda`, CCIP message arrives on EVM side, EVM side unlocks the original NFT. |
| 5.4 | Single test multi-NFT (2-3 token batch). Verify per-NFT execution units on Solana. |
| 5.5 | Malformed SBV1 payload test. Verify reverts with `InvalidPayload`, no receipt written. |
| 5.6 | Replay test. Same `message_id` twice. Verify second reverts with `MessageAlreadyProcessed`. |

### Stage 6 - hardening (1-2 weeks, post-MVP)

- Multi-NFT (4+) batched inbound with explicit per-NFT execution.
- Authority rotation runbook (transfer_ownership + upgrade-authority rotation, both programs).
- Recovery instructions for custodied cNFTs (admin pull, ownership migration).
- Test that exercises every error path in `CCIPReceiverError` and `CustomError`.

### Total realistic timeline

Stages 1-5: **~3 weeks of focused engineering**. Stage 6 is post-MVP hardening, another 1-2 weeks. Audit (third party) before any mainnet deploy.

## 9. Open questions

Things I couldn't resolve from source alone:

1. **Does the Chainlink CCIP Solana router program ID `Ccip842gzYHhvdDkSyi2YVCoAWPbYJoApMFzSxQroE9C` stay stable, or does Chainlink redeploy on devnet sometimes?** Hardcoded in `devnet_setup.sh`. Worth confirming against the current CCIP directory before each redeploy.
2. **What's the exact format Chainlink expects for the `Any2SVMMessage.data` field?** Our SBV1 payload goes inside `message.data` as a raw byte array, which matches the receiver decode path, but the EVM side encoder (`BridgeUtils.sol` `buildSvmExtraArgs` + ccipSend) needs to wrap this correctly. The receiver code shows it just unwraps `data` directly, so if EVM sends our SBV1 bytes as the CCIP `data` field, we're good. Worth one round-trip test to confirm.
3. **Does the `caller_state` PDA on the receiver have the right ownership semantics for the CPI to B?** Source looks right (account constraint `owner = CCIP_RECIEVER_PROGRAM`, seed `[b"ccip_router_state"]`), but the actual CPI from receiver hasn't been exercised on devnet. Will be empirically tested when stage 2.1 lands.
4. **Why are there two near-identical functions, `push_to_bridge_mod` and `push_to_bridge_modified`?** Selvanath probably forked one to test PDA-as-router-authority vs. user-as-router-authority. Need to pick one. The PDA-signed variant seems safer (user doesn't need a router nonce account) but may have CCIP quota implications.
5. **What's the actual upgrade authority key file path on Selvanath's machine?** `6CP9PQgEnBrrWGWXsn5Do6KQLqzH9i39WvZiKEfd2HjG`, but the keypair file lives on his laptop. Assumed unrecoverable. The redeploy-fresh path in §8 sidesteps this.

## 10. Cross-references

- `BRIDGE_INTERFACE.md` - the design spec. Authoritative for "what should this look like." Still mostly correct; deviates from current source in two places: (a) the `mint_compressed_nft` CPI works against current source's `MintCompressedNft` accounts struct, not the slightly different signature in the spec; (b) the spec says receiver dispatches via CPI, but ccip_receive.rs has the TODO.
- `DEVNET.md` - the current on-chain state. Accurate as of 2026-05-06. Doesn't note the TODO in ccip_receive or the security holes in pull_from_bridge.
- `Bridge_EVM_SOL/src/libraries/BridgeUtils.sol` - the EVM-side encoder paired with `src/wire.rs`. Trust boundary; do not drift.
- `Bridge_EVM_SOL/deployments/base-sepolia.json` - the live EVM addresses we wire to.

---

*Maintained by: ilan + Claude. Last updated 2026-05-11. Update this doc in the same commit as any change to programs, scripts, or devnet state. Stale operational guides are how outages happen.*
