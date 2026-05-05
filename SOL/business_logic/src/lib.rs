use anchor_lang::prelude::*;
use anchor_lang::prelude::*;
use anchor_lang::solana_program::hash::hash;
use anchor_lang::solana_program::pubkey;
use anchor_spl::metadata::{verify_collection, VerifyCollection};
use anchor_spl::metadata::{Metadata, MetadataAccount};
use mpl_bubblegum::{
    instructions::{
        BurnCpiBuilder, CreateTreeConfigCpiBuilder, MintToCollectionV1CpiBuilder,
        TransferCpiBuilder,
    },
    types::{Collection, Creator, MetadataArgs, TokenProgramVersion, TokenStandard},
};
use solana_program::program::invoke_signed;

use anchor_spl::token::{mint_to, MintTo};
use anchor_spl::{
    metadata::{
        create_master_edition_v3, create_metadata_accounts_v3, sign_metadata,
        mpl_token_metadata::types::{CollectionDetails, Creator as CreatorMPL, DataV2},
        CreateMasterEditionV3, CreateMetadataAccountsV3, SignMetadata,
    },
    token::{Mint, Token},
};

use anchor_lang::solana_program::{instruction::Instruction, program::invoke};

use anchor_lang::system_program::{transfer, Transfer};
use anchor_lang::{system_program, Discriminator};

declare_id!("whQQhsqBfJJjvdoQTwYVMJd67DPpengeKtgsYN7vepx");

#[constant]
pub const COLLECTION: &str = "Collection";
pub const BRIDGE: &str = "Bridge";
pub const COLLECTION_INFO: &[u8] = b"Collection_Info";
pub const VAULT_SEED: &[u8] = b"VAULT";
pub const MSG_SEED: &[u8] = b"Msg";
pub const OWNER_SEED: &[u8] = b"Owner";
// pub const CCIP_ROUTER_STATE_SEED: &[u8] = b"ccip_router_state";
pub const FEE_SEED: &[u8] = b"Fee_Details";

// ✅ CCIP RECIEVER program id (hardcoded)
pub const CCIP_RECIEVER_PROGRAM: Pubkey = pubkey!("2Mh7a7oB7JAZPTpHXAf1xaNDK1ecPv3yLptQfHPV52N9");
// ✅ Gate seed under CCIP Receiver
pub const CCIP_RECIEVER_PROGRAM_SEED: &[u8] = b"ccip_router_state";

//Equivalent to Only owner constraint
#[inline(always)]
fn assert_only_owner(owner_acct: &Account<Owner>, signer: &Signer) -> Result<()> {
    require_keys_eq!(owner_acct.owner, signer.key(), ProxyError::OnlyOwner);
    Ok(())
}

#[program]
pub mod anchor_compressed_nft {
    use super::*;

    pub fn initialize(
        ctx: Context<Initialize>,
        new_owner: Pubkey,
        fee_receiver: Pubkey,
        fee_lamports: u64,
        fund_amount: u64,
    ) -> Result<()> {
        // 1) set owner; require authority == new_owner for safety
        require_keys_eq!(
            ctx.accounts.authority.key(),
            new_owner,
            CustomError::AuthorityMismatch
        );
        ctx.accounts.owner_pda.owner = new_owner;

        // 2) set fee details
        ctx.accounts.fee_details.fee_receiver = fee_receiver;
        ctx.accounts.fee_details.fee_lamports = fee_lamports;
        ctx.accounts.fee_details.bump = ctx.bumps.fee_details;

        // 3) create the vault PDA as a zero-data system account if it does not exist yet
        if ctx.accounts.vault.lamports() == 0 {
            let rent_lamports = Rent::get()?.minimum_balance(0);
            let vault_seeds: &[&[u8]] = &[VAULT_SEED, &[ctx.bumps.vault]];
            let signer: &[&[&[u8]]] = &[vault_seeds];
            system_program::create_account(
                CpiContext::new_with_signer(
                    ctx.accounts.system_program.to_account_info(),
                    system_program::CreateAccount {
                        from: ctx.accounts.payer.to_account_info(),
                        to: ctx.accounts.vault.to_account_info(),
                    },
                    signer,
                ),
                rent_lamports,
                0,
                &system_program::ID,
            )?;
        }

        // 4) optionally seed the vault with lamports from payer
        if fund_amount > 0 {
            system_program::transfer(
                CpiContext::new(
                    ctx.accounts.system_program.to_account_info(),
                    system_program::Transfer {
                        from: ctx.accounts.payer.to_account_info(),
                        to: ctx.accounts.vault.to_account_info(),
                    },
                ),
                fund_amount,
            )?;
        }

        Ok(())
    }

    //To create the vault
    pub fn create_vault(_ctx: Context<CreateVault>, _fund_amount: u64) -> Result<()> {
        // optional: transfer lamports into vault, as you already had.
        assert_only_owner(&_ctx.accounts.owner_pda, &_ctx.accounts.payer)?;

        if _ctx.accounts.vault.lamports() == 0 {
            let rent_lamports = Rent::get()?.minimum_balance(0);
            let vault_seeds: &[&[u8]] = &[VAULT_SEED, &[ _ctx.bumps.vault ]];
            let signer: &[&[&[u8]]] = &[vault_seeds];
            system_program::create_account(
                CpiContext::new_with_signer(
                    _ctx.accounts.system_program.to_account_info(),
                    system_program::CreateAccount {
                        from: _ctx.accounts.payer.to_account_info(),
                        to: _ctx.accounts.vault.to_account_info(),
                    },
                    signer,
                ),
                rent_lamports,
                0,
                &system_program::ID,
            )?;
        }

        if _fund_amount > 0 {
            system_program::transfer(
                CpiContext::new(
                    _ctx.accounts.system_program.to_account_info(),
                    system_program::Transfer {
                        from: _ctx.accounts.payer.to_account_info(),
                        to: _ctx.accounts.vault.to_account_info(),
                    },
                ),
                _fund_amount,
            )?;
        }

        Ok(())
    }

    //To withdraw lamports from the vault
    pub fn withdraw_from_vault(ctx: Context<WithdrawFromVault>, amount: u64) -> Result<()> {
        // Only the owner can pull funds out
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.payer)?;

        // Safety: make sure the vault has enough lamports
        let vault_balance = ctx.accounts.vault.to_account_info().lamports();
        require!(
            amount <= vault_balance,
            VaultError::InsufficientVaultBalance
        );

        require!(
            vault_balance.saturating_sub(amount) >= 1,
            VaultError::WouldCloseVault
        );

        // Sign as the vault PDA
        let bump: u8 = ctx.bumps.vault;
        let seeds: &[&[u8]] = &[VAULT_SEED, &[bump]]; // &[u8], &[u8]
        let signer: &[&[&[u8]]] = &[seeds];

