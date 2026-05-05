use anchor_lang::prelude::*;

use crate::{context::InitializeResources, state::ReceivedMessage};

pub fn handler(ctx: Context<InitializeResources>) -> Result<()> {
    let messages_storage = &mut ctx.accounts.messages_storage;

    messages_storage.last_updated = Clock::get()?.unix_timestamp;
    messages_storage.message_count = 0;
    messages_storage.latest_message = ReceivedMessage::default();

    Ok(())
}
