use anchor_lang::{prelude::Pubkey, AccountDeserialize, InstructionData, ToAccountMetas};
use borsh::BorshSerialize;
use ccip_basic_receiver::{
    accounts as receiver_accounts,
    constants::{ALLOWED_OFFRAMP, EXTERNAL_EXECUTION_CONFIG_SEED, MESSAGE_RECEIPT_SEED, MESSAGES_STORAGE_SEED, RECEIVER_AUTH_SEED, ROUTE_CONFIG_SEED, STATE_SEED},
    instruction as receiver_ix,
    state::{Any2SVMMessage, ExecutionStatus, MessageReceipt},
    wire::{CcipOpV1, HeaderV1, MsgV1},
};
use solana_program::{
    account_info::AccountInfo,
    entrypoint::ProgramResult,
    hash::hashv,
    instruction::{AccountMeta, Instruction},
    program::invoke_signed,
    program_error::ProgramError,
};
use solana_program_test::{processor, ProgramTest, ProgramTestContext};
use solana_sdk::{
    account::Account,
    signature::{Keypair, Signer},
    system_program,
    transaction::Transaction,
};
use std::sync::{Mutex, MutexGuard, OnceLock};

fn test_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    match LOCK.get_or_init(|| Mutex::new(())).lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn process_receiver<'a, 'b, 'c, 'd>(program_id: &'a Pubkey, accounts: &'b [AccountInfo<'c>], data: &'d [u8]) -> ProgramResult {
    let accounts: &'c [AccountInfo<'c>] = unsafe { std::mem::transmute(accounts) };
    ccip_basic_receiver::entry(program_id, accounts, data)
}

fn discriminator(name: &str) -> [u8; 8] {
    let digest = hashv(&[format!("global:{name}").as_bytes()]).to_bytes();
    digest[..8].try_into().unwrap()
}

fn mock_asset_process(_program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    if data.len() < 8 {
        return Err(ProgramError::InvalidInstructionData);
    }

    let ix_disc: [u8; 8] = data[..8].try_into().unwrap();
    if ix_disc == discriminator("create_message_new") {
        if accounts.len() < 4 {
            return Err(ProgramError::NotEnoughAccountKeys);
        }
        return Ok(());
    }

    if ix_disc == discriminator("mint_compressed_nft") {
        if accounts.len() < 15 {
            return Err(ProgramError::NotEnoughAccountKeys);
        }
        if !accounts[0].is_signer || !accounts[2].is_signer {
            return Err(ProgramError::MissingRequiredSignature);
        }
        return Ok(());
    }

    if ix_disc == discriminator("pull_from_bridge") {
        if accounts.len() < 10 {
            return Err(ProgramError::NotEnoughAccountKeys);
        }
        if !accounts[0].is_signer {
            return Err(ProgramError::MissingRequiredSignature);
        }
        return Ok(());
    }

    Err(ProgramError::InvalidInstructionData)
}

fn mock_offramp_process(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let receiver_id = ccip_basic_receiver::id();
    let (receiver_accounts, receiver_program_account) = accounts.split_at(accounts.len() - 1);
    let (_, bump) = Pubkey::find_program_address(
        &[EXTERNAL_EXECUTION_CONFIG_SEED, receiver_id.as_ref()],
        program_id,
    );

    let ix = Instruction {
        program_id: receiver_id,
        accounts: receiver_accounts
            .iter()
            .enumerate()
            .map(|(i, ai)| AccountMeta {
                pubkey: *ai.key,
                is_signer: if i == 0 { true } else { ai.is_signer },
                is_writable: ai.is_writable,
            })
            .collect(),
        data: data.to_vec(),
    };

    let mut infos: Vec<AccountInfo> = vec![receiver_program_account[0].clone()];
    infos.extend(receiver_accounts.iter().cloned());

    invoke_signed(
        &ix,
        &infos,
        &[&[EXTERNAL_EXECUTION_CONFIG_SEED, receiver_id.as_ref(), &[bump]]],
    )
}

struct TestEnv {
    ctx: ProgramTestContext,
    receiver_state: Pubkey,
    messages_storage: Pubkey,
    caller_state: Pubkey,
    route_config: Pubkey,
    authority_pda: Pubkey,
    allowed_offramp: Pubkey,
    destination_owner: Pubkey,
    mock_offramp_id: Pubkey,
    mock_asset_id: Pubkey,
    sender: Vec<u8>,
    source_chain_selector: u64,
    mint_remaining: Vec<Pubkey>,
    prove_remaining: Vec<Pubkey>,
}