        // Transfer lamports from vault -> recipient
        system_program::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                system_program::Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.recipient.to_account_info(),
                },
                signer,
            ),
            amount,
        )?;

        Ok(())
    }

    //To initiate the Owner ( for owner only calls )
    pub fn init_owner(ctx: Context<InitOwner>, new_owner: Pubkey) -> Result<()> {
        ctx.accounts.owner_pda.owner = new_owner;
        Ok(())
    }

    //To transfer the ownership ( for owner only calls )
    pub fn transfer_ownership(ctx: Context<TransferOwnership>, new_owner: Pubkey) -> Result<()> {
        // onlyOwner
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.caller)?;
        ctx.accounts.owner_pda.owner = new_owner;
        Ok(())
    }

    //To store the details of the Fee and Fee Receiver ( for Send To Bridge )
    pub fn create_fee_details_handler(
        ctx: Context<CreateFeeDetails>,
        fee_receiver: Pubkey,
        fee_lamports: u64,
    ) -> Result<()> {
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.payer)?;

        let fee = &mut ctx.accounts.fee_details;
        fee.fee_receiver = fee_receiver;
        fee.fee_lamports = fee_lamports;
        Ok(())
    }

    //To update the details of the Fee and Fee Receiver ( for Send To Bridge )
    pub fn update_fee_details_handler(
        ctx: Context<UpdateFeeDetails>,
        new_fee_receiver: Option<Pubkey>,
        new_fee_lamports: Option<u64>,
    ) -> Result<()> {
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.caller)?;

        let fee = &mut ctx.accounts.fee_details;

        if let Some(rcv) = new_fee_receiver {
            fee.fee_receiver = rcv;
        }
        if let Some(lamports) = new_fee_lamports {
            fee.fee_lamports = lamports;
        }
        Ok(())
    }

    pub fn create_message_new(
        ctx: Context<CreateMessageNew>,
        nftid: u64,
        src_coll_address: String,
        status: u8,
        destination_address: String,
    ) -> Result<()> {
        let incoming = MessageStorageNew {
            nftid,
            src_coll_address,
            status,
            destination_address,
        };

        // If account already exists: do NOT mutate; just no-op (idempotent).
        if ctx.accounts.message_pda.lamports() > 0 {
            // Best-effort read + compare; never error for mismatch.
            if let Ok(data_ref) = ctx.accounts.message_pda.try_borrow_data() {
                if data_ref.len() >= 8 && &data_ref[..8] == &MessageStorageNew::discriminator() {
                    if let Ok(existing) = MessageStorageNew::try_from_slice(&data_ref[8..]) {
                        let same = existing.nftid == incoming.nftid
                            && existing.src_coll_address == incoming.src_coll_address
                            && existing.status == incoming.status
                            && existing.destination_address == incoming.destination_address;

                        if !same {
                            // IMPORTANT: don’t err—just log and return Ok to stop retries
                            msg!("create_message_new: PDA exists with DIFFERENT data; leaving unchanged.");
                        } else {
                            msg!("create_message_new: replay detected; leaving unchanged.");
                        }
                    } else {
                        msg!("create_message_new: PDA exists but data deserialization failed; leaving unchanged.");
                    }
                } else {
                    msg!("create_message_new: PDA exists but discriminator mismatch; leaving unchanged.");
                }
            } else {
                msg!("create_message_new: PDA exists but couldn't borrow data; leaving unchanged.");
            }
            return Ok(());
        }

        // --- Fresh create path ---
        let serialized = incoming.try_to_vec()?;
        let space = 8 + serialized.len();
        let lamports = Rent::get()?.minimum_balance(space);

        // seeds
        let vault_seeds: &[&[u8]] = &[VAULT_SEED, &[ctx.bumps.vault]];
        let col_hash = hash(incoming.src_coll_address.to_lowercase().as_bytes());
        let msg_seeds: &[&[u8]] = &[
            MSG_SEED,
            &incoming.nftid.to_le_bytes(),
            &col_hash.to_bytes(),
            &[ctx.bumps.message_pda],
        ];
        let signer_seeds: &[&[&[u8]]] = &[vault_seeds, msg_seeds];

        system_program::create_account(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                system_program::CreateAccount {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.message_pda.to_account_info(),
                },
                signer_seeds,
            ),
            lamports,
            space as u64,
            &crate::ID,
        )?;

        // write once
        let mut dst = ctx.accounts.message_pda.try_borrow_mut_data()?;

        dst[..8].copy_from_slice(&MessageStorageNew::discriminator());
        dst[8..8 + serialized.len()].copy_from_slice(&serialized);

        Ok(())
    }

    //Called by CCIP Reciever to store new message
    // pub fn create_message_new(
    //     ctx: Context<CreateMessageNew>,
    //     nftid: u64,
    //     src_coll_address: String,
    //     status: u8,
    //     destination_address: String,
    // ) -> Result<()> {
    //     let space = 8 + 8 + 4 + src_coll_address.len() + 1 + 4 + destination_address.len();
    //     let lamports = Rent::get()?.minimum_balance(space);

    //     // seeds for both PDAs
    //     let vault_seeds: &[&[u8]] = &[VAULT_SEED, &[ctx.bumps.vault]];
    //     let col_hash = hash(src_coll_address.to_lowercase().as_bytes()); // 32 bytes
    //     let col_hash_bytes = col_hash.to_bytes(); // [u8;32]
    //     let msg_seeds: &[&[u8]] = &[
    //         MSG_SEED,
    //         &nftid.to_le_bytes(),
    //         &col_hash_bytes,
    //         &[ctx.bumps.message_pda],
    //     ];
    //     let signer_seeds: &[&[&[u8]]] = &[vault_seeds, msg_seeds];

    //     // create account owned by this program
    //     system_program::create_account(
    //         CpiContext::new_with_signer(
    //             ctx.accounts.system_program.to_account_info(),
    //             system_program::CreateAccount {
    //                 from: ctx.accounts.vault.to_account_info(),
    //                 to: ctx.accounts.message_pda.to_account_info(),
    //             },
    //             signer_seeds,
    //         ),
    //         lamports,
    //         space as u64,
    //         &crate::ID,
    //     )?;

    //     // write discriminator + data (assuming you already updated your struct)
    //     let ms = MessageStorageNew {
    //         nftid,
    //         src_coll_address,
    //         status,
    //         destination_address,
    //     };
    //     let mut dst = ctx.accounts.message_pda.try_borrow_mut_data()?;
    //     dst[..8].copy_from_slice(&MessageStorageNew::discriminator());
    //     let serialized = ms.try_to_vec()?;
    //     dst[8..8 + serialized.len()].copy_from_slice(&serialized);
    //     Ok(())
    // }

    pub fn delete_message(
        _ctx: Context<DeleteMessage>,
        id: u64,
        src_coll_address: String,
    ) -> Result<()> {
        Ok(())
    }

    // pub fn proxy_ccip_send(ctx: Context<CcipSend>, router_ix_data: Vec<u8>) -> Result<()> {
    //     // ---- Optional guardrails (auto-detect SOL-fee mode) ----
    //     let is_sol_fee_mode = ctx.accounts.fee_token_mint.key() == Pubkey::default();
    //     if is_sol_fee_mode {
    //         // For SOL fees: Token program = SystemProgram, fee token user ATA = default,
    //         // and fee_token_receiver must NOT be the default pubkey (it should be Router Config.fee_aggregator).
    //         require_keys_eq!(
    //             ctx.accounts.fee_token_program.key(),
    //             system_program::ID,
    //             ProxyError::FeeProgramMustBeSystem
    //         );
    //         require!(
    //             ctx.accounts.fee_token_user_associated_account.key() == Pubkey::default(),
    //             ProxyError::UserAtaMustBeDefault
    //         );
    //         require!(
    //             ctx.accounts.fee_token_receiver.key() != Pubkey::default(),
    //             ProxyError::ReceiverCantBeDefaultForSol
    //         );
    //     }

    //     // ---- Build AccountMeta list in the EXACT order the Router expects ----
    //     let metas = vec![
    //         // 1) config
    //         AccountMeta::new_readonly(ctx.accounts.config.key(), false),
    //         // 2) dest_chain_state
    //         AccountMeta::new(ctx.accounts.dest_chain_state.key(), false),
    //         // 3) nonce (unchecked in Router, but writable)
    //         AccountMeta::new(ctx.accounts.nonce.key(), false),
    //         // 4) authority (signer)
    //         AccountMeta::new(ctx.accounts.authority.key(), true),
    //         // 5) system_program
    //         AccountMeta::new_readonly(ctx.accounts.system_program.key(), false),
    //         // ---- Fee context ----
    //         // 6) fee_token_program
    //         AccountMeta::new_readonly(ctx.accounts.fee_token_program.key(), false),
    //         // 7) fee_token_mint
    //         AccountMeta::new_readonly(ctx.accounts.fee_token_mint.key(), false),
    //         // 8) fee_token_user_associated_account
    //         AccountMeta::new_readonly(ctx.accounts.fee_token_user_associated_account.key(), false),
    //         // 9) fee_token_receiver  (WRITABLE per IDL)
    //         AccountMeta::new(ctx.accounts.fee_token_receiver.key(), false),
    //         // 10) fee_billing_signer
    //         AccountMeta::new_readonly(ctx.accounts.fee_billing_signer.key(), false),
    //         // ---- FeeQuoter ----
    //         // 11) fee_quoter
    //         AccountMeta::new_readonly(ctx.accounts.fee_quoter.key(), false),
    //         // 12) fee_quoter_config
    //         AccountMeta::new_readonly(ctx.accounts.fee_quoter_config.key(), false),
    //         // 13) fee_quoter_dest_chain
    //         AccountMeta::new_readonly(ctx.accounts.fee_quoter_dest_chain.key(), false),
    //         // 14) fee_quoter_billing_token_config
    //         AccountMeta::new_readonly(ctx.accounts.fee_quoter_billing_token_config.key(), false),
    //         // 15) fee_quoter_link_token_config
    //         AccountMeta::new_readonly(ctx.accounts.fee_quoter_link_token_config.key(), false),
    //         // ---- RMN ----
    //         // 16) rmn_remote
    //         AccountMeta::new_readonly(ctx.accounts.rmn_remote.key(), false),
    //         // 17) rmn_remote_curses
    //         AccountMeta::new_readonly(ctx.accounts.rmn_remote_curses.key(), false),
    //         // 18) rmn_remote_config
    //         AccountMeta::new_readonly(ctx.accounts.rmn_remote_config.key(), false),
    //     ];

    //     // Matching AccountInfos in the same order:
    //     let acc_infos: Vec<AccountInfo> = vec![
    //         ctx.accounts.config.to_account_info(),
    //         ctx.accounts.dest_chain_state.to_account_info(),
    //         ctx.accounts.nonce.to_account_info(),
    //         ctx.accounts.authority.to_account_info(),
    //         ctx.accounts.system_program.to_account_info(),
    //         ctx.accounts.fee_token_program.to_account_info(),
    //         ctx.accounts.fee_token_mint.to_account_info(),
    //         ctx.accounts
    //             .fee_token_user_associated_account
    //             .to_account_info(),
    //         ctx.accounts.fee_token_receiver.to_account_info(),
    //         ctx.accounts.fee_billing_signer.to_account_info(),
    //         ctx.accounts.fee_quoter.to_account_info(),
    //         ctx.accounts.fee_quoter_config.to_account_info(),
    //         ctx.accounts.fee_quoter_dest_chain.to_account_info(),
    //         ctx.accounts
    //             .fee_quoter_billing_token_config
    //             .to_account_info(),
    //         ctx.accounts.fee_quoter_link_token_config.to_account_info(),
    //         ctx.accounts.rmn_remote.to_account_info(),
    //         ctx.accounts.rmn_remote_curses.to_account_info(),
    //         ctx.accounts.rmn_remote_config.to_account_info(),
    //     ];

    //     // Program we are CPI'ing into = Router program id
    //     let ix = Instruction {
    //         program_id: ctx.accounts.router_program.key(),
    //         accounts: metas,
    //         data: router_ix_data, // already-encoded ccip_send bytes
    //     };

    //     // No seeds needed (authority is the tx signer).
    //     invoke(&ix, &acc_infos)?;
    //     Ok(())
    // }

    //To store the collection Info
    pub fn store_collection_info(
        ctx: Context<StoreCollectionInfo>,
        collection_mint: Pubkey,
        merkle_tree: Pubkey,
        collection_metadata: Pubkey,
        collection_master_edition: Pubkey,
        _origin_chain: String,
        _origin_contract_address: String,
        base_uri: String,
        base_name: String,
        symbol: String,
        src_chain: String,
    ) -> Result<()> {
        // (Optional) enforce caps at runtime
        require!(
            base_uri.len() <= CollectionInfo::MAX_BASE_URI,
            ProgramErrors::InvalidArgument
        );
        require!(
            base_name.len() <= CollectionInfo::MAX_BASE_NAME,
            ProgramErrors::InvalidArgument
        );
        require!(
            symbol.len() <= CollectionInfo::MAX_SYMBOL,
            ProgramErrors::InvalidArgument
        );
        require!(
            src_chain.len() <= CollectionInfo::MAX_SRC_CHAIN,
            ProgramErrors::InvalidArgument
        );

        let info = &mut ctx.accounts.collection_info_account;
        info.collection_mint = collection_mint;
        info.merkle_tree = merkle_tree;
        info.collection_metadata = collection_metadata;
        info.collection_master_edition = collection_master_edition;

        info.base_uri = base_uri;
        info.base_name = base_name;
        info.symbol = symbol;
        info.src_chain = src_chain;

        Ok(())
    }

    pub fn create_collection_nft2(
        ctx: Context<CreateCollectionNft>,
        uri: String,
        name: String,
        symbol: String,
        origin_chain: String,
        origin_contract_address: String,
    ) -> Result<()> {
        let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];

        // Create Metadata (mark as Collection via CollectionDetails::V1)
        create_metadata_accounts_v3(
            CpiContext::new_with_signer(
                ctx.accounts.token_metadata_program.to_account_info(),
                CreateMetadataAccountsV3 {
                    metadata: ctx.accounts.metadata_account.to_account_info(),
                    mint: ctx.accounts.collection_mint.to_account_info(),
                    mint_authority: ctx.accounts.bridge_pda.to_account_info(), // PDA mint acts as mint authority
                    update_authority: ctx.accounts.bridge_pda.to_account_info(), // PDA mint is update authority
                    payer: ctx.accounts.authority.to_account_info(),
                    system_program: ctx.accounts.system_program.to_account_info(),
                    rent: ctx.accounts.rent.to_account_info(),
                },
                signer_seeds,
            ),
            DataV2 {
                name,
                symbol,
                uri,
                seller_fee_basis_points: 0,
                creators: Some(vec![CreatorMPL {
                    address: ctx.accounts.authority.key(),
                    verified: false,
                    share: 100,
                }]),
                collection: None,
                uses: None,
            },
            true,  // update_authority_is_signer
            false, // is_mutable (collection metadata often immutable; set true if you need)
            Some(CollectionDetails::V1 { size: 0 }),
        )?;

        // Verify creator (authority) on metadata
        sign_metadata(CpiContext::new(
            ctx.accounts.token_metadata_program.to_account_info(),
            SignMetadata {
                creator: ctx.accounts.authority.to_account_info(),
                metadata: ctx.accounts.metadata_account.to_account_info(),
            },
        ))?;

        Ok(())
    }

    pub fn mint_collection_token(
        ctx: Context<MintCollectionToken>,
        _origin_chain: String,
        _origin_contract_address: String,
    ) -> Result<()> {
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.authority)?;
        let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];
        mint_to(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                MintTo {
                    mint: ctx.accounts.collection_mint.to_account_info(),
                    to: ctx.accounts.collection_token_account.to_account_info(),
                    authority: ctx.accounts.bridge_pda.to_account_info(),
                },
                signer_seeds,
            ),
            1,
        )?;
        Ok(())
    }

    pub fn create_collection_master_edition(
        ctx: Context<CreateCollectionMasterEdition>,
        _origin_chain: String,
        _origin_contract_address: String,
    ) -> Result<()> {
        assert_only_owner(&ctx.accounts.owner_pda, &ctx.accounts.authority)?;
        let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];
        create_master_edition_v3(
            CpiContext::new_with_signer(
                ctx.accounts.token_metadata_program.to_account_info(),
                CreateMasterEditionV3 {
                    payer: ctx.accounts.authority.to_account_info(),
                    mint: ctx.accounts.collection_mint.to_account_info(),
                    edition: ctx.accounts.master_edition.to_account_info(),
                    mint_authority: ctx.accounts.bridge_pda.to_account_info(),
                    update_authority: ctx.accounts.bridge_pda.to_account_info(),
                    metadata: ctx.accounts.metadata_account.to_account_info(),
                    token_program: ctx.accounts.token_program.to_account_info(),
                    system_program: ctx.accounts.system_program.to_account_info(),
                    rent: ctx.accounts.rent.to_account_info(),
                },
                signer_seeds,
            ),
            Some(0),
        )?;
        Ok(())
    }

    // pub fn mint_compressed_nft_mod(
    //     ctx: Context<MintCompressedNftMod>,
    //     uri_: String,
    //     name_: String,
    //     symbol_: String,
    // ) -> Result<()> {
    //     let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];

    //     let metadata = MetadataArgs {
    //         name: name_,
    //         symbol: symbol_,
    //         uri: uri_,
    //         collection: Some(Collection {
    //             key: ctx.accounts.collection_mint.key(),
    //             verified: false,
    //         }),
    //         primary_sale_happened: true,
    //         is_mutable: true,
    //         edition_nonce: None,
    //         token_standard: Some(TokenStandard::NonFungible),
    //         uses: None,
    //         token_program_version: TokenProgramVersion::Original,
    //         creators: vec![Creator {
    //             address: ctx.accounts.bridge_pda.key(),
    //             verified: true,
    //             share: 100,
    //         }],
    //         seller_fee_basis_points: 0,
    //     };

    //     MintToCollectionV1CpiBuilder::new(&ctx.accounts.bubblegum_program)
    //         .tree_config(&ctx.accounts.tree_authority)
    //         .leaf_owner(&ctx.accounts.leaf_owner)
    //         .leaf_delegate(&ctx.accounts.leaf_delegate)
    //         .merkle_tree(&ctx.accounts.merkle_tree)
    //         .payer(&ctx.accounts.bridge_pda)
    //         .tree_creator_or_delegate(&ctx.accounts.bridge_pda)
    //         .collection_authority(&ctx.accounts.bridge_pda)
    //         .collection_authority_record_pda(Some(&ctx.accounts.bubblegum_program))
    //         .collection_mint(&ctx.accounts.collection_mint)
    //         .collection_metadata(&ctx.accounts.collection_metadata)
    //         .collection_edition(&ctx.accounts.edition_account)
    //         .bubblegum_signer(&ctx.accounts.bubblegum_signer)
    //         .log_wrapper(&ctx.accounts.log_wrapper)
    //         .compression_program(&ctx.accounts.compression_program)
    //         .token_metadata_program(&ctx.accounts.token_metadata_program)
    //         .system_program(&ctx.accounts.system_program)
    //         .metadata(metadata)
    //         .invoke_signed(signer_seeds)?; // ⬅️ PDA signs

    //     Ok(())
    // }

    pub fn mint_compressed_nft(
        ctx: Context<MintCompressedNft>,
        nftid: u64,
        origin_chain: String,
        origin_contract_address: String,
    ) -> Result<()> {
        let _ = ctx.accounts.caller_state.key();
        let _ = ctx.accounts.destination_owner.key();
        let _ = nftid;
        let _ = origin_contract_address;

        let is_sol = {
            let s = ctx.accounts.collection_info_account.src_chain.as_str();
            s.eq_ignore_ascii_case("SOL")
        };
        require!(!is_sol, CustomError::CantMintOnOriginChain);

        let info = &ctx.accounts.collection_info_account;
        let uri_ = format!("{}{}.json", info.base_uri, nftid);
        let name_ = format!("{} #{}", info.base_name, nftid);
        let symbol_ = info.symbol.clone();

        let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];

        // Your metadata assembly (unchanged)
        let m = &ctx.accounts.collection_metadata;
        let metadata = MetadataArgs {
            name: name_,
            symbol: symbol_,
            uri: uri_,
            collection: Some(Collection {
                key: ctx.accounts.collection_mint.key(),
                verified: false,
            }),
            primary_sale_happened: true,
            is_mutable: true,
            edition_nonce: None,
            token_standard: Some(TokenStandard::NonFungible),
            uses: None,
            token_program_version: TokenProgramVersion::Original,
            creators: vec![Creator {
                address: ctx.accounts.bridge_pda.key(),
                verified: true,
                share: 100,
            }],
            seller_fee_basis_points: 0,
        };

        // Bind AccountInfos
        let bbg = ctx.accounts.bubblegum_program.to_account_info();
        let tree = ctx.accounts.tree_authority.to_account_info();
        let owner = ctx.accounts.destination_owner.to_account_info();
        let del = ctx.accounts.destination_owner.to_account_info();
        let mrkl = ctx.accounts.merkle_tree.to_account_info();
        let payer = ctx.accounts.bridge_pda.to_account_info();
        let pda = ctx.accounts.bridge_pda.to_account_info();
        let col_mnt = ctx.accounts.collection_mint.to_account_info();
        let col_md = ctx.accounts.collection_metadata.to_account_info();
        let edition = ctx.accounts.edition_account.to_account_info();
        let bbg_sig = ctx.accounts.bubblegum_signer.to_account_info();
        let logw = ctx.accounts.log_wrapper.to_account_info();
        let comp = ctx.accounts.compression_program.to_account_info();
        let tmdp = ctx.accounts.token_metadata_program.to_account_info();
        let sys = ctx.accounts.system_program.to_account_info();

        let mut cpi = MintToCollectionV1CpiBuilder::new(&bbg);
        cpi.tree_config(&tree)
            .leaf_owner(&owner)
            .leaf_delegate(&del)
            .merkle_tree(&mrkl)
            .payer(&payer)
            .tree_creator_or_delegate(&pda)
            .collection_authority(&pda)
            .collection_authority_record_pda(Some(&bbg)) // placeholder if no CAR PDA
            .collection_mint(&col_mnt)
            .collection_metadata(&col_md)
            .collection_edition(&edition)
            .bubblegum_signer(&bbg_sig)
            .log_wrapper(&logw)
            .compression_program(&comp)
            .token_metadata_program(&tmdp)
            .system_program(&sys)
            .metadata(metadata)
            .invoke_signed(signer_seeds)?;

        Ok(())
    }

    pub fn push_to_bridge_modified<'a, 'b, 'c, 'info>(
        ctx: Context<'a, 'b, 'c, 'info, PushToBridgeMod<'info>>,
        root: [u8; 32],
        data_hash: [u8; 32],
        creator_hash: [u8; 32],
        nonce: u64,
        index: u32,
        router_ix_data: Vec<u8>,
        amount: u64,
    ) -> Result<()> {
        // Bind AccountInfos
        let bbg = ctx.accounts.bubblegum_program.to_account_info();
        let tree = ctx.accounts.tree_authority.to_account_info();
        let owner = ctx.accounts.leaf_owner.to_account_info();
        let del = ctx.accounts.leaf_delegate.to_account_info();
        let newo = ctx.accounts.bridge_pda.to_account_info();
        let mrkl = ctx.accounts.merkle_tree.to_account_info();
        let logw = ctx.accounts.log_wrapper.to_account_info();
        let comp = ctx.accounts.compression_program.to_account_info();
        let sys = ctx.accounts.system_program.to_account_info();

        let mut t = TransferCpiBuilder::new(&bbg);
        t.tree_config(&tree)
            .leaf_owner(&owner, true)
            .leaf_delegate(&del, true)
            .new_leaf_owner(&newo)
            .merkle_tree(&mrkl)
            .log_wrapper(&logw)
            .compression_program(&comp)
            .system_program(&sys)
            .root(root)
            .data_hash(data_hash)
            .creator_hash(creator_hash)
            .nonce(nonce)
            .index(index);

        // Pass through any extra Bubblegum-required remaining accounts (e.g., proof nodes)
        for acc in ctx.remaining_accounts.iter() {
            t.add_remaining_account(acc, false, false);
        }

        // For push, the signers are the EOAs (owner/delegate), so plain invoke is fine.
        t.invoke()?;

        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            Transfer {
                from: ctx.accounts.authority.to_account_info(),
                to: ctx.accounts.to.to_account_info(),
            },
        );

        // let amount: u64 = ctx.accounts.fee_details.fee_lamports;

        // Perform the transfer
        transfer(cpi_ctx, amount)?;

        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            Transfer {
                from: ctx.accounts.authority.to_account_info(),
                to: ctx.accounts.vault_pda.to_account_info(),
            },
        );
        transfer(cpi_ctx, amount)?;

        // ---- Optional guardrails (auto-detect SOL-fee mode) ----
        // let is_sol_fee_mode = ctx.accounts.fee_token_mint.key() == Pubkey::default();
        // if is_sol_fee_mode {
        //     // For SOL fees: Token program = SystemProgram, fee token user ATA = default,
        //     // and fee_token_receiver must NOT be the default pubkey (it should be Router Config.fee_aggregator).
        //     require_keys_eq!(
        //         ctx.accounts.fee_token_program.key(),
        //         system_program::ID,
        //         ProxyError::FeeProgramMustBeSystem
        //     );
        //     require!(
        //         ctx.accounts.fee_token_user_associated_account.key() == Pubkey::default(),
        //         ProxyError::UserAtaMustBeDefault
        //     );
        //     require!(
        //         ctx.accounts.fee_token_receiver.key() != Pubkey::default(),
        //         ProxyError::ReceiverCantBeDefaultForSol
        //     );
        // }

        // ---- Build AccountMeta list in the EXACT order the Router expects ----
        let metas = vec![
            // 1) config
            AccountMeta::new_readonly(ctx.accounts.config.key(), false),
            // 2) dest_chain_state
            AccountMeta::new(ctx.accounts.dest_chain_state.key(), false),
            // 3) nonce (unchecked in Router, but writable)
            AccountMeta::new(ctx.accounts.nonce.key(), false),
            // 4) authority (signer)
            // CHANGED: use bridge_pda as the signer for the Router CPI
            AccountMeta::new(ctx.accounts.vault_pda.key(), true),
            // 5) system_program
            AccountMeta::new_readonly(ctx.accounts.system_program.key(), false),
            // ---- Fee context ----
            // 6) fee_token_program
            AccountMeta::new_readonly(ctx.accounts.fee_token_program.key(), false),
            // 7) fee_token_mint
            AccountMeta::new_readonly(ctx.accounts.fee_token_mint.key(), false),
            // 8) fee_token_user_associated_account
            AccountMeta::new_readonly(ctx.accounts.fee_token_user_associated_account.key(), false),
            // 9) fee_token_receiver  (WRITABLE per IDL)
            AccountMeta::new(ctx.accounts.fee_token_receiver.key(), false),
            // 10) fee_billing_signer
            AccountMeta::new_readonly(ctx.accounts.fee_billing_signer.key(), false),
            // ---- FeeQuoter ----
            // 11) fee_quoter
            AccountMeta::new_readonly(ctx.accounts.fee_quoter.key(), false),
            // 12) fee_quoter_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_config.key(), false),
            // 13) fee_quoter_dest_chain
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_dest_chain.key(), false),
            // 14) fee_quoter_billing_token_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_billing_token_config.key(), false),
            // 15) fee_quoter_link_token_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_link_token_config.key(), false),
            // ---- RMN ----
            // 16) rmn_remote
            AccountMeta::new_readonly(ctx.accounts.rmn_remote.key(), false),
            // 17) rmn_remote_curses
            AccountMeta::new_readonly(ctx.accounts.rmn_remote_curses.key(), false),
            // 18) rmn_remote_config
            AccountMeta::new_readonly(ctx.accounts.rmn_remote_config.key(), false),
        ];

        // Matching AccountInfos in the same order:
        let acc_infos: Vec<AccountInfo> = vec![
            ctx.accounts.config.to_account_info(),
            ctx.accounts.dest_chain_state.to_account_info(),
            ctx.accounts.nonce.to_account_info(),
            // CHANGED: PDA provided as "authority" signer for the Router CPI
            ctx.accounts.vault_pda.to_account_info(),
            ctx.accounts.system_program.to_account_info(),
            ctx.accounts.fee_token_program.to_account_info(),
            ctx.accounts.fee_token_mint.to_account_info(),
            ctx.accounts
                .fee_token_user_associated_account
                .to_account_info(),
            ctx.accounts.fee_token_receiver.to_account_info(),
            ctx.accounts.fee_billing_signer.to_account_info(),
            ctx.accounts.fee_quoter.to_account_info(),
            ctx.accounts.fee_quoter_config.to_account_info(),
            ctx.accounts.fee_quoter_dest_chain.to_account_info(),
            ctx.accounts
                .fee_quoter_billing_token_config
                .to_account_info(),
            ctx.accounts.fee_quoter_link_token_config.to_account_info(),
            ctx.accounts.rmn_remote.to_account_info(),
            ctx.accounts.rmn_remote_curses.to_account_info(),
            ctx.accounts.rmn_remote_config.to_account_info(),
        ];

        // Program we are CPI'ing into = Router program id
        let ix = Instruction {
            program_id: ctx.accounts.router_program.key(),
            accounts: metas,
            data: router_ix_data, // already-encoded ccip_send bytes
        };

        // Sign as the vault PDA
        let bump: u8 = ctx.bumps.vault_pda;
        let seeds: &[&[u8]] = &[VAULT_SEED, &[bump]]; // &[u8], &[u8]
        let signer: &[&[&[u8]]] = &[seeds];

        // Then pass them inside an array of seed-slices to invoke_signed
        invoke_signed(&ix, &acc_infos, signer)?;
        Ok(())
    }

    //From the user to the bridge + Pay Fees + send CCIP message
    pub fn push_to_bridge_mod<'a, 'b, 'c, 'info>(
        ctx: Context<'a, 'b, 'c, 'info, PushToBridgeMod<'info>>,
        root: [u8; 32],
        data_hash: [u8; 32],
        creator_hash: [u8; 32],
        nonce: u64,
        index: u32,
        router_ix_data: Vec<u8>,
        amount: u64,
    ) -> Result<()> {
        // Bind AccountInfos
        let bbg = ctx.accounts.bubblegum_program.to_account_info();
        let tree = ctx.accounts.tree_authority.to_account_info();
        let owner = ctx.accounts.leaf_owner.to_account_info();
        let del = ctx.accounts.leaf_delegate.to_account_info();
        let newo = ctx.accounts.bridge_pda.to_account_info();
        let mrkl = ctx.accounts.merkle_tree.to_account_info();
        let logw = ctx.accounts.log_wrapper.to_account_info();
        let comp = ctx.accounts.compression_program.to_account_info();
        let sys = ctx.accounts.system_program.to_account_info();

        let mut t = TransferCpiBuilder::new(&bbg);
        t.tree_config(&tree)
            .leaf_owner(&owner, true)
            .leaf_delegate(&del, true)
            .new_leaf_owner(&newo)
            .merkle_tree(&mrkl)
            .log_wrapper(&logw)
            .compression_program(&comp)
            .system_program(&sys)
            .root(root)
            .data_hash(data_hash)
            .creator_hash(creator_hash)
            .nonce(nonce)
            .index(index);

        // Pass through any extra Bubblegum-required remaining accounts (e.g., proof nodes)
        for acc in ctx.remaining_accounts.iter() {
            t.add_remaining_account(acc, false, false);
        }

        // For push, the signers are the EOAs (owner/delegate), so plain invoke is fine.
        t.invoke()?;

        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            Transfer {
                from: ctx.accounts.authority.to_account_info(),
                to: ctx.accounts.to.to_account_info(),
            },
        );

        // let amount: u64 = ctx.accounts.fee_details.fee_lamports;

        // Perform the transfer
        transfer(cpi_ctx, amount)?;

        // ---- Optional guardrails (auto-detect SOL-fee mode) ----
        // let is_sol_fee_mode = ctx.accounts.fee_token_mint.key() == Pubkey::default();
        // if is_sol_fee_mode {
        //     // For SOL fees: Token program = SystemProgram, fee token user ATA = default,
        //     // and fee_token_receiver must NOT be the default pubkey (it should be Router Config.fee_aggregator).
        //     require_keys_eq!(
        //         ctx.accounts.fee_token_program.key(),
        //         system_program::ID,
        //         ProxyError::FeeProgramMustBeSystem
        //     );
        //     require!(
        //         ctx.accounts.fee_token_user_associated_account.key() == Pubkey::default(),
        //         ProxyError::UserAtaMustBeDefault
        //     );
        //     require!(
        //         ctx.accounts.fee_token_receiver.key() != Pubkey::default(),
        //         ProxyError::ReceiverCantBeDefaultForSol
        //     );
        // }

        // ---- Build AccountMeta list in the EXACT order the Router expects ----
        let metas = vec![
            // 1) config
            AccountMeta::new_readonly(ctx.accounts.config.key(), false),
            // 2) dest_chain_state
            AccountMeta::new(ctx.accounts.dest_chain_state.key(), false),
            // 3) nonce (unchecked in Router, but writable)
            AccountMeta::new(ctx.accounts.nonce.key(), false),
            // 4) authority (signer)
            AccountMeta::new(ctx.accounts.authority.key(), true),
            // 5) system_program
            AccountMeta::new_readonly(ctx.accounts.system_program.key(), false),
            // ---- Fee context ----
            // 6) fee_token_program
            AccountMeta::new_readonly(ctx.accounts.fee_token_program.key(), false),
            // 7) fee_token_mint
            AccountMeta::new_readonly(ctx.accounts.fee_token_mint.key(), false),
            // 8) fee_token_user_associated_account
            AccountMeta::new_readonly(ctx.accounts.fee_token_user_associated_account.key(), false),
            // 9) fee_token_receiver  (WRITABLE per IDL)
            AccountMeta::new(ctx.accounts.fee_token_receiver.key(), false),
            // 10) fee_billing_signer
            AccountMeta::new_readonly(ctx.accounts.fee_billing_signer.key(), false),
            // ---- FeeQuoter ----
            // 11) fee_quoter
            AccountMeta::new_readonly(ctx.accounts.fee_quoter.key(), false),
            // 12) fee_quoter_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_config.key(), false),
            // 13) fee_quoter_dest_chain
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_dest_chain.key(), false),
            // 14) fee_quoter_billing_token_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_billing_token_config.key(), false),
            // 15) fee_quoter_link_token_config
            AccountMeta::new_readonly(ctx.accounts.fee_quoter_link_token_config.key(), false),
            // ---- RMN ----
            // 16) rmn_remote
            AccountMeta::new_readonly(ctx.accounts.rmn_remote.key(), false),
            // 17) rmn_remote_curses
            AccountMeta::new_readonly(ctx.accounts.rmn_remote_curses.key(), false),
            // 18) rmn_remote_config
            AccountMeta::new_readonly(ctx.accounts.rmn_remote_config.key(), false),
        ];

        // Matching AccountInfos in the same order:
        let acc_infos: Vec<AccountInfo> = vec![
            ctx.accounts.config.to_account_info(),
            ctx.accounts.dest_chain_state.to_account_info(),
            ctx.accounts.nonce.to_account_info(),
            ctx.accounts.authority.to_account_info(),
            ctx.accounts.system_program.to_account_info(),
            ctx.accounts.fee_token_program.to_account_info(),
            ctx.accounts.fee_token_mint.to_account_info(),
            ctx.accounts
                .fee_token_user_associated_account
                .to_account_info(),
            ctx.accounts.fee_token_receiver.to_account_info(),
            ctx.accounts.fee_billing_signer.to_account_info(),
            ctx.accounts.fee_quoter.to_account_info(),
            ctx.accounts.fee_quoter_config.to_account_info(),
            ctx.accounts.fee_quoter_dest_chain.to_account_info(),
            ctx.accounts
                .fee_quoter_billing_token_config
                .to_account_info(),
            ctx.accounts.fee_quoter_link_token_config.to_account_info(),
            ctx.accounts.rmn_remote.to_account_info(),
            ctx.accounts.rmn_remote_curses.to_account_info(),
            ctx.accounts.rmn_remote_config.to_account_info(),
        ];

        // Program we are CPI'ing into = Router program id
        let ix = Instruction {
            program_id: ctx.accounts.router_program.key(),
            accounts: metas,
            data: router_ix_data, // already-encoded ccip_send bytes
        };

        // No seeds needed (authority is the tx signer).
        invoke(&ix, &acc_infos)?;
        Ok(())
    }

    //From the bridge to the user
    pub fn pull_from_bridge<'a, 'b, 'c, 'info>(
        ctx: Context<'a, 'b, 'c, 'info, PullFromBridge<'info>>,
        root: [u8; 32],
        data_hash: [u8; 32],
        creator_hash: [u8; 32],
        nonce: u64,
        index: u32,
        nftid: u64,
        origin_chain: String,
        origin_contract_address: String,
    ) -> Result<()> {
        // let expected = ctx.accounts.payer.key().to_string().to_lowercase();
        // let actual = ctx.accounts.message_pda.destination_address.as_str();

        // require!(actual == expected, MintError::DestinationNotPayer);

        // require_eq!(
        //     ctx.accounts.message_pda.nftid,
        //     nftid,
        //     MintError::NftIdMismatch
        // );

        // let passed_src = origin_contract_address.to_lowercase();
        // let stored_src = ctx.accounts.message_pda.src_coll_address.as_str();
        // require!(
        //     stored_src == passed_src.as_str(),
        //     MintError::OriginContractMismatch
        // );

        // let is_sol = {
        //     let s = ctx.accounts.collection_info_account.src_chain.as_str();
        //     s.eq_ignore_ascii_case("SOL")
        // };
        // require!(is_sol, CustomError::CantBridgeOnNonOriginChain);

        // Bind AccountInfos
        let bbg = ctx.accounts.bubblegum_program.to_account_info();
        let tree = ctx.accounts.tree_authority.to_account_info();
        let mrkl = ctx.accounts.merkle_tree.to_account_info();
        let logw = ctx.accounts.log_wrapper.to_account_info();
        let comp = ctx.accounts.compression_program.to_account_info();
        let sys = ctx.accounts.system_program.to_account_info();

        // Current owner & delegate are the bridge PDA (custodian)
        let bridge_ai = ctx.accounts.bridge_pda.to_account_info();
        let newo = ctx.accounts.new_leaf_owner.to_account_info();

        let mut t = TransferCpiBuilder::new(&bbg);
        t.tree_config(&tree)
            // the PDA is both owner & (if applicable) delegate; mark as signer but we’ll supply seeds below
            .leaf_owner(&bridge_ai, true)
            .leaf_delegate(&bridge_ai, true)
            .new_leaf_owner(&newo)
            .merkle_tree(&mrkl)
            .log_wrapper(&logw)
            .compression_program(&comp)
            .system_program(&sys)
            .root(root)
            .data_hash(data_hash)
            .creator_hash(creator_hash)
            .nonce(nonce)
            .index(index);

        for acc in ctx.remaining_accounts.iter() {
            t.add_remaining_account(acc, false, false);
        }

        // PDA signing for the bridge. Grab bump from Anchor.
        // let bridge_bump = *ctx.bumps.get("bridge_pda").expect("bridge_pda bump");
        // let seeds: &[&[u8]] = &[BRIDGE.as_bytes(), &[bridge_bump]];
        // let signer_seeds: &[&[&[u8]]] = &[&seeds];
        let signer_seeds: &[&[&[u8]]] = &[&[BRIDGE.as_bytes(), &[ctx.bumps.bridge_pda]]];

        // Use the signed variant so Bubblegum sees the PDA as the signer.
        t.invoke_signed(signer_seeds)?;
        Ok(())
    }

}

