use std::{env, path::Path, time::Duration};

use anyhow::{anyhow, bail, Context, Result};
use anchor_lang::{solana_program::hash::hashv, InstructionData, ToAccountMetas};
use borsh::BorshSerialize;
use mpl_bubblegum::{accounts::TreeConfig, instructions::CreateTreeConfigBuilder};
use mpl_token_metadata::ID as TOKEN_METADATA_PROGRAM_ID;
use solana_client::rpc_client::RpcClient;
use solana_program::{hash::hash, instruction::{AccountMeta, Instruction}, system_instruction, system_program};
use solana_sdk::{
    commitment_config::CommitmentConfig,
    pubkey::Pubkey,
    signature::{read_keypair_file, write_keypair_file, Keypair, Signature, Signer},
    transaction::Transaction,
};
use spl_account_compression::{state::CONCURRENT_MERKLE_TREE_HEADER_SIZE_V1, ConcurrentMerkleTree};

const DEFAULT_MAX_DEPTH: usize = 14;
const DEFAULT_MAX_BUFFER_SIZE: usize = 64;
const ASSET_PROGRAM_ID: &str = "BLraGeYr2uPW7pPPHLiYq3JzC2seVSDy9zFMoF3NM7iQ";
const ASSET_OWNER_SEED: &[u8] = b"Owner";
const ASSET_FEE_SEED: &[u8] = b"Fee_Details";
const ASSET_VAULT_SEED: &[u8] = b"VAULT";
const ASSET_BRIDGE_SEED: &[u8] = b"Bridge";
const ASSET_COLLECTION_LABEL: &[u8] = b"Collection";
const ASSET_COLLECTION_INFO_SEED: &[u8] = b"Collection_Info";

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let command = args.next().ok_or_else(|| anyhow!("missing command"))?;
    match command.as_str() {
        "receiver-init" => receiver_init(&collect(args))?,
        "receiver-init-resources" => receiver_init_resources(&collect(args))?,
        "receiver-set-route" => receiver_set_route(&collect(args))?,
        "asset-init" => asset_init(&collect(args))?,
        "asset-bootstrap-owner" => asset_bootstrap_owner(&collect(args))?,
        "tree-create" => tree_create(&collect(args))?,
        "asset-create-collection" => asset_create_collection(&collect(args))?,
        "asset-mint-collection-token" => asset_mint_collection_token(&collect(args))?,
        "asset-create-master-edition" => asset_create_master_edition(&collect(args))?,
        "asset-store-collection-info" => asset_store_collection_info(&collect(args))?,
        other => bail!("unknown command: {other}"),
    }
    Ok(())
}

fn collect(args: impl Iterator<Item = String>) -> Vec<String> {
    args.collect()
}

fn rpc(url: &str) -> RpcClient {
    RpcClient::new_with_timeouts_and_commitment(
        url.to_string(),
        Duration::from_secs(120),
        CommitmentConfig::confirmed(),
        Duration::from_secs(120),
    )
}

fn payer(path: &str) -> Result<Keypair> {
    read_keypair_file(path).map_err(|e| anyhow!(e.to_string())).with_context(|| format!("failed to read keypair {path}"))
}

fn send_tx(rpc: &RpcClient, payer: &Keypair, instructions: Vec<Instruction>, extra_signers: &[&Keypair]) -> Result<Signature> {
    let mut signers: Vec<&Keypair> = vec![payer];
    signers.extend_from_slice(extra_signers);
    let blockhash = rpc.get_latest_blockhash()?;
    let tx = Transaction::new_signed_with_payer(&instructions, Some(&payer.pubkey()), &signers, blockhash);
    match rpc.send_and_confirm_transaction(&tx) {
        Ok(sig) => Ok(sig),
        Err(err) => {
            if let Ok(sim) = rpc.simulate_transaction(&tx) {
                if let Some(logs) = sim.value.logs {
                    eprintln!("simulation logs:");
                    for line in logs {
                        eprintln!("{line}");
                    }
                }
            }
            Err(err.into())
        }
    }
}

fn parse_pubkey(s: &str) -> Result<Pubkey> {
    s.parse().with_context(|| format!("invalid pubkey: {s}"))
}

fn parse_bool(s: &str) -> Result<bool> {
    match s {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => bail!("invalid bool: {s}"),
    }
}

