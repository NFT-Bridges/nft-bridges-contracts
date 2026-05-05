# Solana Bridge

This folder now contains the active Solana bridge work as two buildable programs.

Programs:

- Receiver program: `/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/src`
- Asset program: `/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/business_logic/src`

Current status:

- receiver unit tests pass
- receiver local-validator integration tests pass
- asset unit tests pass
- both programs build with `cargo build-sbf`
- both programs are deployed on devnet
- receiver route/admin setup is complete on devnet
- Solana Bubblegum tree + collection setup is complete on devnet

Useful files:

- Interface spec: `/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/BRIDGE_INTERFACE.md`
- Devnet bring-up notes: `/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/DEVNET.md`
- Local readiness script: `/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/scripts/devnet_readiness.sh`

Useful commands:

```bash
cargo test --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/Cargo.toml
cargo test --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/business_logic/Cargo.toml
cargo build-sbf --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/Cargo.toml
cargo build-sbf --manifest-path /Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge/business_logic/Cargo.toml
```

Important:

- this is a complete local build/test baseline
- devnet setup is complete
- it is not yet a proven end-to-end devnet bridge until the real CCIP canaries are executed
