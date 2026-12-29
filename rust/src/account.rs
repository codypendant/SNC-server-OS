//! The Account type (spec "Benchmark workloads"; C++ src/types/account.cpp), schema 1,
//! without transfers: those need cross-shard follow-ups, a later slice.

use crate::types::{Apply, OpDesc, Reject, TypeDesc};

pub const TYPE_ID: u32 = 256;
pub const EMAIL_INDEX: u32 = 1;
pub const OP_CREATE: u32 = 1001;
pub const OP_GET: u32 = 1002;
pub const OP_DEPOSIT: u32 = 1003;
pub const OP_WITHDRAW: u32 = 1004;
pub const OP_SET_EMAIL: u32 = 1005;
pub const OP_GET_BALANCE: u32 = 1006;
pub const OP_DELETE: u32 = 1007;
/// Broken on purpose, in test builds only (`--features faults`): an answer over its limit, and a panic.
#[cfg(feature = "faults")]
pub const OP_TOO_LONG: u32 = 9001;
#[cfg(feature = "faults")]
pub const OP_PANIC: u32 = 9002;

pub const APP_INSUFFICIENT_FUNDS: u16 = 1;
pub const APP_OVERFLOW: u16 = 2;
pub const APP_NOT_EMPTY: u16 = 3;

pub const PAYLOAD_LEN: usize = 200;
pub const CREATE_ARGS_LEN: usize = 184;
pub const AMOUNT_ARGS_LEN: usize = 16;
pub const SET_EMAIL_ARGS_LEN: usize = 80;
const BALANCE_RESULT_LEN: usize = 16;
/// Transfers under way that an account can hold (they are not built yet).
const MAX_ENTRIES: usize = 1024;
const EMAIL_CAP: usize = 64;
const NAME_CAP: usize = 96;

// Payload byte offsets (AccountV1).
const BALANCE: usize = 0;
const OP_COUNT: usize = 8;
const CREATED: usize = 16;
const UPDATED: usize = 24;
const EMAIL_LEN: usize = 32;
const NAME_LEN: usize = 33;
const N_OUT: usize = 36;
const N_IN: usize = 38;
const EMAIL: usize = 40;
const NAME: usize = 104;

pub static TYPE: TypeDesc = TypeDesc {
    type_id: TYPE_ID,
    schema_ver: 1,
    initial_size: PAYLOAD_LEN,
    max_size: PAYLOAD_LEN + MAX_ENTRIES * 32,
    check,
    create_op: OP_CREATE,
    delete_op: Some(OP_DELETE),
    index: Some((EMAIL_INDEX, |p| &p[EMAIL..EMAIL + usize::from(p[EMAIL_LEN])])),
    ops: &[
        OpDesc {
            op_id: OP_CREATE,
            name: "Account.create",
            max_args: CREATE_ARGS_LEN,
            max_result: 0,
            validate: create_validate,
            apply: Apply::Create(create_apply),
        },
        OpDesc {
            op_id: OP_GET,
            name: "Account.get",
            max_args: 0,
            max_result: PAYLOAD_LEN,
            validate: no_args,
            apply: Apply::Read(get_apply),
        },
        OpDesc {
            op_id: OP_DEPOSIT,
            name: "Account.deposit",
            max_args: AMOUNT_ARGS_LEN,
            max_result: BALANCE_RESULT_LEN,
            validate: deposit_validate,
            apply: Apply::Mutate(deposit_apply),
        },
        OpDesc {
            op_id: OP_WITHDRAW,
            name: "Account.withdraw",
            max_args: AMOUNT_ARGS_LEN,
            max_result: BALANCE_RESULT_LEN,
            validate: withdraw_validate,
            apply: Apply::Mutate(withdraw_apply),
        },
        OpDesc {
            op_id: OP_SET_EMAIL,
            name: "Account.set_email",
            max_args: SET_EMAIL_ARGS_LEN,
            max_result: 0,
            validate: set_email_validate,
            apply: Apply::Mutate(set_email_apply),
        },
        OpDesc {
            op_id: OP_GET_BALANCE,
            name: "Account.get_balance",
            max_args: 0,
            max_result: BALANCE_RESULT_LEN,
            validate: no_args,
            apply: Apply::Read(get_balance_apply),
        },
        OpDesc {
            op_id: OP_DELETE,
            name: "Account.delete",
            max_args: 0,
            max_result: 0,
            validate: delete_validate,
            apply: Apply::Delete,
        },
        #[cfg(feature = "faults")]
        OpDesc {
            op_id: OP_TOO_LONG,
            name: "Account.too_long",
            max_args: 0,
            max_result: BALANCE_RESULT_LEN - 1,
            validate: no_args,
            apply: Apply::Read(get_balance_apply),
        },
        #[cfg(feature = "faults")]
        OpDesc {
            op_id: OP_PANIC,
            name: "Account.panic",
            max_args: 0,
            max_result: 0,
            validate: no_args,
            apply: Apply::Read(|_, _, _| panic!("asked to")),
        },
    ],
};

