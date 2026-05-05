/// Module for the ccip_receive instruction
pub mod ccip_receive;
/// Module for the get_latest_message instruction
pub mod get_latest_message;
/// Module for the initialize instruction
pub mod initialize;
/// Module for initializing receiver resources
pub mod initialize_resources;
/// Module for admin route configuration
pub mod set_route;
/// Module for the withdraw_tokens instruction
pub mod withdraw_tokens;

// Export handler functions
pub use ccip_receive::handler as ccip_receive_handler;
pub use get_latest_message::handler as get_latest_message_handler;
pub use initialize::handler as initialize_handler;
pub use initialize_resources::handler as initialize_resources_handler;
pub use set_route::handler as set_route_handler;
pub use withdraw_tokens::handler as withdraw_tokens_handler;
