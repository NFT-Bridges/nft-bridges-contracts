use anchor_lang::prelude::*;

use crate::{
    context::SetRoute,
    error::CCIPReceiverError,
    events::RouteConfigured,
};

pub fn handler(ctx: Context<SetRoute>, source_chain_selector: u64, sender: Vec<u8>, enabled: bool) -> Result<()> {
    require!(
        sender.len() <= crate::state::MAX_SENDER_ADDRESS_SIZE,
        CCIPReceiverError::SenderAddressTooLarge
    );

    let route = &mut ctx.accounts.route_config;
    route.source_chain_selector = source_chain_selector;
    route.enabled = enabled;
    route.sender_len = sender.len() as u16;
    route.sender = sender.clone();

    emit!(RouteConfigured {
        source_chain_selector,
        sender,
        enabled,
    });

    Ok(())
}