fn i64_at(b: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

fn check(p: &[u8]) -> bool {
    // Transfer entries (n_out, n_in) are not supported by this slice, so a payload must be exactly AccountV1.
    p.len() == PAYLOAD_LEN
        && p[EMAIL_LEN] as usize <= EMAIL_CAP
        && p[NAME_LEN] as usize <= NAME_CAP
        && u16_at(p, N_OUT) == 0
        && u16_at(p, N_IN) == 0
}

fn exact(args: &[u8], len: usize) -> Result<(), Reject> {
    if args.len() == len { Ok(()) } else { Err(Reject::BadArgs) }
}

fn no_args(_: &[u8], args: &[u8]) -> Result<(), Reject> {
    exact(args, 0)
}

// CreateArgs: balance i64, created_ns u64, email_len u8, name_len u8, pad[6], email[64], name[96].
fn create_validate(_: &[u8], a: &[u8]) -> Result<(), Reject> {
    exact(a, CREATE_ARGS_LEN)?;
    if a[16] as usize > EMAIL_CAP || a[17] as usize > NAME_CAP {
        return Err(Reject::BadArgs);
    }
    if i64_at(a, 0) < 0 {
        return Err(Reject::App(APP_OVERFLOW));
    }
    Ok(())
}

fn create_apply(p: &mut [u8], a: &[u8]) {
    let (email_len, name_len) = (a[16] as usize, a[17] as usize);
    put(p, BALANCE, &a[0..8]);
    put(p, CREATED, &a[8..16]);
    put(p, UPDATED, &a[8..16]);
    p[EMAIL_LEN] = a[16];
    p[NAME_LEN] = a[17];
    put(p, EMAIL, &a[24..24 + email_len]);
    put(p, NAME, &a[88..88 + name_len]);
}

fn get_apply(p: &[u8], _: &[u8], r: &mut Vec<u8>) {
    r.extend_from_slice(&p[..PAYLOAD_LEN]);
}

fn get_balance_apply(p: &[u8], _: &[u8], r: &mut Vec<u8>) {
    r.extend_from_slice(&p[BALANCE..BALANCE + 16]);
}

// AmountArgs: amount i64, now_ns u64.
fn deposit_validate(p: &[u8], a: &[u8]) -> Result<(), Reject> {
    exact(a, AMOUNT_ARGS_LEN)?;
    let amount = i64_at(a, 0);
    if amount <= 0 {
        return Err(Reject::BadArgs);
    }
    if i64_at(p, BALANCE).checked_add(amount).is_none() {
        return Err(Reject::App(APP_OVERFLOW));
    }
    Ok(())
}

fn withdraw_validate(p: &[u8], a: &[u8]) -> Result<(), Reject> {
    exact(a, AMOUNT_ARGS_LEN)?;
    let amount = i64_at(a, 0);
    if amount <= 0 {
        return Err(Reject::BadArgs);
    }
    if i64_at(p, BALANCE) < amount {
        return Err(Reject::App(APP_INSUFFICIENT_FUNDS));
    }
    Ok(())
}

fn change_balance(p: &mut [u8], delta: i64, now: &[u8], r: &mut Vec<u8>) {
    put(p, BALANCE, &(i64_at(p, BALANCE) + delta).to_le_bytes());
    put(p, OP_COUNT, &(u64_at(p, OP_COUNT) + 1).to_le_bytes());
    put(p, UPDATED, now);
    r.extend_from_slice(&p[BALANCE..BALANCE + 16]);
}

fn deposit_apply(p: &mut [u8], a: &[u8], r: &mut Vec<u8>) {
    change_balance(p, i64_at(a, 0), &a[8..16], r);
}

fn withdraw_apply(p: &mut [u8], a: &[u8], r: &mut Vec<u8>) {
    change_balance(p, -i64_at(a, 0), &a[8..16], r);
}

// SetEmailArgs: now_ns u64, email_len u8, email[64], 7 bytes of struct padding.
fn set_email_validate(_: &[u8], a: &[u8]) -> Result<(), Reject> {
    exact(a, SET_EMAIL_ARGS_LEN)?;
    if a[8] as usize > EMAIL_CAP { Err(Reject::BadArgs) } else { Ok(()) }
}

fn set_email_apply(p: &mut [u8], a: &[u8], _: &mut Vec<u8>) {
    let n = a[8] as usize;
    p[EMAIL..EMAIL + EMAIL_CAP].fill(0);
    put(p, EMAIL, &a[9..9 + n]);
    p[EMAIL_LEN] = a[8];
    let count = u64_at(p, OP_COUNT) + 1;
    put(p, OP_COUNT, &count.to_le_bytes());
    put(p, UPDATED, &a[0..8]);
}

fn delete_validate(p: &[u8], _: &[u8]) -> Result<(), Reject> {
    if i64_at(p, BALANCE) == 0 { Ok(()) } else { Err(Reject::App(APP_NOT_EMPTY)) }
}

pub fn create_args(balance: i64, created_ns: u64, email: &[u8], name: &[u8]) -> Vec<u8> {
    let mut a = vec![0; CREATE_ARGS_LEN];
    put(&mut a, 0, &balance.to_le_bytes());
    put(&mut a, 8, &created_ns.to_le_bytes());
    a[16] = email.len() as u8;
    a[17] = name.len() as u8;
    put(&mut a, 24, &email[..email.len().min(EMAIL_CAP)]);
    put(&mut a, 88, &name[..name.len().min(NAME_CAP)]);
    a
}

pub fn amount_args(amount: i64, now_ns: u64) -> Vec<u8> {
    [amount.to_le_bytes(), now_ns.to_le_bytes()].concat()
}

pub fn set_email_args(now_ns: u64, email: &[u8]) -> Vec<u8> {
    let mut a = vec![0; SET_EMAIL_ARGS_LEN];
    put(&mut a, 0, &now_ns.to_le_bytes());
    a[8] = email.len() as u8;
    put(&mut a, 9, &email[..email.len().min(EMAIL_CAP)]);
    a
}

/// (balance, op_count) of a payload or of a deposit/withdraw/get_balance result.
pub fn balance(b: &[u8]) -> (i64, u64) {
    (i64_at(b, BALANCE), u64_at(b, OP_COUNT))
}
