use borsh::{BorshDeserialize, BorshSerialize};

pub const MAX_URI_LEN: usize = 256;
pub const MAX_NAME_LEN: usize = 64;
pub const MAX_SYMBOL_LEN: usize = 16;

// sensible caps for incoming string fields
pub const MAX_COLLECTION_LEN: usize = 66; // "0x" + 64 hex chars (or base58 shorter)
pub const MAX_SRC_ADDR_LEN: usize = 66; // same
pub const MAX_CHAIN_SELECTOR_LEN: usize = 32; // e.g. "Ethereum-Sepolia" or "11155111"

#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub struct HeaderV1 {
    pub version: u8,                // must be 1
    pub nft_id: u128,               // stays binary
    pub collection: String,         // CHANGED: borsh string
    pub src_addr: String,           // CHANGED: borsh string (hex/base58/etc.)
    pub src_chain_selector: String, // CHANGED: borsh string
}

#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub enum CcipOpV1 {
    Mint {
        uri: String,
        name: String,
        symbol: String,
    },
    Prove {
        root: [u8; 32],
        data_hash: [u8; 32],
        creator_hash: [u8; 32],
        nonce: u64,
        index: u32,
    },
}

#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub struct MsgV1 {
    pub header: HeaderV1,
    pub op: CcipOpV1,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msg_v1_round_trips_for_mint() {
        let msg = MsgV1 {
            header: HeaderV1 {
                version: 1,
                nft_id: 42,
                collection: "0xabc".to_string(),
                src_addr: "0xdef".to_string(),
                src_chain_selector: "16015286601757825753".to_string(),
            },
            op: CcipOpV1::Mint {
                uri: "ipfs://token/42".to_string(),
                name: "Bridge NFT".to_string(),
                symbol: "BNFT".to_string(),
            },
        };

        let encoded = msg.try_to_vec().expect("serialize");
        let decoded = MsgV1::try_from_slice(&encoded).expect("deserialize");

        assert_eq!(decoded.header.version, 1);
        assert_eq!(decoded.header.nft_id, 42);
        assert_eq!(decoded.header.collection, "0xabc");
        assert_eq!(decoded.header.src_addr, "0xdef");
        assert_eq!(decoded.header.src_chain_selector, "16015286601757825753");

        match decoded.op {
            CcipOpV1::Mint { uri, name, symbol } => {
                assert_eq!(uri, "ipfs://token/42");
                assert_eq!(name, "Bridge NFT");
                assert_eq!(symbol, "BNFT");
            }
            _ => panic!("expected mint op"),
        }
    }

    #[test]
    fn msg_v1_round_trips_for_prove() {
        let msg = MsgV1 {
            header: HeaderV1 {
                version: 1,
                nft_id: 7,
                collection: "collection".to_string(),
                src_addr: "sender".to_string(),
                src_chain_selector: "84532".to_string(),
            },
            op: CcipOpV1::Prove {
                root: [1; 32],
                data_hash: [2; 32],
                creator_hash: [3; 32],
                nonce: 9,
                index: 11,
            },
        };

        let encoded = msg.try_to_vec().expect("serialize");
        let decoded = MsgV1::try_from_slice(&encoded).expect("deserialize");

        match decoded.op {
            CcipOpV1::Prove {
                root,
                data_hash,
                creator_hash,
                nonce,
                index,
            } => {
                assert_eq!(root, [1; 32]);
                assert_eq!(data_hash, [2; 32]);
                assert_eq!(creator_hash, [3; 32]);
                assert_eq!(nonce, 9);
                assert_eq!(index, 11);
            }
            _ => panic!("expected prove op"),
        }
    }
}
