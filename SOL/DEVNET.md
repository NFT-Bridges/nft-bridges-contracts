# Solana Devnet Status

This is the current devnet state for the Solana side of the bridge.

> **2026-05-11 ownership change.** The bridge was redeployed under new keys
> controlled by the current team. The original author's programs and upgrade
> authority are abandoned (see "Superseded" section). The OPERATIONAL_GUIDE.md
> plan-of-record §8 tracks the remaining work.

## Active devnet deployment (current)

### Programs

- Receiver program (Program A, `ccip_basic_receiver`):
  - `5XQnW8Xi2WgFhnedZKT6wqFzr1Zcif6oCLW9E8ND1tn6`
  - deploy tx: `3cDfSZdZmRTvMqdfhAda1rpZP9anmZUMcbNTf3vCjuNNjcYj5sNfDfAZQzgzAPLQEsheXrrnarAb8Ar1zEq6r9rS`
- Asset program (Program B, `solana_bridge_asset_program`):
  - `BLraGeYr2uPW7pPPHLiYq3JzC2seVSDy9zFMoF3NM7iQ`
  - deploy tx: `3uw2mHQH1c2gWAszS63cg839KkWMxbCisCwjNxCCY9mcZUqecjqkwEhkxgjsdzQx4W3reSh9S1fPYR5iPqv6WrAg`

### Upgrade authority

- Both programs: `EyRCyc13KPKXT4cfHc4vR9LPMcjKMu7iGYZN65LiW5u2`
  - This wallet is Phantom-controlled by the current operator.
  - Keypair file on the operator machine: `~/.solana-keys/bridge-upgrade-authority.json`
  - Program keypairs: `~/.solana-keys/bridge-receiver.json`, `~/.solana-keys/bridge-asset.json`

### Initialization state

- Programs are deployed but **NOT yet initialized.** The `devnet_setup.sh`
  flow (receiver init, resources, route, asset owner/fee, tree, collection)
  has not been run against these new program IDs.
- Initialization is deliberately deferred until after Stage 2 + Stage 3 code
  fixes land (see OPERATIONAL_GUIDE.md §8), so setup runs once against final
  code rather than being redone after every upgrade.

## Superseded (abandoned 2026-05-11)

The following were deployed by the original author. They remain on devnet but
are dead - no team member holds their upgrade authority, and nothing should
point at them anymore.

- Old receiver program: `2Mh7a7oB7JAZPTpHXAf1xaNDK1ecPv3yLptQfHPV52N9`
- Old asset program: `whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx`
- Old upgrade authority: `6CP9PQgEnBrrWGWXsn5Do6KQLqzH9i39WvZiKEfd2HjG`
- Old Bubblegum tree: `AHNt1T5zEjTGj3uxxpxyBj56brcyxziun5rKgbS5WVC9`
- Old collection mint: `SPNN4XeMu8KSaQ8R9ocjaBCyzTLqpaZbA6JBw2E8fXW`
- Old collection_info PDA: `FmhpTY69wdjFzyLZW5WCNSgmp9DbvjaryAydyWDanmiM`
- Old route was wired for EVM sender `0xe23ecedbc10b3bf4846ad882b90740d577a29494`
  (a defunct V2 BridgeManager proxy, not the current one).

The current EVM-side V2 BridgeManager is
`0x9C7B3b8eCc09f5961C9F25b7f66aCce69b032651` on Base Sepolia. The new devnet
setup will register the route + collection for the current TestBridgeNFT
(`0x51FEE499baD37DDAF9958a0ddc6EEAB7A7811A60`).

## What Is Proven

Locally:

- both programs build with `cargo build-sbf` (Agave 3.1.14, platform-tools v1.52)
- receiver: 373072 bytes, asset: 587968 bytes

On devnet:

- both programs are deployed and upgradeable under the team's authority

Not yet:

- programs not yet initialized on the new IDs
- no end-to-end CCIP delivery proven
- the inbound dispatch (Program A -> Program B CPI) is still unimplemented;
  see OPERATIONAL_GUIDE.md §3 and §8 Stage 2

## Build Commands

Run from `nft-bridges-contracts/SOL/`:

```bash
cargo build-sbf --manifest-path Cargo.toml
cargo build-sbf --manifest-path business_logic/Cargo.toml
```

`solana` and `cargo-build-sbf` live in
`~/.local/share/solana/install/active_release/bin` - add that to PATH if the
commands are not found.

## Devnet Deploy Commands (reference)

```bash
solana program deploy target/deploy/ccip_basic_receiver.so \
  --program-id ~/.solana-keys/bridge-receiver.json \
  --upgrade-authority ~/.solana-keys/bridge-upgrade-authority.json \
  --keypair ~/.solana-keys/bridge-upgrade-authority.json \
  --url devnet

solana program deploy business_logic/target/deploy/solana_bridge_asset_program.so \
  --program-id ~/.solana-keys/bridge-asset.json \
  --upgrade-authority ~/.solana-keys/bridge-upgrade-authority.json \
  --keypair ~/.solana-keys/bridge-upgrade-authority.json \
  --url devnet
```

After Stage 2/3 code fixes, redeploy with the same commands (the program IDs
stay constant; only the bytecode changes).

## Devnet Setup Command (run after Stage 2/3)

```bash
export ASSET_PROGRAM=BLraGeYr2uPW7pPPHLiYq3JzC2seVSDy9zFMoF3NM7iQ
export SOURCE_SENDER_HEX=0x0000000000000000000000009c7b3b8ecc09f5961c9f25b7f66acce69b032651
export ORIGIN_CONTRACT_ADDRESS=0x51FEE499baD37DDAF9958a0ddc6EEAB7A7811A60
./scripts/devnet_setup.sh
```

It performs: receiver init, receiver resource init, receiver route setup,
asset owner/fee bootstrap, Bubblegum tree create, collection create,
collection token mint, master edition create, collection info store.

## Remaining Work Before Calling The Bridge Live

See OPERATIONAL_GUIDE.md §8 for the full dependency-ordered plan. Short form:

1. Stage 2: implement the `ccip_receive` -> asset-program CPI dispatch.
2. Stage 3: re-enable the `pull_from_bridge` authorization checks.
3. Redeploy both programs, run `devnet_setup.sh`.
4. Stage 5: inbound canary, outbound canary, multi-NFT canary.