#[account]
pub struct Vault {}

#[account]
#[derive(InitSpace)]
pub struct FeeDetails {
    /// Where to send collected fees
    pub fee_receiver: Pubkey,
    /// Flat fee in lamports
    pub fee_lamports: u64,
    /// PDA bump
    pub bump: u8,
}

#[derive(Accounts)]
pub struct CreateVault<'info> {
    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Account<'info, Owner>,

    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump,
    )]
    pub vault: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct WithdrawFromVault<'info> {
    // Same owner check you use in create_vault
    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Account<'info, Owner>,

    // The authority you consider "owner" in your assert_only_owner
    pub payer: Signer<'info>,

    // Your PDA vault (system-owned is fine for a lamports vault)
    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump,
    )]
    pub vault: SystemAccount<'info>,

    // Where to send funds
    #[account(mut)]
    pub recipient: SystemAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[account]
pub struct MessageStorageNew {
    pub nftid: u64,                  // 8
    pub src_coll_address: String,    // 4 + len
    pub status: u8,                  // 1 (0 or 1)
    pub destination_address: String, // 4 + len
}

#[account]
pub struct Owner {
    pub owner: Pubkey,
}

#[derive(Accounts)]
#[instruction(nftid: u64, src_coll_address: String, status: u8, destination_address: String)]
pub struct CreateMessageNew<'info> {
    /// CHECK: receiver-side PDA proving the active CCIP receiver initialized this route
    #[account(
        owner = CCIP_RECIEVER_PROGRAM,
        seeds = [CCIP_RECIEVER_PROGRAM_SEED],
        bump,
        seeds::program = CCIP_RECIEVER_PROGRAM
    )]
    pub caller_state: UncheckedAccount<'info>,

    // payer/signing PDA
    #[account(mut, seeds = [VAULT_SEED], bump)]
    pub vault: SystemAccount<'info>,

    // PDA to be created: seeds = ["msg", nftid.to_le_bytes()]
    #[account(mut, seeds = [MSG_SEED, &nftid.to_le_bytes(),hash(src_coll_address.to_lowercase().as_bytes()).as_ref()], bump)]
    pub message_pda: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(id: u64 , src_coll_address:String)]