fn blank_account(owner: Pubkey) -> Account {
    Account {
        lamports: 10_000_000,
        data: vec![],
        owner,
        executable: false,
        rent_epoch: 0,
    }
}

fn build_program_test(
    mock_offramp_id: Pubkey,
    mock_asset_id: Pubkey,
    router_id: Pubkey,
    authority_pda: Pubkey,
    allowed_offramp: Pubkey,
    destination_owner: Pubkey,
    extra_accounts: &[Pubkey],
) -> ProgramTest {
    let mut pt = ProgramTest::new(
        "ccip_basic_receiver",
        ccip_basic_receiver::id(),
        processor!(process_receiver),
    );
    pt.add_program("mock_offramp", mock_offramp_id, processor!(mock_offramp_process));
    pt.add_program("mock_asset", mock_asset_id, processor!(mock_asset_process));
    pt.add_account(authority_pda, blank_account(mock_offramp_id));
    pt.add_account(allowed_offramp, blank_account(router_id));
    pt.add_account(destination_owner, blank_account(system_program::id()));
    for key in extra_accounts {
        pt.add_account(*key, blank_account(system_program::id()));
    }
    pt
}

async fn send_tx(ctx: &mut ProgramTestContext, instructions: Vec<Instruction>, signers: &[&Keypair]) {
    let recent = ctx.banks_client.get_latest_blockhash().await.unwrap();
    let mut all_signers = vec![&ctx.payer];
    all_signers.extend_from_slice(signers);
    let tx = Transaction::new_signed_with_payer(
        &instructions,
        Some(&ctx.payer.pubkey()),
        &all_signers,
        recent,
    );
    ctx.banks_client.process_transaction(tx).await.unwrap();
}

async fn setup_env() -> TestEnv {
    let mock_offramp_id = Pubkey::new_unique();
    let mock_asset_id = Pubkey::new_unique();
    let router_id = Pubkey::new_unique();
    let destination_owner = Pubkey::new_unique();
    let source_chain_selector = 77u64;
    let sender = b"evm-bridge-src".to_vec();

    let receiver_id = ccip_basic_receiver::id();
    let (receiver_state, _) = Pubkey::find_program_address(&[STATE_SEED], &receiver_id);
    let (messages_storage, _) = Pubkey::find_program_address(&[MESSAGES_STORAGE_SEED], &receiver_id);
    let (caller_state, _) = Pubkey::find_program_address(&[RECEIVER_AUTH_SEED], &receiver_id);
    let (route_config, _) = Pubkey::find_program_address(
        &[ROUTE_CONFIG_SEED, &source_chain_selector.to_le_bytes(), sender.as_slice()],
        &receiver_id,
    );
    let (authority_pda, _) = Pubkey::find_program_address(
        &[EXTERNAL_EXECUTION_CONFIG_SEED, receiver_id.as_ref()],
        &mock_offramp_id,
    );
    let (allowed_offramp, _) = Pubkey::find_program_address(
        &[ALLOWED_OFFRAMP, &source_chain_selector.to_le_bytes(), mock_offramp_id.as_ref()],
        &router_id,
    );

    let mint_remaining: Vec<Pubkey> = (0..14).map(|_| Pubkey::new_unique()).collect();
    let prove_remaining: Vec<Pubkey> = (0..8).map(|_| Pubkey::new_unique()).collect();
    let mut extra = mint_remaining.clone();
    extra.extend(prove_remaining.iter().copied());

    let mut ctx = build_program_test(
        mock_offramp_id,
        mock_asset_id,
        router_id,
        authority_pda,
        allowed_offramp,
        destination_owner,
        &extra,
    )
    .start_with_context()
    .await;

    let payer_pubkey = ctx.payer.pubkey();
    let init_ix = Instruction {
        program_id: receiver_id,
        accounts: receiver_accounts::Initialize {
            payer: payer_pubkey,
            state: receiver_state,
            system_program: system_program::id(),
        }
        .to_account_metas(None),
        data: receiver_ix::Initialize {
            router: router_id,
            asset_program: mock_asset_id,
        }
        .data(),
    };
    send_tx(&mut ctx, vec![init_ix], &[]).await;

    let init_resources_ix = Instruction {
        program_id: receiver_id,
        accounts: receiver_accounts::InitializeResources {
            payer: payer_pubkey,
            state: receiver_state,
            messages_storage,
            token_admin: Pubkey::find_program_address(&[ccip_basic_receiver::constants::TOKEN_ADMIN_SEED], &receiver_id).0,
            caller_state,
            system_program: system_program::id(),
        }
        .to_account_metas(None),
        data: receiver_ix::InitializeResources {}.data(),
    };
    send_tx(&mut ctx, vec![init_resources_ix], &[]).await;

    let set_route_ix = Instruction {
        program_id: receiver_id,
        accounts: receiver_accounts::SetRoute {
            state: receiver_state,
            authority: payer_pubkey,
            route_config,
            system_program: system_program::id(),
        }
        .to_account_metas(None),
        data: receiver_ix::SetRoute {
            source_chain_selector,
            sender: sender.clone(),
            enabled: true,
        }
        .data(),
    };
    send_tx(&mut ctx, vec![set_route_ix], &[]).await;

    TestEnv {
        ctx,
        receiver_state,
        messages_storage,
        caller_state,
        route_config,
        authority_pda,
        allowed_offramp,
        destination_owner,
        mock_offramp_id,
        mock_asset_id,
        sender,
        source_chain_selector,
        mint_remaining,
        prove_remaining,
    }
}

