/// Seed for the program state PDA
pub const STATE_SEED: &[u8] = b"state";

/// Seed for the program state Random
pub const RANDOM_SEED: &[u8] = b"random";

/// Seed for the messages storage PDA
pub const MESSAGES_STORAGE_SEED: &[u8] = b"messages_storage";

/// Seed for the external execution config PDA
pub const EXTERNAL_EXECUTION_CONFIG_SEED: &[u8] = b"external_execution_config";

/// Seed for allowed offramp PDA
pub const ALLOWED_OFFRAMP: &[u8] = b"allowed_offramp";

/// Seed for the token admin PDA
pub const TOKEN_ADMIN_SEED: &[u8] = b"token_admin";

pub const BRIDGE_SEED: &[u8] = b"bridge";
pub const RECEIVER_AUTH_SEED: &[u8] = b"ccip_router_state";
pub const ROUTE_CONFIG_SEED: &[u8] = b"route";
pub const MESSAGE_RECEIPT_SEED: &[u8] = b"receipt";

/// Anchor discriminator size (8 bytes)
pub const ANCHOR_DISCRIMINATOR: usize = 8;
