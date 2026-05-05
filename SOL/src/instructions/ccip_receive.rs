use anchor_lang::prelude::*;
use anchor_lang::solana_program::{
    hash::hashv,
    instruction::{AccountMeta, Instruction},
    program::invoke,
};
use anchor_lang::solana_program::program::invoke_signed;
use borsh::{BorshDeserialize, BorshSerialize};

use crate::wire::{CcipOpV1, MsgV1};
use crate::{
    context::CcipReceive,
    error::CCIPReceiverError,
    events::{MessageReceived, MessageStatusChanged},
    state::{
        Any2SVMMessage, ExecutionStatus, MAX_MESSAGE_DATA_SIZE,
        MAX_SENDER_ADDRESS_SIZE, MAX_TOKEN_AMOUNTS,
    },
};


#[derive(BorshSerialize)]
struct MintCompressedNftArgs {
    nftid: u64,
    origin_chain: String,
    origin_contract_address: String,
}

#[derive(BorshSerialize)]
struct PullFromBridgeArgs {
    root: [u8; 32],
    data_hash: [u8; 32],
    creator_hash: [u8; 32],
    nonce: u64,
    index: u32,
    nftid: u64,
    origin_chain: String,
    origin_contract_address: String,
}

fn mint_compressed_nft_discriminator() -> [u8; 8] {
    let h = hashv(&[b"global:mint_compressed_nft"]).to_bytes();
    [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]
}

fn pull_from_bridge_discriminator() -> [u8; 8] {
    let h = hashv(&[b"global:pull_from_bridge"]).to_bytes();
    [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]
}