fn mint_message(sender: Vec<u8>, message_id: [u8; 32]) -> Any2SVMMessage {
    let payload = MsgV1 {
        header: HeaderV1 {
            version: 1,
            nft_id: 1,
            collection: "0xcollection".into(),
            src_addr: "0xbridge".into(),
            src_chain_selector: "16015286601757825753".into(),
        },
        op: CcipOpV1::Mint {
            uri: "ipfs://nft/1".into(),
            name: "Bridge NFT".into(),
            symbol: "BNFT".into(),
        },
    };
    Any2SVMMessage {
        message_id,
        source_chain_selector: 77,
        sender,
        data: payload.try_to_vec().unwrap(),
        token_amounts: vec![],
    }
}

fn prove_message(sender: Vec<u8>, message_id: [u8; 32]) -> Any2SVMMessage {
    let payload = MsgV1 {
        header: HeaderV1 {
            version: 1,
            nft_id: 2,
            collection: "0xcollection".into(),
            src_addr: "0xbridge".into(),
            src_chain_selector: "16015286601757825753".into(),
        },
        op: CcipOpV1::Prove {
            root: [1; 32],
            data_hash: [2; 32],
            creator_hash: [3; 32],
            nonce: 7,
            index: 9,
        },
    };
    Any2SVMMessage {
        message_id,
        source_chain_selector: 77,
        sender,
        data: payload.try_to_vec().unwrap(),
        token_amounts: vec![],
    }
}

async fn invoke_via_offramp(
    ctx: &mut ProgramTestContext,
    mock_offramp_id: Pubkey,
    authority_pda: Pubkey,
    allowed_offramp: Pubkey,
    receiver_state: Pubkey,
    route_config: Pubkey,
    messages_storage: Pubkey,
    caller_state: Pubkey,
    mock_asset_id: Pubkey,
    destination_owner: Pubkey,
    message: Any2SVMMessage,
    remaining: &[Pubkey],
) -> Result<(), solana_program_test::BanksClientError> {
    let receipt = Pubkey::find_program_address(&[MESSAGE_RECEIPT_SEED, &message.message_id], &ccip_basic_receiver::id()).0;
    let mut accounts = vec![
        AccountMeta::new_readonly(authority_pda, false),
        AccountMeta::new_readonly(mock_offramp_id, false),
        AccountMeta::new_readonly(allowed_offramp, false),
        AccountMeta::new(receiver_state, false),
        AccountMeta::new_readonly(route_config, false),
        AccountMeta::new(messages_storage, false),
        AccountMeta::new(receipt, false),
        AccountMeta::new_readonly(caller_state, false),
        AccountMeta::new_readonly(mock_asset_id, false),
        AccountMeta::new(destination_owner, false),
        AccountMeta::new(ctx.payer.pubkey(), true),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(ccip_basic_receiver::id(), false),
    ];
    accounts.extend(remaining.iter().map(|key| AccountMeta::new(*key, false)));

    let ix = Instruction {
        program_id: mock_offramp_id,
        accounts,
        data: receiver_ix::CcipReceive { message }.data(),
    };
    let recent = ctx.banks_client.get_latest_blockhash().await.unwrap();
    let tx = Transaction::new_signed_with_payer(&[ix], Some(&ctx.payer.pubkey()), &[&ctx.payer], recent);
    ctx.banks_client.process_transaction(tx).await
}