pub struct DeleteMessage<'info> {
    #[account(mut, seeds = [VAULT_SEED], bump)]
    pub vault: SystemAccount<'info>,

    #[account(
        mut,
        seeds = [MSG_SEED, &id.to_le_bytes(),hash(src_coll_address.to_lowercase().as_bytes()).as_ref()],
        bump,
        close = vault
    )]
    pub message: Account<'info, MessageStorageNew>,

    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Account<'info, Owner>,

    #[account(mut, constraint = authority.key() == owner_pda.owner @ CustomError::CollectionNFTCreationError)]
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct InitOwner<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    #[account(
        init,                               // create once
        seeds = [OWNER_SEED],
        bump,
        payer = payer,
        space = 8 + 32,                     // discriminator + Pubkey
    )]
    pub owner_pda: Account<'info, Owner>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct TransferOwnership<'info> {
    #[account(mut)]
    pub caller: Signer<'info>,

    #[account(
        mut,
        seeds = [OWNER_SEED],
        bump
    )]
    pub owner_pda: Account<'info, Owner>,
}

#[derive(Accounts)]
pub struct CreateFeeDetails<'info> {
    /// Payer for account creation
    #[account(mut)]
    pub payer: Signer<'info>,

    #[account(
        init,
        payer = payer,
        seeds = [FEE_SEED],
        bump,
        space = 8 + FeeDetails::INIT_SPACE
    )]
    pub fee_details: Account<'info, FeeDetails>,

    #[account(
        mut,
        seeds = [OWNER_SEED],
        bump
    )]
    pub owner_pda: Account<'info, Owner>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct UpdateFeeDetails<'info> {
    #[account(mut)]
    pub caller: Signer<'info>,

    #[account(
        mut,
        seeds = [FEE_SEED],
        bump 
    )]
    pub fee_details: Account<'info, FeeDetails>,

    #[account(
        mut,
        seeds = [OWNER_SEED],
        bump
    )]
    pub owner_pda: Account<'info, Owner>,
}
// #[derive(Accounts)]
// pub struct CreateMerkleTree<'info> {
//     #[account(mut)]
//     pub payer: Signer<'info>,