/// Process an incoming cross-chain message
///
/// This function is called by the CCIP Router to handle incoming cross-chain messages.
/// It processes message data and forwards tokens to recipient accounts dynamically using remaining_accounts.
///
/// For token transfers, the remaining_accounts should contain these accounts in order:
/// 1. token_mint: Account<Mint>
/// 2. source_token_account: Account<TokenAccount> (owned by program with token_admin authority)
/// 3. token_admin: UncheckedAccount (the PDA with authority)
/// 4. recipient_token_account: Account<TokenAccount>
/// 5. token_program: Program<Token>
///
/// # Arguments
/// * `ctx` - The context of accounts involved in this instruction
/// * `message` - The cross-chain message containing data and token information
pub fn handler<'info>(ctx: Context<'_, '_, '_, 'info, CcipReceive<'info>>, message: Any2SVMMessage) -> Result<()> {
    // --- Input Validation ---
    // Validate data size against the maximum allowed
    if message.data.len() > MAX_MESSAGE_DATA_SIZE {
        msg!(
            "Error: Message data size ({}) exceeds maximum allowed ({})",
            message.data.len(),
            MAX_MESSAGE_DATA_SIZE
        );
        return Err(CCIPReceiverError::MessageDataTooLarge.into());
    }
    // Validate token count against the maximum allowed
    if message.token_amounts.len() > MAX_TOKEN_AMOUNTS {
        msg!(
            "Error: Number of token transfers ({}) exceeds maximum allowed ({})",
            message.token_amounts.len(),
            MAX_TOKEN_AMOUNTS
        );
        return Err(CCIPReceiverError::TooManyTokens.into());
    }
    // Validate sender address size against the maximum allowed
    if message.sender.len() > MAX_SENDER_ADDRESS_SIZE {
        msg!(
            "Error: Sender address size ({}) exceeds maximum allowed ({})",
            message.sender.len(),
            MAX_SENDER_ADDRESS_SIZE
        );
        return Err(CCIPReceiverError::SenderAddressTooLarge.into());
    }

    // Decode the payload
    let msg: MsgV1 =
        MsgV1::try_from_slice(&message.data).map_err(|_| CCIPReceiverError::InvalidPayload)?;

    require!(msg.header.version == 1, CCIPReceiverError::InvalidPayload);
    // --- End Input Validation ---

    // Emit detailed message received event
    emit!(MessageReceived {
        message_id: message.message_id,
        source_chain_selector: message.source_chain_selector,
        sender: message.sender.clone(),
        data_length: message.data.len() as u64,
        token_count: message.token_amounts.len() as u8,
    });

    require!(
        ctx.accounts.message_receipt.status == ExecutionStatus::Uninitialized
            && ctx.accounts.message_receipt.source_chain_selector == 0
            && ctx.accounts.message_receipt.sender_len == 0
            && ctx.accounts.message_receipt.sender.is_empty(),
        CCIPReceiverError::MessageAlreadyProcessed
    );

    ctx.accounts.message_receipt.source_chain_selector = message.source_chain_selector;
    ctx.accounts.message_receipt.status = ExecutionStatus::Received;
    ctx.accounts.message_receipt.sender_len = message.sender.len() as u16;
    ctx.accounts.message_receipt.sender = message.sender.clone();

    emit!(MessageStatusChanged {
        message_id: message.message_id,
        source_chain_selector: message.source_chain_selector,
        sender: message.sender.clone(),
        status: 0,
    });

    match msg.op {
        CcipOpV1::Mint { uri, name, symbol } => {
            msg!("==[MINT OP RECEIVED]==");
            msg!("nft_id: {}", msg.header.nft_id);
            msg!("collection: {:?}", msg.header.collection);
            msg!("src_addr: {:?}", msg.header.src_addr);
            msg!("src_chain_selector: {}", msg.header.src_chain_selector);
            msg!("uri: {}", uri);
            msg!("name: {}", name);
            msg!("symbol: {}", symbol);

            require!(ctx.remaining_accounts.len() >= 14, CCIPReceiverError::InvalidPayload);

            let mut mint_data = mint_compressed_nft_discriminator().to_vec();
            mint_data.extend(
                MintCompressedNftArgs {
                    nftid: msg.header.nft_id as u64,
                    origin_chain: msg.header.src_chain_selector.clone(),
                    origin_contract_address: msg.header.collection.clone(),
                }
                .try_to_vec()
                .map_err(|_| CCIPReceiverError::InvalidPayload)?,
            );

            let mint_ix = Instruction {
                program_id: ctx.accounts.asset_program.key(),
                accounts: vec![
                    AccountMeta::new(ctx.accounts.fee_payer.key(), true),
                    AccountMeta::new_readonly(ctx.accounts.destination_owner.key(), false),
                    AccountMeta::new_readonly(ctx.accounts.caller_state.key(), true),
                    AccountMeta::new_readonly(ctx.remaining_accounts[2].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[3].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[4].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[5].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[6].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[7].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[8].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[9].key(), false),
                    AccountMeta::new_readonly(ctx.accounts.system_program.key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[10].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[11].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[12].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[13].key(), false),
                ],
                data: mint_data,
            };

            invoke_signed(
                &mint_ix,
                &[
                    ctx.accounts.asset_program.to_account_info(),
                    ctx.accounts.fee_payer.to_account_info(),
                    ctx.accounts.destination_owner.to_account_info(),
                    ctx.accounts.caller_state.to_account_info(),
                    ctx.remaining_accounts[2].clone(),
                    ctx.remaining_accounts[3].clone(),
                    ctx.remaining_accounts[4].clone(),
                    ctx.remaining_accounts[5].clone(),
                    ctx.remaining_accounts[6].clone(),
                    ctx.remaining_accounts[7].clone(),
                    ctx.remaining_accounts[8].clone(),
                    ctx.remaining_accounts[9].clone(),
                    ctx.accounts.system_program.to_account_info(),
                    ctx.remaining_accounts[10].clone(),
                    ctx.remaining_accounts[11].clone(),
                    ctx.remaining_accounts[12].clone(),
                    ctx.remaining_accounts[13].clone(),
                ],
                &[&[crate::constants::RECEIVER_AUTH_SEED, &[ctx.bumps.caller_state]]],
            )?;

            // Build instruction data: discriminator + Borsh(args)
            // let mut data = mint_compressed_nft_discriminator().to_vec();
            // data.extend(
            //     MintArgs {
            //         uri_: uri,
            //         name_: name,
            //         symbol_: symbol,
            //     }.try_to_vec()
            //     .map_err(|_| CCIPReceiverError::InvalidPayload)?,
            // );

            // // Construct AccountMetas in the exact order the mint program expects
            // let metas = vec![
            //     AccountMeta::new_readonly(
            //         ctx.accounts.bubblegum_program.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new(ctx.accounts.tree_authority.as_ref().unwrap().key(), false),
            //     AccountMeta::new_readonly(ctx.accounts.leaf_owner.as_ref().unwrap().key(), false),
            //     AccountMeta::new_readonly(
            //         ctx.accounts.leaf_delegate.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new(ctx.accounts.merkle_tree.as_ref().unwrap().key(), false),
            //     AccountMeta::new(ctx.accounts.bridge_pda.as_ref().unwrap().key(), false),
            //     AccountMeta::new(ctx.accounts.collection_mint.as_ref().unwrap().key(), false),
            //     AccountMeta::new(
            //         ctx.accounts.collection_metadata.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new(
            //         ctx.accounts.collection_edition.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new_readonly(
            //         ctx.accounts.bubblegum_signer.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new_readonly(ctx.accounts.log_wrapper.as_ref().unwrap().key(), false),
            //     AccountMeta::new_readonly(
            //         ctx.accounts.compression_program.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new_readonly(
            //         ctx.accounts.token_metadata_program.as_ref().unwrap().key(),
            //         false,
            //     ),
            //     AccountMeta::new_readonly(*ctx.accounts.system_program.as_ref().key, false),
            // ];

            // // The mint program itself
            // let ix = Instruction {
            //     program_id: ctx.accounts.mint_program.as_ref().unwrap().key(),
            //     accounts: metas,
            //     data,
            // };

            // // Invoke with AccountInfos (same order as metas)
            // invoke(
            //     &ix,
            //     &[
            //         ctx.accounts
            //             .bubblegum_program
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts
            //             .tree_authority
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts.leaf_owner.as_ref().unwrap().to_account_info(),
            //         ctx.accounts
            //             .leaf_delegate
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts.merkle_tree.as_ref().unwrap().to_account_info(),
            //         ctx.accounts.bridge_pda.as_ref().unwrap().to_account_info(),
            //         ctx.accounts
            //             .collection_mint
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts
            //             .collection_metadata
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts
            //             .collection_edition
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts
            //             .bubblegum_signer
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts.log_wrapper.as_ref().unwrap().to_account_info(),
            //         ctx.accounts
            //             .compression_program
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts
            //             .token_metadata_program
            //             .as_ref()
            //             .unwrap()
            //             .to_account_info(),
            //         ctx.accounts.system_program.to_account_info(),
            //     ],
            // )?;
        }
        CcipOpV1::Prove {
            root,
            data_hash,
            creator_hash,
            nonce,
            index,
        } => {
            msg!("==[PROVE OP RECEIVED]==");
            msg!("nft_id: {}", msg.header.nft_id);
            msg!("collection: {:?}", msg.header.collection);
            msg!("src_addr: {:?}", msg.header.src_addr);
            msg!("src_chain_selector: {}", msg.header.src_chain_selector);
            msg!("root: {:?}", root);
            msg!("data_hash: {:?}", data_hash);
            msg!("creator_hash: {:?}", creator_hash);
            msg!("nonce: {}", nonce);
            msg!("index: {}", index);

            require!(ctx.remaining_accounts.len() >= 8, CCIPReceiverError::InvalidPayload);

            let mut pull_data = pull_from_bridge_discriminator().to_vec();
            pull_data.extend(
                PullFromBridgeArgs {
                    root,
                    data_hash,
                    creator_hash,
                    nonce,
                    index,
                    nftid: msg.header.nft_id as u64,
                    origin_chain: msg.header.src_chain_selector.clone(),
                    origin_contract_address: msg.header.collection.clone(),
                }
                .try_to_vec()
                .map_err(|_| CCIPReceiverError::InvalidPayload)?,
            );

            let pull_ix = Instruction {
                program_id: ctx.accounts.asset_program.key(),
                accounts: vec![
                    AccountMeta::new(ctx.accounts.fee_payer.key(), true),
                    AccountMeta::new_readonly(ctx.remaining_accounts[0].key(), false),
                    AccountMeta::new(ctx.remaining_accounts[1].key(), false),
                    AccountMeta::new(ctx.remaining_accounts[2].key(), false),
                    AccountMeta::new(ctx.accounts.destination_owner.key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[3].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[4].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[5].key(), false),
                    AccountMeta::new(ctx.remaining_accounts[6].key(), false),
                    AccountMeta::new_readonly(ctx.remaining_accounts[7].key(), false),
                    AccountMeta::new_readonly(ctx.accounts.system_program.key(), false),
                ],
                data: pull_data,
            };

            invoke(
                &pull_ix,
                &[
                    ctx.accounts.asset_program.to_account_info(),
                    ctx.accounts.fee_payer.to_account_info(),
                    ctx.remaining_accounts[0].clone(),
                    ctx.remaining_accounts[1].clone(),
                    ctx.remaining_accounts[2].clone(),
                    ctx.accounts.destination_owner.to_account_info(),
                    ctx.remaining_accounts[3].clone(),
                    ctx.remaining_accounts[4].clone(),
                    ctx.remaining_accounts[5].clone(),
                    ctx.remaining_accounts[6].clone(),
                    ctx.remaining_accounts[7].clone(),
                    ctx.accounts.system_program.to_account_info(),
                ],
            )?;
        }
    }

    ctx.accounts.message_receipt.status = ExecutionStatus::Executed;
    emit!(MessageStatusChanged {
        message_id: message.message_id,
        source_chain_selector: message.source_chain_selector,
        sender: message.sender,
        status: 1,
    });
    Ok(())
}