#[tokio::test]
async fn mint_path_executes_and_records_receipt() {
    let _guard = test_lock();
    let mut env = setup_env().await;
    let message_id = [11u8; 32];
    let message = mint_message(env.sender.clone(), message_id);

    invoke_via_offramp(
        &mut env.ctx,
        env.mock_offramp_id,
        env.authority_pda,
        env.allowed_offramp,
        env.receiver_state,
        env.route_config,
        env.messages_storage,
        env.caller_state,
        env.mock_asset_id,
        env.destination_owner,
        message,
        &env.mint_remaining,
    )
    .await
    .unwrap();

    let receipt_pda = Pubkey::find_program_address(&[MESSAGE_RECEIPT_SEED, &message_id], &ccip_basic_receiver::id()).0;
    let account = env.ctx.banks_client.get_account(receipt_pda).await.unwrap().unwrap();
    let mut data = account.data.as_slice();
    let receipt = MessageReceipt::try_deserialize(&mut data).unwrap();
    assert_eq!(receipt.source_chain_selector, env.source_chain_selector);
    assert_eq!(receipt.status, ExecutionStatus::Executed);
    assert_eq!(receipt.sender, env.sender);
}

#[tokio::test]
async fn prove_path_executes_and_records_receipt() {
    let _guard = test_lock();
    let mut env = setup_env().await;
    let message_id = [22u8; 32];
    let message = prove_message(env.sender.clone(), message_id);

    invoke_via_offramp(
        &mut env.ctx,
        env.mock_offramp_id,
        env.authority_pda,
        env.allowed_offramp,
        env.receiver_state,
        env.route_config,
        env.messages_storage,
        env.caller_state,
        env.mock_asset_id,
        env.destination_owner,
        message,
        &env.prove_remaining,
    )
    .await
    .unwrap();

    let receipt_pda = Pubkey::find_program_address(&[MESSAGE_RECEIPT_SEED, &message_id], &ccip_basic_receiver::id()).0;
    let account = env.ctx.banks_client.get_account(receipt_pda).await.unwrap().unwrap();
    let mut data = account.data.as_slice();
    let receipt = MessageReceipt::try_deserialize(&mut data).unwrap();
    assert_eq!(receipt.status, ExecutionStatus::Executed);
}

#[tokio::test]
async fn replayed_message_is_rejected() {
    let _guard = test_lock();
    let mut env = setup_env().await;
    let message_id = [33u8; 32];
    let message = prove_message(env.sender.clone(), message_id);

    invoke_via_offramp(
        &mut env.ctx,
        env.mock_offramp_id,
        env.authority_pda,
        env.allowed_offramp,
        env.receiver_state,
        env.route_config,
        env.messages_storage,
        env.caller_state,
        env.mock_asset_id,
        env.destination_owner,
        message.clone(),
        &env.prove_remaining,
    )
    .await
    .unwrap();

    let receipt_pda =
        Pubkey::find_program_address(&[MESSAGE_RECEIPT_SEED, &message_id], &ccip_basic_receiver::id()).0;
    let receipt = env.ctx.banks_client.get_account(receipt_pda).await.unwrap();
    assert!(receipt.is_some());

    let err = invoke_via_offramp(
        &mut env.ctx,
        env.mock_offramp_id,
        env.authority_pda,
        env.allowed_offramp,
        env.receiver_state,
        env.route_config,
        env.messages_storage,
        env.caller_state,
        env.mock_asset_id,
        env.destination_owner,
        message,
        &env.prove_remaining,
    )
    .await;
    assert!(err.is_err());
}

#[tokio::test]
async fn route_mismatch_is_rejected() {
    let _guard = test_lock();
    let mut env = setup_env().await;
    let message = mint_message(b"wrong-sender".to_vec(), [44u8; 32]);

    let err = invoke_via_offramp(
        &mut env.ctx,
        env.mock_offramp_id,
        env.authority_pda,
        env.allowed_offramp,
        env.receiver_state,
        env.route_config,
        env.messages_storage,
        env.caller_state,
        env.mock_asset_id,
        env.destination_owner,
        message,
        &env.mint_remaining,
    )
    .await;
    assert!(err.is_err());
}