//     /// The Merkle tree account, owned by the compression program
//     #[account(
//         init,
//         payer = payer,
//         space = 36936, // should be calculated client-side using getConcurrentMerkleTreeAccountSize
//         owner = compression_program.key()
//     )]
//     /// CHECK: Raw account, state managed by the compression program
//     pub merkle_tree: AccountInfo<'info>,

//     /// CHECK
//     pub compression_program: UncheckedAccount<'info>,

//     pub system_program: Program<'info, System>,
// }

#[derive(Accounts)]
pub struct Initialize<'info> {
    /// Pays rent for all newly created accounts and funds the vault
    #[account(mut)]
    pub payer: Signer<'info>,

    /// The account that will become the owner (must sign)
    pub authority: Signer<'info>,

    /// Create the Owner PDA once
    #[account(
        init,
        payer = payer,
        seeds = [OWNER_SEED],
        bump,
        space = 8 + 32 // disc + Pubkey
    )]
    pub owner_pda: Account<'info, Owner>,

    /// Create FeeDetails once
    #[account(
        init,
        payer = payer,
        seeds = [FEE_SEED],
        bump,
        space = 8 + FeeDetails::INIT_SPACE
    )]
    pub fee_details: Account<'info, FeeDetails>,

    /// CHECK: vault PDA is created manually in the handler so it can remain a system account
    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump,
    )]
    pub vault: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(
    collection_mint: Pubkey,
    merkle_tree: Pubkey,
    collection_metadata: Pubkey,
    collection_master_edition: Pubkey,
    origin_chain: String,
    origin_contract_address: String,
    base_uri: String,
    base_name: String,
    symbol: String
)]
pub struct StoreCollectionInfo<'info> {
    #[account(
        init_if_needed,
        payer = user,
        seeds = [
            COLLECTION_INFO,
            origin_chain.as_bytes(),
            hash(origin_contract_address.to_lowercase().as_bytes()).as_ref(),
        ],
        bump,
        space = 8 + CollectionInfo::INIT_SPACE
    )]
    pub collection_info_account: Box<Account<'info, CollectionInfo>>,

    #[account(mut)]
    pub user: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(
    uri: String,
    name: String,
    symbol: String,
    origin_chain: String,
    origin_contract_address: String
)]
pub struct CreateCollectionNft<'info> {
    // Your authority (hardcoded address check)
    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Box<Account<'info, Owner>>,

    #[account(mut, constraint = authority.key() == owner_pda.owner @ CustomError::CollectionNFTCreationError)]
    pub authority: Signer<'info>,

    /// CHECK: bridge PDA initialized if needed
    #[account(
        init_if_needed,
        payer = authority,
        seeds = [BRIDGE.as_bytes()],
        bump,
        space = 8
    )]
    pub bridge_pda: UncheckedAccount<'info>,

    // PDA mint for the collection
    #[account(
        init_if_needed,
        payer = authority,
        mint::decimals = 0,
        mint::authority = bridge_pda,
        mint::freeze_authority = bridge_pda,
        seeds = [COLLECTION.as_bytes(), origin_chain.as_bytes(),  hash(origin_contract_address.to_lowercase().as_bytes()).as_ref()],
        bump,
    )]
    pub collection_mint: Box<Account<'info, Mint>>,

    /// CHECK: Metadata PDA (address checked at runtime by TM)
    #[account(mut)]
    pub metadata_account: UncheckedAccount<'info>,

    /// CHECK: Master Edition PDA (address checked at runtime by TM)
    #[account(mut)]
    pub master_edition: UncheckedAccount<'info>,

    // Programs
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub token_metadata_program: Program<'info, Metadata>,
    pub rent: Sysvar<'info, Rent>,
}

