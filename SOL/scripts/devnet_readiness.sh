#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RECEIVER_DIR="$ROOT"
ASSET_DIR="$ROOT/business_logic"

receiver_declared_id="$(grep -E '^declare_id!\("' "$RECEIVER_DIR/src/lib.rs" | sed -E 's/.*"([^"]+)".*/\1/')"
asset_declared_id="$(grep -E '^declare_id!\("' "$ASSET_DIR/src/lib.rs" | sed -E 's/.*"([^"]+)".*/\1/')"
asset_receiver_id="$(grep -E '^pub const CCIP_RECIEVER_PROGRAM: Pubkey = pubkey!\("' "$ASSET_DIR/src/lib.rs" | sed -E 's/.*"([^"]+)".*/\1/')"

receiver_keypair="$RECEIVER_DIR/target/deploy/ccip_basic_receiver-keypair.json"
asset_keypair="$ASSET_DIR/target/deploy/solana_bridge_asset_program-keypair.json"

printf 'Receiver declared program id: %s\n' "$receiver_declared_id"
printf 'Asset declared program id:    %s\n' "$asset_declared_id"
printf 'Asset receiver constant:      %s\n' "$asset_receiver_id"

if [[ -f "$receiver_keypair" ]]; then
  receiver_keypair_id="$(solana address -k "$receiver_keypair")"
  printf 'Receiver deploy keypair id:   %s\n' "$receiver_keypair_id"
  if [[ "$receiver_keypair_id" != "$receiver_declared_id" ]]; then
    printf 'WARN: receiver declare_id does not match deploy keypair\n'
  fi
else
  printf 'WARN: receiver deploy keypair missing: %s\n' "$receiver_keypair"
fi

if [[ -f "$asset_keypair" ]]; then
  asset_keypair_id="$(solana address -k "$asset_keypair")"
  printf 'Asset deploy keypair id:      %s\n' "$asset_keypair_id"
  if [[ "$asset_keypair_id" != "$asset_declared_id" ]]; then
    printf 'WARN: asset declare_id does not match deploy keypair\n'
  fi
else
  printf 'WARN: asset deploy keypair missing: %s\n' "$asset_keypair"
fi

if [[ "$asset_receiver_id" != "$receiver_declared_id" ]]; then
  printf 'WARN: asset receiver constant does not match receiver declare_id\n'
fi

printf '\n== Running local checks ==\n'
cargo test --manifest-path "$RECEIVER_DIR/Cargo.toml"
cargo test --manifest-path "$ASSET_DIR/Cargo.toml"
cargo build-sbf --manifest-path "$RECEIVER_DIR/Cargo.toml"
cargo build-sbf --manifest-path "$ASSET_DIR/Cargo.toml"
