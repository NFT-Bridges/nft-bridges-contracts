# Solana Bridge Interface Spec

This defines the concrete two-program architecture for the Solana side of the
bridge.

Scope:

- ERC721 only for this release
- CCIP transport only
- EVM <-> SVM
- compressed NFTs required on Solana

The purpose of this document is to freeze:

- program responsibilities
- CPI boundaries
- authority model
- PDA ownership
- account contracts for each operation

## 1. Program Split

### Program A: Receiver Program

Program id:

- current active program in `Solana_Bridge/src`

Responsibilities:

- verify CCIP router/offramp caller
- verify trusted route
- decode canonical bridge payload
- create replay receipt PDA
- record execution status
- CPI into Program B for asset movement

Program A must not own Bubblegum-heavy business logic.

### Program B: Asset Program

Program id:

- current deployable program in `Solana_Bridge/business_logic/src/lib.rs`

Responsibilities:

- collection registration/config
- compressed NFT mint/release logic
- Solana custody / lock logic
- outbound bridge preparation for Solana-native assets
- any Bubblegum proof/account-heavy execution

Program B must not be the trust boundary for CCIP.

## 2. Canonical Inbound Flow

`EVM -> SVM`

1. Program A receives `ccip_receive`
2. Program A verifies:
- router/offramp provenance
- trusted `source_chain_selector`
- trusted `source_sender`
- payload version
- message not already processed
3. Program A writes `Received` execution status
4. Program A CPI-calls Program B with a normalized asset action
5. Program B performs one of:
- `mint_wrapped_cnft`
- `release_locked_cnft`
6. Program A updates execution status:
- `Executed` on success
- `Failed` on failure

## 3. Canonical Outbound Flow

`SVM -> EVM`

1. User calls Program B directly
2. Program B verifies:
- ownership / delegate rights
- collection config
- route config reference
- custody preconditions
3. Program B performs one of:
- `lock_native_cnft_for_bridge`
- `burn_wrapped_cnft_for_return`
4. Program B emits / persists outbound bridge intent
5. Program B calls CCIP send directly or through a thin send helper
6. Program B stores outbound message record

For this release, Program B may own outbound send because it already carries the
Bubblegum-heavy custody logic and the account list is naturally asset-side.

## 4. Payload Contract

Inbound payload remains canonical `SBV1`.

Required fields:

- `version`
- `nft_id`
- `collection`
- `src_addr`
- `src_chain_selector`
- operation

Supported operations for this release:

- `Mint`
- `Prove`

This maps to:

- `Mint` -> Program B mint/release path
- `Prove` -> optional proof-related flow if required by compressed-NFT custody

Anything else is rejected.

## 5. Core PDAs

### Program A PDAs

- `state`
  - seeds: `[STATE_SEED]`
  - stores owner + router

- `messages_storage`
  - seeds: `[MESSAGES_STORAGE_SEED]`
  - stores latest message for observability only

- `route_config`
  - new
  - seeds: `[b"route", source_chain_selector_le, source_sender_hash]`
  - stores trusted remote sender and policy

- `message_receipt`
  - new
  - seeds: `[b"receipt", message_id]`
  - stores replay protection + execution status

### Program B PDAs

- `owner`
  - seeds: `[OWNER_SEED]`

- `vault`
  - seeds: `[VAULT_SEED]`
  - lamports custody / admin ops only

- `bridge_pda`
  - seeds: `[BRIDGE]`
  - operational PDA for compressed NFT custody and signed transfers

- `collection_info`
  - seeds: `[COLLECTION_INFO, origin_chain, origin_contract_hash]`
  - stores collection/tree/config metadata

- `asset_message`
  - seeds: `[MSG_SEED, nft_id_le, origin_contract_hash]`
  - optional asset-side bridge record

## 6. Authority Model

This is the part that should minimize future migration pain.

### Root Authorities

Keep these outside the program when possible:

- tree creator
- collection authority / update authority
- admin/owner authority

Recommended owner:

- multisig

### Delegated Authorities

Delegate operational rights to Program B where required:

- tree delegate
- mint/release authority path
- custody movement authority

This lets a future program upgrade or replacement happen by rotating delegates,
instead of migrating irreplaceable control from an old PDA.

### What must not be permanently trapped

Avoid making these only controllable by an old program forever:

- collection authority
- tree delegate/creator
- long-lived custody identities without migration instruction

## 7. CPI Contract: Program A -> Program B

Program A should call only a small set of CPI instructions.

### CPI 1: `mint_compressed_nft`

Purpose:

- mint a wrapped cNFT for an inbound EVM-origin NFT

Current args:

- `nftid: u64`
- `origin_chain: String`
- `origin_contract_address: String`

Current account order used by Program A:

1. `payer` - signer, writable
2. `destination_owner` - readonly
3. `caller_state` - receiver PDA signer
4. `bridge_pda` - readonly
5. `tree_authority` - readonly in the current CPI wrapper
6. `merkle_tree`
7. `bubblegum_signer`
8. `log_wrapper`
9. `compression_program`
10. `bubblegum_program`
11. `system_program`
12. `token_metadata_program`
13. `collection_mint`
14. `collection_metadata`
15. `edition_account`
16. `collection_info_account`

Authorization model:

- Program B trusts only CPI calls signed by Program A's `caller_state` PDA
- Program B no longer depends on a transient `message_pda` for mint authorization