// #[derive(Accounts)]
// pub struct MintCompressedNftMod<'info> {
//     /// CHECK: Bubblegum program
//     pub bubblegum_program: UncheckedAccount<'info>,

//     /// CHECK: Tree authority PDA
//     #[account(mut)]
//     pub tree_authority: UncheckedAccount<'info>,

//     /// CHECK: Owner & delegate of the leaf (can be same)
//     pub leaf_owner: UncheckedAccount<'info>,
//     pub leaf_delegate: UncheckedAccount<'info>,

//     /// CHECK: ConcurrentMerkleTree
//     #[account(mut)]
//     pub merkle_tree: UncheckedAccount<'info>,

//     /// PDA that will be **payer & authority**
//     #[account(mut, seeds = [BRIDGE.as_bytes()], bump)]
//     /// CHECK:
//     pub bridge_pda: AccountInfo<'info>,

//     /// Collection
//     #[account(mut)]
//     pub collection_mint: AccountInfo<'info>,
//     #[account(mut)]
//     pub collection_metadata: AccountInfo<'info>,
//     #[account(mut)]
//     pub edition_account: AccountInfo<'info>,

//     /// CHECK: Remaining programs
//     pub bubblegum_signer: UncheckedAccount<'info>,
//     pub log_wrapper: UncheckedAccount<'info>,
//     pub compression_program: UncheckedAccount<'info>,
//     pub token_metadata_program: UncheckedAccount<'info>,
//     pub system_program: Program<'info, System>,
// }