fn parse_sender(s: &str) -> Result<Vec<u8>> {
    if let Some(stripped) = s.strip_prefix("0x") {
        Ok(hex::decode(stripped)?)
    } else {
        Ok(s.as_bytes().to_vec())
    }
}

fn receiver_init(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        bail!("usage: receiver-init <rpc_url> <payer_keypair> <router_pubkey> <asset_program_pubkey>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let router = parse_pubkey(&args[2])?;
    let asset_program = parse_pubkey(&args[3])?;
    let (state, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::STATE_SEED], &ccip_basic_receiver::ID);
    let ix = Instruction {
        program_id: ccip_basic_receiver::ID,
        accounts: ccip_basic_receiver::accounts::Initialize {
            payer: payer.pubkey(),
            state,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
        data: ccip_basic_receiver::instruction::Initialize { router, asset_program }.data(),
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("receiver-init signature: {sig}");
    println!("receiver-state: {state}");
    Ok(())
}

fn receiver_init_resources(args: &[String]) -> Result<()> {
    if args.len() != 2 {
        bail!("usage: receiver-init-resources <rpc_url> <payer_keypair>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let (state, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::STATE_SEED], &ccip_basic_receiver::ID);
    let (messages_storage, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::MESSAGES_STORAGE_SEED], &ccip_basic_receiver::ID);
    let (token_admin, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::TOKEN_ADMIN_SEED], &ccip_basic_receiver::ID);
    let (caller_state, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::RECEIVER_AUTH_SEED], &ccip_basic_receiver::ID);
    let ix = Instruction {
        program_id: ccip_basic_receiver::ID,
        accounts: ccip_basic_receiver::accounts::InitializeResources {
            payer: payer.pubkey(),
            state,
            messages_storage,
            token_admin,
            caller_state,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
        data: ccip_basic_receiver::instruction::InitializeResources {}.data(),
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("receiver-init-resources signature: {sig}");
    println!("messages_storage: {messages_storage}");
    println!("caller_state: {caller_state}");
    Ok(())
}

fn receiver_set_route(args: &[String]) -> Result<()> {
    if args.len() != 5 {
        bail!("usage: receiver-set-route <rpc_url> <payer_keypair> <source_chain_selector> <sender_hex_or_utf8> <enabled>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let source_chain_selector: u64 = args[2].parse()?;
    let sender = parse_sender(&args[3])?;
    let enabled = parse_bool(&args[4])?;
    let (state, _) = Pubkey::find_program_address(&[ccip_basic_receiver::constants::STATE_SEED], &ccip_basic_receiver::ID);
    let (route_config, _) = Pubkey::find_program_address(
        &[
            ccip_basic_receiver::constants::ROUTE_CONFIG_SEED,
            &source_chain_selector.to_le_bytes(),
            sender.as_slice(),
        ],
        &ccip_basic_receiver::ID,
    );
    let ix = Instruction {
        program_id: ccip_basic_receiver::ID,
        accounts: ccip_basic_receiver::accounts::SetRoute {
            state,
            authority: payer.pubkey(),
            route_config,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
        data: ccip_basic_receiver::instruction::SetRoute {
            source_chain_selector,
            sender: sender.clone(),
            enabled,
        }
        .data(),
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("receiver-set-route signature: {sig}");
    println!("route_config: {route_config}");
    Ok(())
}

fn asset_init(args: &[String]) -> Result<()> {
    if args.len() != 5 {
        bail!("usage: asset-init <rpc_url> <payer_keypair> <fee_receiver_pubkey> <fee_lamports> <fund_amount>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let fee_receiver = parse_pubkey(&args[2])?;
    let fee_lamports: u64 = args[3].parse()?;
    let fund_amount: u64 = args[4].parse()?;
    let asset_program = asset_program_id()?;
    let (owner_pda, _) = Pubkey::find_program_address(&[ASSET_OWNER_SEED], &asset_program);
    let (fee_details, _) = Pubkey::find_program_address(&[ASSET_FEE_SEED], &asset_program);
    let (vault, _) = Pubkey::find_program_address(&[ASSET_VAULT_SEED], &asset_program);
    let ix = Instruction {
        program_id: asset_program,
        accounts: vec![
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new_readonly(payer.pubkey(), true),
            AccountMeta::new(owner_pda, false),
            AccountMeta::new(fee_details, false),
            AccountMeta::new(vault, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: asset_ix_data("initialize", &AssetInitializeArgs {
            new_owner: payer.pubkey(),
            fee_receiver,
            fee_lamports,
            fund_amount,
        })?,
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("asset-init signature: {sig}");
    println!("owner_pda: {owner_pda}");
    println!("fee_details: {fee_details}");
    println!("vault: {vault}");
    Ok(())
}


fn asset_bootstrap_owner(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        bail!("usage: asset-bootstrap-owner <rpc_url> <payer_keypair> <fee_receiver_pubkey> <fee_lamports>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let fee_receiver = parse_pubkey(&args[2])?;
    let fee_lamports: u64 = args[3].parse()?;
    let asset_program = asset_program_id()?;
    let (owner_pda, _) = Pubkey::find_program_address(&[ASSET_OWNER_SEED], &asset_program);
    let (fee_details, _) = Pubkey::find_program_address(&[ASSET_FEE_SEED], &asset_program);

    let owner_exists = rpc.get_account_with_commitment(&owner_pda, CommitmentConfig::processed())?.value.is_some();
    let fee_exists = rpc.get_account_with_commitment(&fee_details, CommitmentConfig::processed())?.value.is_some();

    let mut instructions = Vec::new();
    if owner_exists {
        instructions.push(Instruction {
            program_id: asset_program,
            accounts: vec![
                AccountMeta::new(payer.pubkey(), true),
                AccountMeta::new(owner_pda, false),
            ],
            data: asset_ix_data("transfer_ownership", &AssetTransferOwnershipArgs { new_owner: payer.pubkey() })?,
        });
    } else {
        instructions.push(Instruction {
            program_id: asset_program,
            accounts: vec![
                AccountMeta::new(payer.pubkey(), true),
                AccountMeta::new(owner_pda, false),
                AccountMeta::new_readonly(system_program::ID, false),
            ],
            data: asset_ix_data("init_owner", &AssetInitOwnerArgs { new_owner: payer.pubkey() })?,
        });
    }

    if fee_exists {
        instructions.push(Instruction {
            program_id: asset_program,
            accounts: vec![
                AccountMeta::new(payer.pubkey(), true),
                AccountMeta::new(fee_details, false),
                AccountMeta::new(owner_pda, false),
            ],
            data: asset_ix_data(
                "update_fee_details_handler",
                &AssetUpdateFeeDetailsArgs {
                    new_fee_receiver: Some(fee_receiver),
                    new_fee_lamports: Some(fee_lamports),
                },
            )?,
        });
    } else {
        instructions.push(Instruction {
            program_id: asset_program,
            accounts: vec![
                AccountMeta::new(payer.pubkey(), true),
                AccountMeta::new(fee_details, false),
                AccountMeta::new(owner_pda, false),
                AccountMeta::new_readonly(system_program::ID, false),
            ],
            data: asset_ix_data(
                "create_fee_details_handler",
                &AssetCreateFeeDetailsArgs {
                    fee_receiver,
                    fee_lamports,
                },
            )?,
        });
    }

    let sig = send_tx(&rpc, &payer, instructions, &[])?;
    println!("asset-bootstrap-owner signature: {sig}");
    println!("owner_pda: {owner_pda}");
    println!("fee_details: {fee_details}");
    Ok(())
}

fn tree_create(args: &[String]) -> Result<()> {
    if args.len() < 3 || args.len() > 5 {
        bail!("usage: tree-create <rpc_url> <payer_keypair> <tree_keypair_path> [max_depth] [max_buffer_size]");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let tree_path = &args[2];
    let max_depth: usize = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(DEFAULT_MAX_DEPTH);
    let max_buffer_size: usize = args.get(4).map(|s| s.parse()).transpose()?.unwrap_or(DEFAULT_MAX_BUFFER_SIZE);
    let tree = if Path::new(tree_path).exists() {
        read_keypair_file(tree_path).map_err(|e| anyhow!(e.to_string()))?
    } else {
        let kp = Keypair::new();
        write_keypair_file(&kp, tree_path).map_err(|e| anyhow!(e.to_string()))?;
        kp
    };
    let size = tree_size(max_depth, max_buffer_size)?;
    let rent = rpc.get_minimum_balance_for_rent_exemption(size)?;
    let (tree_config, _) = TreeConfig::find_pda(&tree.pubkey());
    let create_tree_account_ix = system_instruction::create_account(
        &payer.pubkey(),
        &tree.pubkey(),
        rent,
        size as u64,
        &spl_account_compression::ID,
    );
    let create_tree_config_ix = CreateTreeConfigBuilder::new()
        .tree_config(tree_config)
        .merkle_tree(tree.pubkey())
        .payer(payer.pubkey())
        .tree_creator(payer.pubkey())
        .max_depth(max_depth as u32)
        .max_buffer_size(max_buffer_size as u32)
        .instruction();
    let sig = send_tx(&rpc, &payer, vec![create_tree_account_ix, create_tree_config_ix], &[&tree])?;
    println!("tree-create signature: {sig}");
    println!("tree: {}", tree.pubkey());
    println!("tree_config: {tree_config}");
    Ok(())
}

fn asset_create_collection(args: &[String]) -> Result<()> {
    if args.len() != 7 {
        bail!("usage: asset-create-collection <rpc_url> <payer_keypair> <uri> <name> <symbol> <origin_chain> <origin_contract_address>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let uri = args[2].clone();
    let name = args[3].clone();
    let symbol = args[4].clone();
    let origin_chain = args[5].clone();
    let origin_contract_address = args[6].clone();
    let asset_program = asset_program_id()?;
    let (owner_pda, _) = Pubkey::find_program_address(&[ASSET_OWNER_SEED], &asset_program);
    let (bridge_pda, _) = Pubkey::find_program_address(&[ASSET_BRIDGE_SEED], &asset_program);
    let addr_hash = hash(origin_contract_address.to_lowercase().as_bytes());
    let (collection_mint, _) = Pubkey::find_program_address(
        &[
            ASSET_COLLECTION_LABEL,
            origin_chain.as_bytes(),
            addr_hash.as_ref(),
        ],
        &asset_program,
    );
    let (metadata_account, _) = metadata_pda(&collection_mint);
    let (master_edition, _) = master_edition_pda(&collection_mint);
    let ix = Instruction {
        program_id: asset_program,
        accounts: vec![
            AccountMeta::new_readonly(owner_pda, false),
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new(bridge_pda, false),
            AccountMeta::new(collection_mint, false),
            AccountMeta::new(metadata_account, false),
            AccountMeta::new(master_edition, false),
            AccountMeta::new_readonly(system_program::ID, false),
            AccountMeta::new_readonly(anchor_spl::token::ID, false),
            AccountMeta::new_readonly(anchor_spl::metadata::ID, false),
            AccountMeta::new_readonly(solana_sdk::sysvar::rent::ID, false),
        ],
        data: asset_ix_data("create_collection_nft2", &AssetCreateCollectionArgs {
            uri,
            name,
            symbol,
            origin_chain,
            origin_contract_address,
        })?,
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("asset-create-collection signature: {sig}");
    println!("collection_mint: {collection_mint}");
    println!("metadata_account: {metadata_account}");
    println!("master_edition: {master_edition}");
    Ok(())
}


fn asset_mint_collection_token(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        bail!("usage: asset-mint-collection-token <rpc_url> <payer_keypair> <origin_chain> <origin_contract_address>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let origin_chain = args[2].clone();
    let origin_contract_address = args[3].clone();
    let asset_program = asset_program_id()?;
    let (owner_pda, _) = Pubkey::find_program_address(&[ASSET_OWNER_SEED], &asset_program);
    let (bridge_pda, _) = Pubkey::find_program_address(&[ASSET_BRIDGE_SEED], &asset_program);
    let addr_hash = hash(origin_contract_address.to_lowercase().as_bytes());
    let (collection_mint, _) = Pubkey::find_program_address(&[ASSET_COLLECTION_LABEL, origin_chain.as_bytes(), addr_hash.as_ref()], &asset_program);
    let collection_token_account = spl_associated_token_account::get_associated_token_address(&payer.pubkey(), &collection_mint);
    let create_ata_ix = spl_associated_token_account::instruction::create_associated_token_account(
        &payer.pubkey(),
        &payer.pubkey(),
        &collection_mint,
        &anchor_spl::token::ID,
    );
    let mint_ix = Instruction {
        program_id: asset_program,
        accounts: vec![
            AccountMeta::new_readonly(owner_pda, false),
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new_readonly(bridge_pda, false),
            AccountMeta::new(collection_mint, false),
            AccountMeta::new(collection_token_account, false),
            AccountMeta::new_readonly(anchor_spl::token::ID, false),
        ],
        data: asset_ix_data("mint_collection_token", &AssetMintCollectionTokenArgs { origin_chain, origin_contract_address })?,
    };
    let mut instructions = Vec::new();
    if rpc.get_account_with_commitment(&collection_token_account, CommitmentConfig::processed())?.value.is_none() {
        instructions.push(create_ata_ix);
    }
    instructions.push(mint_ix);
    let sig = send_tx(&rpc, &payer, instructions, &[])?;
    println!("asset-mint-collection-token signature: {sig}");
    println!("collection_token_account: {collection_token_account}");
    Ok(())
}

fn asset_create_master_edition(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        bail!("usage: asset-create-master-edition <rpc_url> <payer_keypair> <origin_chain> <origin_contract_address>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let origin_chain = args[2].clone();
    let origin_contract_address = args[3].clone();
    let asset_program = asset_program_id()?;
    let (owner_pda, _) = Pubkey::find_program_address(&[ASSET_OWNER_SEED], &asset_program);
    let (bridge_pda, _) = Pubkey::find_program_address(&[ASSET_BRIDGE_SEED], &asset_program);
    let addr_hash = hash(origin_contract_address.to_lowercase().as_bytes());
    let (collection_mint, _) = Pubkey::find_program_address(&[ASSET_COLLECTION_LABEL, origin_chain.as_bytes(), addr_hash.as_ref()], &asset_program);
    let (metadata_account, _) = metadata_pda(&collection_mint);
    let (master_edition, _) = master_edition_pda(&collection_mint);
    let ix = Instruction {
        program_id: asset_program,
        accounts: vec![
            AccountMeta::new_readonly(owner_pda, false),
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new_readonly(bridge_pda, false),
            AccountMeta::new(collection_mint, false),
            AccountMeta::new(metadata_account, false),
            AccountMeta::new(master_edition, false),
            AccountMeta::new_readonly(anchor_spl::token::ID, false),
            AccountMeta::new_readonly(anchor_spl::metadata::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
            AccountMeta::new_readonly(solana_sdk::sysvar::rent::ID, false),
        ],
        data: asset_ix_data("create_collection_master_edition", &AssetMintCollectionTokenArgs { origin_chain, origin_contract_address })?,
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("asset-create-master-edition signature: {sig}");
    println!("master_edition: {master_edition}");
    Ok(())
}

fn asset_store_collection_info(args: &[String]) -> Result<()> {
    if args.len() != 9 {
        bail!("usage: asset-store-collection-info <rpc_url> <payer_keypair> <merkle_tree_pubkey> <origin_chain> <origin_contract_address> <base_uri> <base_name> <symbol> <src_chain>");
    }
    let rpc = rpc(&args[0]);
    let payer = payer(&args[1])?;
    let merkle_tree = parse_pubkey(&args[2])?;
    let origin_chain = args[3].clone();
    let origin_contract_address = args[4].clone();
    let base_uri = args[5].clone();
    let base_name = args[6].clone();
    let symbol = args[7].clone();
    let src_chain = args[8].clone();
    let addr_hash = hash(origin_contract_address.to_lowercase().as_bytes());
    let asset_program = asset_program_id()?;
    let (collection_info_account, _) = Pubkey::find_program_address(
        &[
            ASSET_COLLECTION_INFO_SEED,
            origin_chain.as_bytes(),
            addr_hash.as_ref(),
        ],
        &asset_program,
    );
    let (collection_mint, _) = Pubkey::find_program_address(
        &[
            ASSET_COLLECTION_LABEL,
            origin_chain.as_bytes(),
            addr_hash.as_ref(),
        ],
        &asset_program,
    );
    let (collection_metadata, _) = metadata_pda(&collection_mint);
    let (collection_master_edition, _) = master_edition_pda(&collection_mint);
    let ix = Instruction {
        program_id: asset_program,
        accounts: vec![
            AccountMeta::new(collection_info_account, false),
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: asset_ix_data("store_collection_info", &AssetStoreCollectionInfoArgs {
            collection_mint,
            merkle_tree,
            collection_metadata,
            collection_master_edition,
            origin_chain,
            origin_contract_address,
            base_uri,
            base_name,
            symbol,
            src_chain,
        })?,
    };
    let sig = send_tx(&rpc, &payer, vec![ix], &[])?;
    println!("asset-store-collection-info signature: {sig}");
    println!("collection_info_account: {collection_info_account}");
    println!("collection_mint: {collection_mint}");
    Ok(())
}

fn metadata_pda(mint: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[b"metadata", TOKEN_METADATA_PROGRAM_ID.as_ref(), mint.as_ref()],
        &TOKEN_METADATA_PROGRAM_ID,
    )
}

fn master_edition_pda(mint: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            b"metadata",
            TOKEN_METADATA_PROGRAM_ID.as_ref(),
            mint.as_ref(),
            b"edition",
        ],
        &TOKEN_METADATA_PROGRAM_ID,
    )
}

fn tree_size(max_depth: usize, max_buffer_size: usize) -> Result<usize> {
    let size = match (max_depth, max_buffer_size) {
        (14, 64) => CONCURRENT_MERKLE_TREE_HEADER_SIZE_V1 + std::mem::size_of::<ConcurrentMerkleTree<14, 64>>(),
        (14, 256) => CONCURRENT_MERKLE_TREE_HEADER_SIZE_V1 + std::mem::size_of::<ConcurrentMerkleTree<14, 256>>(),
        (20, 64) => CONCURRENT_MERKLE_TREE_HEADER_SIZE_V1 + std::mem::size_of::<ConcurrentMerkleTree<20, 64>>(),
        (20, 256) => CONCURRENT_MERKLE_TREE_HEADER_SIZE_V1 + std::mem::size_of::<ConcurrentMerkleTree<20, 256>>(),
        _ => bail!("unsupported depth/buffer pair: {max_depth}/{max_buffer_size}"),
    };
    Ok(size)
}

fn asset_program_id() -> Result<Pubkey> {
    parse_pubkey(ASSET_PROGRAM_ID)
}

fn asset_ix_data<T: BorshSerialize>(name: &str, args: &T) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(8 + 256);
    data.extend_from_slice(&anchor_sighash("global", name));
    data.extend(args.try_to_vec()?);
    Ok(data)
}

fn anchor_sighash(namespace: &str, name: &str) -> [u8; 8] {
    let preimage = format!("{namespace}:{name}");
    let digest = hashv(&[preimage.as_bytes()]);
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest.to_bytes()[..8]);
    out
}

#[derive(BorshSerialize)]
struct AssetInitializeArgs {
    new_owner: Pubkey,
    fee_receiver: Pubkey,
    fee_lamports: u64,
    fund_amount: u64,
}

#[derive(BorshSerialize)]
struct AssetCreateCollectionArgs {
    uri: String,
    name: String,
    symbol: String,
    origin_chain: String,
    origin_contract_address: String,
}

#[derive(BorshSerialize)]
struct AssetStoreCollectionInfoArgs {
    collection_mint: Pubkey,
    merkle_tree: Pubkey,
    collection_metadata: Pubkey,
    collection_master_edition: Pubkey,
    origin_chain: String,
    origin_contract_address: String,
    base_uri: String,
    base_name: String,
    symbol: String,
    src_chain: String,
}

#[derive(BorshSerialize)]
struct AssetInitOwnerArgs {
    new_owner: Pubkey,
}

#[derive(BorshSerialize)]
struct AssetTransferOwnershipArgs {
    new_owner: Pubkey,
}

#[derive(BorshSerialize)]
struct AssetCreateFeeDetailsArgs {
    fee_receiver: Pubkey,
    fee_lamports: u64,
}

#[derive(BorshSerialize)]
struct AssetUpdateFeeDetailsArgs {
    new_fee_receiver: Option<Pubkey>,
    new_fee_lamports: Option<u64>,
}

#[derive(BorshSerialize)]
struct AssetMintCollectionTokenArgs {
    origin_chain: String,
    origin_contract_address: String,
}