### CPI 2: `pull_from_bridge`

Purpose:

- release a previously custodied cNFT back to the destination owner

Current args:

- `root: [u8; 32]`
- `data_hash: [u8; 32]`
- `creator_hash: [u8; 32]`
- `nonce: u64`
- `index: u32`
- `nftid: u64`
- `origin_chain: String`
- `origin_contract_address: String`

Current account order used by Program A:

1. `payer` - signer
2. `bridge_pda`
3. `tree_authority`
4. `merkle_tree`
5. `new_leaf_owner`
6. `log_wrapper`
7. `compression_program`
8. `bubblegum_program`
9. `vault`
10. `collection_info_account`
11. `system_program`

## 8. Receiver Instruction Set (Program A)

### `initialize(router)`

Current instruction, keep.

### `set_route(source_chain_selector, source_sender, enabled)`

New.

Stores trusted remote route.

### `ccip_receive(message)`

Current instruction, expand.

Must:

- verify route
- reject replay
- write `Received`
- CPI to Program B
- write `Executed` / `Failed`

### `get_message_status(message_id)`

New.

Read execution/replay state for ops and debugging.

## 9. Asset Instruction Set (Program B)

### `initialize(...)`

Keep, but tighten to final authority model.

### `register_collection(...)`

Derived from current `store_collection_info` and collection create path.

Registers:

- origin mapping
- collection mint
- merkle tree
- collection metadata
- collection edition
- metadata base fields

### `create_collection(...)`

Only if the bridge itself needs to create the collection assets.

If collections are created off-program, this can be admin-only or omitted.

### `execute_inbound_mint_or_release(...)`

This becomes the single receiver-facing CPI entrypoint.

Internally it does:

- validate collection config
- decide mint vs release
- execute Bubblegum path

### `bridge_out_cnft(...)`

User-facing outbound instruction.

Internally it does:

- validate ownership / delegate
- custody the compressed NFT
- prepare/send CCIP payload
- store outbound record

### `admin_recover_*`

Keep explicit recovery instructions for:

- authority rotation
- custody release
- config updates

## 10. Account Contract For EVM / Route Layer

The EVM `SvmRouteEngine` and frontend need a stable model.

They should not know internal receiver state.

They do need to know Program B execution accounts.

For each supported operation, define:

- exact account order
- whether writable
- whether signer
- whether fixed PDA
- whether dynamically provided by client/backend/RPC proof service

### Operation A: inbound mint/release

Current receiver-side fixed accounts:

- `authority`
- `offramp_program`
- `allowed_offramp`
- `state`
- `route_config`
- `messages_storage`
- `message_receipt`
- `caller_state`
- `asset_program`
- `destination_owner`
- `fee_payer`
- `system_program`

Current remaining-accounts contract:

- `Mint`: 14 remaining accounts, mapped to Program B mint accounts `4..16`
- `Prove`: 8 remaining accounts, mapped to Program B release accounts `2..10`

Inputs still required offchain:

- collection mapping
- tree accounts
- metadata/edition accounts
- recipient pubkey
- proof-related accounts if needed

### Operation B: outbound bridge

Inputs required offchain:

- current asset leaf proof accounts
- tree accounts
- route/send accounts
- fee path accounts

The route engine should output:

- fixed/common accounts
- deterministic PDAs
- placeholders for proof accounts fetched dynamically

## 11. Multi-NFT Support

Multi-NFT must be explicitly modeled, not assumed.

### Inbound EVM -> SVM multi-NFT

Options:

- one CCIP message with repeated asset ops
- or split into multiple per-NFT instructions/messages

For compressed NFTs on Solana, the safer first implementation is:

- one bridge request on EVM
- but one asset execution unit per NFT on Solana

Reason:

- each cNFT needs its own proof/account set
- account lists can explode if many cNFTs are forced into one monolithic
  Solana execution

### Outbound SVM -> EVM multi-NFT

Same principle:

- allow a user-level batch instruction only if per-NFT account/proof handling
  stays within Solana instruction/account limits
- otherwise split at the Solana layer even if EVM accepts the batch

For this release:

- target reliable support for `1-3` NFTs first
- treat larger multi-NFT batches as a follow-up unless testing proves the
  account model is stable

## 12. Integration Test Matrix

### Receiver / trust tests

- initialize receiver
- add route
- reject wrong source selector
- reject wrong sender
- reject replayed `message_id`

### Inbound asset tests

- EVM-native single NFT first bridge -> mint wrapped cNFT
- EVM-native single NFT return path -> release instead of duplicate mint
- EVM-native `1-3` NFT batch
- malformed payload rejected
- missing/invalid accounts rejected

### Outbound asset tests

- Solana-native single NFT first bridge -> custody + send
- Solana-native single NFT return path
- Solana-native `1-3` NFT batch
- wrong owner/delegate rejected

### Admin/migration tests

- rotate route config
- rotate asset authorities/delegates
- recover from custody/admin path

## 13. Decision Rules

This is the implementation decision tree.

### Keep two programs if:

- Bubblegum logic materially increases receiver SBF build risk
- account parsing in receiver becomes stack/CU-heavy
- CPI boundary can be kept small and stable

### Collapse into one program only if:

- SBF build is healthy
- account stack stays safe
- integration tests show no meaningful CU or account-limit stress

Current evidence already favors keeping two programs.
