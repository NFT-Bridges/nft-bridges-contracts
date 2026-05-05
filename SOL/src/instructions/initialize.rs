use anchor_lang::prelude::*;
use crate::{context::Initialize, events::ReceiverInitialized};

/// Initialize the CCIP Receiver program
///
/// Creates and initializes the state and messages storage PDAs.
/// Also initializes the token admin PDA which will have authority over all token accounts.
///
/// # Arguments
/// * `ctx` - The context for this instruction
/// * `router` - The public key of the CCIP Router program
pub fn handler(ctx: Context<Initialize>, router: Pubkey, asset_program: Pubkey) -> Result<()> {
    let state = &mut ctx.accounts.state;

    // Initialize program state
    state.owner = ctx.accounts.payer.key();
    state.router = router;
    state.asset_program = asset_program;

    // Emit initialization event
    emit!(ReceiverInitialized {
        router,
        owner: ctx.accounts.payer.key(),
    });

    msg!("CCIP Receiver program initialized with router: {}", router);

    Ok(())
}
