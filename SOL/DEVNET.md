# Solana Devnet Status

This is the current devnet state for the Solana side of the bridge.

## What Is Done

- Receiver program deployed on devnet:
  - `2Mh7a7oB7JAZPTpHXAf1xaNDK1ecPv3yLptQfHPV52N9`
- Asset program deployed on devnet:
  - `whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx`
- Both programs still use the local wallet as upgrade authority:
  - `6CP9PQgEnBrrWGWXsn5Do6KQLqzH9i39WvZiKEfd2HjG`
- Receiver state initialized.
- Receiver resources initialized.
- Base Sepolia route configured on the receiver:
  - source selector: `10344971235874465080`
  - source bridge sender: `0x000000000000000000000000e23ecedbc10b3bf4846ad882b90740d577a29494`
- Asset owner/fee state initialized.
- Bubblegum tree created:
  - `AHNt1T5zEjTGj3uxxpxyBj56brcyxziun5rKgbS5WVC9`
- Solana bridge collection created:
  - collection mint: `SPNN4XeMu8KSaQ8R9ocjaBCyzTLqpaZbA6JBw2E8fXW`
  - metadata: `Cti7pD9ewBxM8sWdkPQw1pa3BZRdTVCWFyVnnhQhN7mk`
  - master edition: `AE4RFfNEKFLLpV2R2sZJ3AbqweL5U35LJt9pM4BH6YKN`
- Collection token minted and master edition created.
- Collection info stored in the asset program:
  - `FmhpTY69wdjFzyLZW5WCNSgmp9DbvjaryAydyWDanmiM`

## What Is Proven

Locally:

- receiver unit tests pass
- receiver local-validator integration tests pass
- asset program unit tests pass
- both programs build with `cargo build-sbf`

On devnet:

- both programs are deployed and upgradeable
- receiver admin setup is complete
- asset admin setup is complete
- Bubblegum tree + collection config exists onchain

## What Is Not Yet Proven End-To-End

- real `EVM -> SVM` CCIP delivery into the deployed receiver
- real Bubblegum mint/release through the live receiver path
- real `SVM -> EVM` outbound bridge execution
- multi-NFT live canary on Solana

So devnet setup is complete, but end-to-end bridge canaries are still pending.

## Build Commands

```bash
cargo test --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/Cargo.toml
cargo test --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/business_logic/Cargo.toml
cargo build-sbf --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/Cargo.toml
cargo build-sbf --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/business_logic/Cargo.toml
```

## Current Devnet Setup Command

This script now reflects the current split collection flow:

```bash
/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/scripts/devnet_setup.sh
```

It performs:

1. receiver init
2. receiver resource init
3. receiver route setup
4. asset owner/fee bootstrap
5. Bubblegum tree create
6. collection create
7. collection token mint
8. master edition create
9. collection info store

## Remaining Work Before Calling The Bridge Live

1. Run a real inbound Base Sepolia -> Solana CCIP canary.
2. Verify the receiver calls into the deployed asset program with the exact expected account order.
3. Run a real outbound Solana -> Base Sepolia canary.
4. Run a small multi-NFT canary after single-NFT is stable.