#[derive(Accounts)]
#[instruction(origin_chain: String, origin_contract_address: String)]
pub struct MintCollectionToken<'info> {
    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Box<Account<'info, Owner>>,

    #[account(mut, constraint = authority.key() == owner_pda.owner @ CustomError::CollectionNFTCreationError)]
    pub authority: Signer<'info>,

    /// CHECK:
    #[account(seeds = [BRIDGE.as_bytes()], bump)]
    pub bridge_pda: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [COLLECTION.as_bytes(), origin_chain.as_bytes(),  hash(origin_contract_address.to_lowercase().as_bytes()).as_ref()],
        bump,
    )]
    pub collection_mint: Box<Account<'info, Mint>>,

    #[account(mut)]
    pub collection_token_account: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
#[instruction(origin_chain: String, origin_contract_address: String)]
pub struct CreateCollectionMasterEdition<'info> {
    #[account(seeds = [OWNER_SEED], bump)]
    pub owner_pda: Box<Account<'info, Owner>>,

    #[account(mut, constraint = authority.key() == owner_pda.owner @ CustomError::CollectionNFTCreationError)]
    pub authority: Signer<'info>,

    /// CHECK:
    #[account(seeds = [BRIDGE.as_bytes()], bump)]
    pub bridge_pda: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [COLLECTION.as_bytes(), origin_chain.as_bytes(),  hash(origin_contract_address.to_lowercase().as_bytes()).as_ref()],
        bump,
    )]
    pub collection_mint: Box<Account<'info, Mint>>,

    #[account(mut)]
    pub metadata_account: UncheckedAccount<'info>,

    #[account(mut)]
    pub master_edition: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
    pub token_metadata_program: Program<'info, Metadata>,
    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
#[instruction(nftid: u64, origin_chain: String, origin_contract_address: String)]
pub struct MintCompressedNft<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: final recipient of the minted cNFT
    pub destination_owner: UncheckedAccount<'info>,

    /// CHECK: receiver-side PDA must sign this CPI to authorize minting
    #[account(
        seeds = [CCIP_RECIEVER_PROGRAM_SEED],
        bump,
        seeds::program = CCIP_RECIEVER_PROGRAM
    )]
    pub caller_state: Signer<'info>,

    /// CHECK:
    #[account(seeds = [BRIDGE.as_bytes()], bump)]
    pub bridge_pda: UncheckedAccount<'info>,

    /// CHECK:
    #[account(
        mut,
        seeds = [merkle_tree.key().as_ref()],
        bump,
        seeds::program = bubblegum_program.key()
    )]
    pub tree_authority: UncheckedAccount<'info>,

    /// CHECK:
    #[account(mut)]
    pub merkle_tree: UncheckedAccount<'info>,

    /// CHECK:
    #[account(
        seeds = ["collection_cpi".as_bytes()],
        seeds::program = bubblegum_program.key(),
        bump,
    )]
    pub bubblegum_signer: UncheckedAccount<'info>,

    /// CHECK
    pub log_wrapper: UncheckedAccount<'info>,
    /// CHECK
    pub compression_program: UncheckedAccount<'info>,
    /// CHECK
    pub bubblegum_program: UncheckedAccount<'info>,

    pub token_metadata_program: Program<'info, Metadata>,
    pub system_program: Program<'info, System>,

    pub collection_mint: Account<'info, Mint>,
    #[account(mut)]
    pub collection_metadata: Account<'info, MetadataAccount>,
    /// CHECK:
    pub edition_account: UncheckedAccount<'info>,

    #[account(
        seeds = [
            COLLECTION_INFO,
            origin_chain.as_bytes(),
            hash(origin_contract_address.to_lowercase().as_bytes()).as_ref(),
        ],
        bump
    )]
    pub collection_info_account: Account<'info, CollectionInfo>,
}

#[derive(Accounts)]
pub struct PushToBridge<'info> {
    // Current owner & (optional) delegate must sign the push.
    #[account(mut)]
    pub leaf_owner: Signer<'info>,
    #[account(mut)]
    pub leaf_delegate: Signer<'info>,

    /// CHECK:
    #[account(
        mut,
        seeds = [merkle_tree.key().as_ref()],
        bump,
        seeds::program = bubblegum_program.key()
    )]
    pub tree_authority: UncheckedAccount<'info>,

    /// CHECK:
    #[account(mut)]
    pub merkle_tree: UncheckedAccount<'info>,

    /// CHECK: PDA that will receive custody
    #[account(
        mut,
        seeds = [BRIDGE.as_bytes()],
        bump
    )]
    pub bridge_pda: UncheckedAccount<'info>,

    /// CHECK
    pub log_wrapper: UncheckedAccount<'info>,
    /// CHECK
    pub compression_program: UncheckedAccount<'info>,
    /// CHECK
    pub bubblegum_program: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct PushToBridgeMod<'info> {
    // Current owner & (optional) delegate must sign the push.
    #[account(mut)]
    pub leaf_owner: Signer<'info>,
    #[account(mut)]
    pub leaf_delegate: Signer<'info>,

    /// CHECK:
    #[account(
        mut,
        seeds = [merkle_tree.key().as_ref()],
        bump,
        seeds::program = bubblegum_program.key()
    )]
    pub tree_authority: UncheckedAccount<'info>,

    /// CHECK:
    #[account(mut)]
    pub merkle_tree: UncheckedAccount<'info>,

    /// CHECK: PDA that will receive custody
    #[account(
        mut,
        seeds = [BRIDGE.as_bytes()],
        bump
    )]
    pub bridge_pda: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump,
    )]
    pub vault_pda: SystemAccount<'info>,

    // #[account(
    //     seeds = [FEE_SEED],
    //     bump
    // )]
    // pub fee_details: Account<'info, FeeDetails>,
    // pub fee_details: Account<'info, FeeDetails>,
    /// CHECK
    pub log_wrapper: UncheckedAccount<'info>,
    /// CHECK
    pub compression_program: UncheckedAccount<'info>,
    /// CHECK
    pub bubblegum_program: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,

    /// Router program id (devnet: Ccip842gzYHhvdDkSyi2YVCoAWPbYJoApMFzSxQroE9C)
    /// CHECK:
    pub router_program: UncheckedAccount<'info>,

    // ---- Router context ----
    /// CHECK: PDA = [ "config" ]
    pub config: UncheckedAccount<'info>,
    /// CHECK: PDA = [ "dest_chain_state", dest_selector_le ]
    #[account(mut)]
    pub dest_chain_state: UncheckedAccount<'info>,
    /// CHECK: PDA = [ "nonce", dest_selector_le, authority ]
    #[account(mut)]
    pub nonce: UncheckedAccount<'info>,
    /// Transaction signer (forwarded as signer to Router)
    #[account(mut)]
    pub authority: Signer<'info>,

    // ---- Fee context ----
    /// CHECK: SystemProgram in SOL fee mode; Token program in SPL fee mode
    pub fee_token_program: UncheckedAccount<'info>,
    /// CHECK: Pubkey::default() in SOL fee mode; SPL mint in SPL mode
    pub fee_token_mint: UncheckedAccount<'info>,
    /// CHECK: Pubkey::default() in SOL fee mode; user ATA in SPL mode
    pub fee_token_user_associated_account: UncheckedAccount<'info>,
    /// CHECK: WRITABLE. In SOL mode = Router Config.fee_aggregator. In SPL mode = Router’s fee ATA.
    #[account(mut)]
    pub fee_token_receiver: UncheckedAccount<'info>,
    /// CHECK: Router PDA [ "fee_billing_signer" ]
    pub fee_billing_signer: UncheckedAccount<'info>,

    // ---- FeeQuoter ----
    /// CHECK: FeeQuoter program id
    pub fee_quoter: UncheckedAccount<'info>,
    /// CHECK: FeeQuoter PDA [ "config" ]
    pub fee_quoter_config: UncheckedAccount<'info>,
    /// CHECK: FeeQuoter PDA [ "dest_chain", dest_selector_le ]
    pub fee_quoter_dest_chain: UncheckedAccount<'info>,
    /// CHECK: FeeQuoter PDA [ "fee_billing_token_config", mint ]
    pub fee_quoter_billing_token_config: UncheckedAccount<'info>,
    /// CHECK: FeeQuoter PDA [ "fee_billing_token_config", LINK mint ]
    pub fee_quoter_link_token_config: UncheckedAccount<'info>,

    // ---- RMN ----
    /// CHECK: RMN Remote program id
    pub rmn_remote: UncheckedAccount<'info>,
    /// CHECK: RMN PDA [ "curses" ]
    pub rmn_remote_curses: UncheckedAccount<'info>,
    /// CHECK: RMN PDA [ "config" ]
    pub rmn_remote_config: UncheckedAccount<'info>,

    // #[account(mut, constraint = to.key() == fee_details.fee_receiver @ VaultError::WrongFeeReceiver)]
    #[account(mut)]
    pub to: AccountInfo<'info>,
}

