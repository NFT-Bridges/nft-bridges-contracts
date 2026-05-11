#!/usr/bin/env bash
set -euo pipefail

ROOT="/Users/nath/Work/code/agentic/solanabridge/solanabridge/Solana_Bridge"
ADMIN_BIN="$ROOT/devnet_admin/target/debug/solana-bridge-devnet-admin"
RPC_URL="${RPC_URL:-https://api.devnet.solana.com}"
KEYPAIR="${KEYPAIR:-$HOME/.config/solana/id.json}"
ROUTER_PROGRAM="${ROUTER_PROGRAM:-Ccip842gzYHhvdDkSyi2YVCoAWPbYJoApMFzSxQroE9C}"
ASSET_PROGRAM="${ASSET_PROGRAM:-BLraGeYr2uPW7pPPHLiYq3JzC2seVSDy9zFMoF3NM7iQ}"
SOURCE_CHAIN_SELECTOR="${SOURCE_CHAIN_SELECTOR:-10344971235874465080}"
SOURCE_SENDER_HEX="${SOURCE_SENDER_HEX:-}"
FEE_RECEIVER="${FEE_RECEIVER:-$(solana address -k "$KEYPAIR") }"
FEE_LAMPORTS="${FEE_LAMPORTS:-1000000}"
FUND_AMOUNT="${FUND_AMOUNT:-10000000}"
TREE_KEYPAIR="${TREE_KEYPAIR:-$ROOT/scripts/devnet-tree-base-sepolia.json}"
TREE_MAX_DEPTH="${TREE_MAX_DEPTH:-14}"
TREE_MAX_BUFFER_SIZE="${TREE_MAX_BUFFER_SIZE:-64}"
ORIGIN_CHAIN="${ORIGIN_CHAIN:-10344971235874465080}"
ORIGIN_CONTRACT_ADDRESS="${ORIGIN_CONTRACT_ADDRESS:-0xffde8c9f6a465aadb726f0d400f8d8ce3f999065}"
COLLECTION_URI="${COLLECTION_URI:-https://example.com/base-sepolia-collection.json}"
COLLECTION_NAME="${COLLECTION_NAME:-Base Sepolia Bridge Collection}"
COLLECTION_SYMBOL="${COLLECTION_SYMBOL:-BSBC}"
BASE_URI="${BASE_URI:-https://example.com/base-sepolia/}" 
BASE_NAME="${BASE_NAME:-Base Sepolia Bridge NFT}"
SRC_CHAIN_KIND="${SRC_CHAIN_KIND:-EVM}"

if [[ ! -x "$ADMIN_BIN" ]]; then
  cargo build --manifest-path "$ROOT/devnet_admin/Cargo.toml"
fi

"$ADMIN_BIN" receiver-init "$RPC_URL" "$KEYPAIR" "$ROUTER_PROGRAM" "$ASSET_PROGRAM"
"$ADMIN_BIN" receiver-init-resources "$RPC_URL" "$KEYPAIR"
if [[ -n "$SOURCE_SENDER_HEX" ]]; then
  "$ADMIN_BIN" receiver-set-route "$RPC_URL" "$KEYPAIR" "$SOURCE_CHAIN_SELECTOR" "$SOURCE_SENDER_HEX" true
fi
"$ADMIN_BIN" asset-bootstrap-owner "$RPC_URL" "$KEYPAIR" "$FEE_RECEIVER" "$FEE_LAMPORTS"
"$ADMIN_BIN" tree-create "$RPC_URL" "$KEYPAIR" "$TREE_KEYPAIR" "$TREE_MAX_DEPTH" "$TREE_MAX_BUFFER_SIZE"
TREE_PUBKEY="$(solana address -k "$TREE_KEYPAIR")"
"$ADMIN_BIN" asset-create-collection "$RPC_URL" "$KEYPAIR" "$COLLECTION_URI" "$COLLECTION_NAME" "$COLLECTION_SYMBOL" "$ORIGIN_CHAIN" "$ORIGIN_CONTRACT_ADDRESS"
"$ADMIN_BIN" asset-mint-collection-token "$RPC_URL" "$KEYPAIR" "$ORIGIN_CHAIN" "$ORIGIN_CONTRACT_ADDRESS"
"$ADMIN_BIN" asset-create-master-edition "$RPC_URL" "$KEYPAIR" "$ORIGIN_CHAIN" "$ORIGIN_CONTRACT_ADDRESS"
"$ADMIN_BIN" asset-store-collection-info "$RPC_URL" "$KEYPAIR" "$TREE_PUBKEY" "$ORIGIN_CHAIN" "$ORIGIN_CONTRACT_ADDRESS" "$BASE_URI" "$BASE_NAME" "$COLLECTION_SYMBOL" "$SRC_CHAIN_KIND"

echo "devnet setup complete"
echo "tree_pubkey=$TREE_PUBKEY"