#[derive(Accounts)]
#[instruction(root: [u8; 32],
        data_hash: [u8; 32],
        creator_hash: [u8; 32],
        nonce: u64,
        index: u32,
        nftid: u64,
        origin_chain: String,
        origin_contract_address: String)]
pub struct PullFromBridge<'info> {
    pub payer: Signer<'info>,

    /// CHECK:
    #[account(
        mut,
        seeds = [BRIDGE.as_bytes()],
        bump
    )]
    pub bridge_pda: UncheckedAccount<'info>,

    /// CHECK:
    #[account(
        mut,
        seeds = [merkle_tree.key().as_ref()],
        bump,
        seeds::program = bubblegum_program.key()
    )]
    pub tree_authority: UncheckedAccount<'info>,

    /// CHECK:
    #[account(mut)]
    pub merkle_tree: UncheckedAccount<'info>,

    /// CHECK: final recipient after bridge custody
    #[account(mut)]
    pub new_leaf_owner: UncheckedAccount<'info>,

    /// CHECK
    pub log_wrapper: UncheckedAccount<'info>,
    /// CHECK
    pub compression_program: UncheckedAccount<'info>,
    /// CHECK
    pub bubblegum_program: UncheckedAccount<'info>,

    #[account(mut, seeds = [VAULT_SEED], bump)]
    pub vault: SystemAccount<'info>,

    // #[account(mut, seeds = [MSG_SEED, &nftid.to_le_bytes(),hash(origin_contract_address.to_lowercase().as_bytes()).as_ref()], bump,close = vault )]
    // pub message_pda: Account<'info, MessageStorageNew>,
    #[account(
        seeds = [
            COLLECTION_INFO,
            origin_chain.as_bytes(),
            hash(origin_contract_address.to_lowercase().as_bytes()).as_ref(),
        ],
        bump
    )]
    pub collection_info_account: Account<'info, CollectionInfo>,

    pub system_program: Program<'info, System>,
}

// #[derive(Accounts)]
// pub struct CcipSend<'info> {
//     /// Router program id (devnet: Ccip842gzYHhvdDkSyi2YVCoAWPbYJoApMFzSxQroE9C)
//     /// CHECK:
//     pub router_program: UncheckedAccount<'info>,

//     // ---- Router context ----
//     /// CHECK: PDA = [ "config" ]
//     pub config: UncheckedAccount<'info>,
//     /// CHECK: PDA = [ "dest_chain_state", dest_selector_le ]
//     #[account(mut)]
//     pub dest_chain_state: UncheckedAccount<'info>,
//     /// CHECK: PDA = [ "nonce", dest_selector_le, authority ]
//     #[account(mut)]
//     pub nonce: UncheckedAccount<'info>,
//     /// Transaction signer (forwarded as signer to Router)
//     #[account(mut)]
//     pub authority: Signer<'info>,
//     pub system_program: Program<'info, System>,

//     // ---- Fee context ----
//     /// CHECK: SystemProgram in SOL fee mode; Token program in SPL fee mode
//     pub fee_token_program: UncheckedAccount<'info>,
//     /// CHECK: Pubkey::default() in SOL fee mode; SPL mint in SPL mode
//     pub fee_token_mint: UncheckedAccount<'info>,
//     /// CHECK: Pubkey::default() in SOL fee mode; user ATA in SPL mode
//     pub fee_token_user_associated_account: UncheckedAccount<'info>,
//     /// CHECK: WRITABLE. In SOL mode = Router Config.fee_aggregator. In SPL mode = Router’s fee ATA.
//     #[account(mut)]
//     pub fee_token_receiver: UncheckedAccount<'info>,
//     /// CHECK: Router PDA [ "fee_billing_signer" ]
//     pub fee_billing_signer: UncheckedAccount<'info>,

//     // ---- FeeQuoter ----
//     /// CHECK: FeeQuoter program id
//     pub fee_quoter: UncheckedAccount<'info>,
//     /// CHECK: FeeQuoter PDA [ "config" ]
//     pub fee_quoter_config: UncheckedAccount<'info>,
//     /// CHECK: FeeQuoter PDA [ "dest_chain", dest_selector_le ]
//     pub fee_quoter_dest_chain: UncheckedAccount<'info>,
//     /// CHECK: FeeQuoter PDA [ "fee_billing_token_config", mint ]
//     pub fee_quoter_billing_token_config: UncheckedAccount<'info>,
//     /// CHECK: FeeQuoter PDA [ "fee_billing_token_config", LINK mint ]
//     pub fee_quoter_link_token_config: UncheckedAccount<'info>,

//     // ---- RMN ----
//     /// CHECK: RMN Remote program id
//     pub rmn_remote: UncheckedAccount<'info>,
//     /// CHECK: RMN PDA [ "curses" ]
//     pub rmn_remote_curses: UncheckedAccount<'info>,
//     /// CHECK: RMN PDA [ "config" ]
//     pub rmn_remote_config: UncheckedAccount<'info>,
// }

#[account]
#[derive(InitSpace)]
pub struct CollectionInfo {
    // Required accounts
    pub collection_mint: Pubkey,           // 32
    pub merkle_tree: Pubkey,               // 32
    pub collection_metadata: Pubkey,       // 32
    pub collection_master_edition: Pubkey, // 32

    // Metadata bases for mint-time derivation
    #[max_len(200)]
    pub base_uri: String, // e.g. "https://cdn.example.com/nfts/"
    #[max_len(64)]
    pub base_name: String, // e.g. "My Collection"
    #[max_len(16)]
    pub symbol: String, // e.g. "MYC"
    #[max_len(16)]
    pub src_chain: String, // e.g. "MYC"
}

impl CollectionInfo {
    pub const MAX_BASE_URI: usize = 200;
    pub const MAX_BASE_NAME: usize = 64;
    pub const MAX_SYMBOL: usize = 16;
    pub const MAX_SRC_CHAIN: usize = 16;
}

#[error_code]
pub enum ProxyError {
    #[msg("fee_token_program must be SystemProgram for SOL fee mode")]
    FeeProgramMustBeSystem,
    #[msg("fee_token_user_associated_account must be default (Pubkey::default()) in SOL fee mode")]
    UserAtaMustBeDefault,
    #[msg(
        "fee_token_receiver must not be default in SOL fee mode (use Router Config.fee_aggregator)"
    )]
    ReceiverCantBeDefaultForSol,
    #[msg("caller is not the owner")]
    OnlyOwner,
}

#[error_code]
pub enum MintError {
    #[msg("Destination in message_pda must equal payer")]
    DestinationNotPayer,
    #[msg("Invalid message_pda data")]
    BadMessageAccount,
    #[msg("nftid passed does not match ccip message received NFT Id")]
    NftIdMismatch,
    #[msg("origin_contract_address does not match ccip message received Collection address")]
    OriginContractMismatch,
}

#[error_code]
pub enum ProgramErrors {
    #[msg("Invalid Arguments passed")]
    InvalidArgument,
}

#[error_code]
pub enum VaultError {
    #[msg("Insufficient vault balance")]
    InsufficientVaultBalance,
    #[msg("This withdrawal would close the vault")]
    WouldCloseVault,
    #[msg("Fee receiver does not match the 'to' account")]
    WrongFeeReceiver,
}

#[error_code]
pub enum CustomError {
    #[msg("Can't mint on origin chain")]
    CantMintOnOriginChain,
    #[msg("Only owner can create a collection nft !!")]
    CollectionNFTCreationError,
    #[msg("Can't bridge on non  origin chain")]
    CantBridgeOnNonOriginChain,
    #[msg("authority signer must equal new_owner")]
    AuthorityMismatch,
}
