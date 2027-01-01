//! The Account type (spec "Benchmark workloads"; C++ src/types/account.cpp), schema 1.

use crate::id::ObjectId;
use crate::types::{Apply, FollowUp, OpDesc, Pair, Reject, TypeDesc};

pub const TYPE_ID: u32 = 256;
pub const EMAIL_INDEX: u32 = 1;
pub const OP_CREATE: u32 = 1001;
pub const OP_GET: u32 = 1002;
pub const OP_DEPOSIT: u32 = 1003;
pub const OP_WITHDRAW: u32 = 1004;
pub const OP_SET_EMAIL: u32 = 1005;
pub const OP_GET_BALANCE: u32 = 1006;
pub const OP_DELETE: u32 = 1007;
pub const OP_TRANSFER: u32 = 1008;
// The follow-ups that finish a transfer between two shards (docs/TRANSFERS.md).
pub const OP_CREDIT: u32 = 1009;
pub const OP_SETTLE: u32 = 1010;
pub const OP_FORGET: u32 = 1011;
pub const OP_QUERY: u32 = 1012;
pub const OP_BOUNCED: u32 = 1013;
/// Broken on purpose, in test builds only (`--features faults`): an answer over its limit, and a panic.
#[cfg(feature = "faults")]
pub const OP_TOO_LONG: u32 = 9001;
#[cfg(feature = "faults")]
pub const OP_PANIC: u32 = 9002;

pub const APP_INSUFFICIENT_FUNDS: u16 = 1;
pub const APP_OVERFLOW: u16 = 2;
pub const APP_NOT_EMPTY: u16 = 3;
pub const APP_BUSY: u16 = 4;

pub const PAYLOAD_LEN: usize = 200;
pub const CREATE_ARGS_LEN: usize = 184;
pub const AMOUNT_ARGS_LEN: usize = 16;
pub const SET_EMAIL_ARGS_LEN: usize = 80;
pub const TRANSFER_ARGS_LEN: usize = 32;
const BALANCE_RESULT_LEN: usize = 16;
/// Transfers under way that an account can hold, and how many of them it can have sent.
pub const MAX_ENTRIES: usize = 1024;
pub const MAX_OUTBOX: usize = 64;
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

// After it: N_OUT debits whose credit is not confirmed (seq u64, amount i64, to), then N_IN credits whose sender may
// still ask (from, seq u64, ok u8, 7 bytes of padding).
const ENTRY: usize = 32;

const REFUSED: u64 = 0;
const CREDITED: u64 = 1;
const RETRY: u64 = 2;

pub static TYPE: TypeDesc = TypeDesc {
    type_id: TYPE_ID,
    schema_ver: 1,
    initial_size: PAYLOAD_LEN,
    max_size: PAYLOAD_LEN + MAX_ENTRIES * ENTRY,
    check,
    create_op: OP_CREATE,
    delete_op: Some(OP_DELETE),
    index: Some((EMAIL_INDEX, |p| &p[EMAIL..EMAIL + usize::from(p[EMAIL_LEN])])),
    resume,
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
        OpDesc {
            op_id: OP_TRANSFER,
            name: "Account.transfer",
            max_args: TRANSFER_ARGS_LEN,
            max_result: BALANCE_RESULT_LEN,
            validate: transfer_validate,
            apply: Apply::Pair(Pair { second: transfer_to, validate: transfer_with, apply: transfer_apply }),
        },
        follow_up(OP_CREDIT, "Account.xfer_credit", 16, Apply::Reply(credit)),
        follow_up(OP_SETTLE, "Account.xfer_settle", 16, Apply::Reply(settle)),
        follow_up(OP_FORGET, "Account.xfer_forget", 8, Apply::Unlogged(forget)),
        follow_up(OP_QUERY, "Account.xfer_query", 8, Apply::Reply(|source, p, args| query(source, p, args))),
        follow_up(OP_BOUNCED, "Account.xfer_bounced", 16, Apply::Reply(bounced)),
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

const fn follow_up(op_id: u32, name: &'static str, max_args: usize, apply: Apply) -> OpDesc {
    OpDesc { op_id, name, max_args, max_result: 0, validate: no_args, apply }
}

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
    p.len() >= PAYLOAD_LEN
        && p[EMAIL_LEN] as usize <= EMAIL_CAP
        && p[NAME_LEN] as usize <= NAME_CAP
        && p.len() == PAYLOAD_LEN + ENTRY * (count(p, N_OUT) + count(p, N_IN))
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
    if has_room(p, amount) { Ok(()) } else { Err(Reject::App(APP_OVERFLOW)) }
}

/// Whether the balance can take it, and every refund that may still come besides.
fn has_room(p: &[u8], amount: i64) -> bool {
    let out: i128 = sent(p).map(|at| i128::from(i64_at(p, at + 8))).sum();
    i128::from(i64_at(p, BALANCE)) + out + i128::from(amount) <= i64::MAX.into()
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
    if i64_at(p, BALANCE) == 0 && p.len() == PAYLOAD_LEN { Ok(()) } else { Err(Reject::App(APP_NOT_EMPTY)) }
}

fn count(p: &[u8], at: usize) -> usize {
    u16_at(p, at).into()
}

fn add_count(p: &mut [u8], at: usize, n: i16) {
    let now = u16_at(p, at).wrapping_add_signed(n);
    put(p, at, &now.to_le_bytes());
}

/// Where its debits under way are.
fn sent(p: &[u8]) -> impl Iterator<Item = usize> + use<> {
    (0..count(p, N_OUT)).map(|i| PAYLOAD_LEN + ENTRY * i)
}

/// Where its credits are that the sender may still ask about.
fn taken(p: &[u8]) -> impl Iterator<Item = usize> + use<> {
    let first = count(p, N_OUT);
    (first..first + count(p, N_IN)).map(|i| PAYLOAD_LEN + ENTRY * i)
}

fn id_at(p: &[u8], at: usize) -> ObjectId {
    ObjectId::from_bytes(&p[at..at + 16])
}

fn find_sent(p: &[u8], seq: u64) -> Option<usize> {
    sent(p).find(|&at| u64_at(p, at) == seq)
}

fn find_taken(p: &[u8], from: ObjectId, seq: u64) -> Option<usize> {
    taken(p).find(|&at| u64_at(p, at + 16) == seq && id_at(p, at) == from)
}

fn add(p: &mut [u8], amount: i64) {
    put(p, BALANCE, &i64_at(p, BALANCE).wrapping_add(amount).to_le_bytes());
}

fn credited(p: &mut [u8], amount: i64) {
    add(p, amount);
    put(p, OP_COUNT, &(u64_at(p, OP_COUNT) + 1).to_le_bytes());
}

// TransferArgs: to, amount i64, now_ns u64.
fn transfer_to(a: &[u8]) -> Option<ObjectId> {
    (a.len() == TRANSFER_ARGS_LEN).then(|| id_at(a, 0))
}

fn transfer_validate(p: &[u8], a: &[u8]) -> Result<(), Reject> {
    exact(a, TRANSFER_ARGS_LEN)?;
    let amount = i64_at(a, 16);
    if amount <= 0 || id_at(a, 0).is_null() {
        return Err(Reject::BadArgs);
    }
    if i64_at(p, BALANCE) < amount { Err(Reject::App(APP_INSUFFICIENT_FUNDS)) } else { Ok(()) }
}

fn transfer_with(p: &[u8], to: Option<&[u8]>, a: &[u8]) -> Result<(), Reject> {
    match to {
        Some(to) if !has_room(to, i64_at(a, 16)) => Err(Reject::App(APP_OVERFLOW)),
        Some(_) => Ok(()),
        None if count(p, N_OUT) >= MAX_OUTBOX => Err(Reject::App(APP_BUSY)),
        None if p.len() >= TYPE.max_size => Err(Reject::TooLarge),
        None => Ok(()),
    }
}

fn transfer_apply(version: u64, p: &mut Vec<u8>, to: Option<&mut [u8]>, a: &[u8], r: &mut Vec<u8>) -> Option<FollowUp> {
    let amount = i64_at(a, 16);
    let mut credit = None;
    if let Some(to) = to {
        credited(to, amount);
    } else {
        let at = PAYLOAD_LEN + ENTRY * count(p, N_OUT);
        let entry = [&version.to_le_bytes()[..], &a[16..24], &a[..16]].concat();
        p.splice(at..at, entry);
        add_count(p, N_OUT, 1);
        credit = Some(credit_of(p, at));
    }
    change_balance(p, -amount, &a[24..32], r);
    credit
}

fn credit_of(p: &[u8], at: usize) -> FollowUp {
    FollowUp { op: OP_CREDIT, fail_op: OP_BOUNCED, len: 16, args: [u64_at(p, at), u64_at(p, at + 8)] }
}

/// About a debit that is named by its number alone.
fn about(op: u32, fail_op: u32, seq: u64) -> FollowUp {
    FollowUp { op, fail_op, len: 8, args: [seq, 0] }
}

/// On the destination, once for each (source, seq). Every copy gets the same answer.
fn credit(source: ObjectId, p: &mut Vec<u8>, [seq, amount]: [u64; 2]) -> Option<FollowUp> {
    let amount = amount as i64;
    let code = if let Some(at) = find_taken(p, source, seq) {
        if p[at + 24] != 0 { CREDITED } else { REFUSED }
    } else if p.len() >= TYPE.max_size {
        RETRY
    } else {
        let ok = amount > 0 && has_room(p, amount);
        p.extend_from_slice(&source.to_bytes());
        p.extend_from_slice(&seq.to_le_bytes());
        p.extend_from_slice(&u64::from(ok).to_le_bytes());
        add_count(p, N_IN, 1);
        if ok {
            credited(p, amount);
        }
        if ok { CREDITED } else { REFUSED }
    };
    Some(FollowUp { op: OP_SETTLE, fail_op: 0, len: 16, args: [seq, code] })
}

/// The destination's answer, on the source.
fn settle(source: ObjectId, p: &mut Vec<u8>, [seq, code]: [u64; 2]) -> Option<FollowUp> {
    let entry = find_sent(p, seq);
    if entry.is_some_and(|at| id_at(p, at + 16) != source) {
        return None; // only its own destination settles a debit
    }
    if code == RETRY {
        return entry.map(|at| credit_of(p, at));
    }
    if entry.is_some_and(|at| !close(p, at, code == REFUSED)) {
        return None;
    }
    Some(about(OP_FORGET, 0, seq))
}

/// A debit is over, unless its refund does not fit. Only an account the C++ server let grow too full gets there: its
/// debit stays open, and the next start tries again.
fn close(p: &mut Vec<u8>, at: usize, refund: bool) -> bool {
    if refund {
        let amount = i64_at(p, at + 8);
        if i64_at(p, BALANCE).checked_add(amount).is_none() {
            eprintln!("snc: a refund of {amount} waits: the balance is too full; tried again at the next start");
            return false;
        }
        add(p, amount);
    }
    p.drain(at..at + ENTRY);
    add_count(p, N_OUT, -1);
    true
}

/// On the source: there is no such destination.
fn bounced(source: ObjectId, p: &mut Vec<u8>, [seq, _]: [u64; 2]) -> Option<FollowUp> {
    if let Some(at) = find_sent(p, seq).filter(|&at| id_at(p, at + 16) == source) {
        close(p, at, true);
    }
    None
}

/// On the destination: the source has durably dropped its debit and will not ask again.
fn forget(source: ObjectId, p: &mut Vec<u8>, [seq, _]: [u64; 2]) {
    if let Some(at) = find_taken(p, source, seq) {
        p.drain(at..at + ENTRY);
        add_count(p, N_IN, -1);
    }
}

/// On the source, from a destination that started again: may it forget the credit?
fn query(source: ObjectId, p: &[u8], [seq, _]: [u64; 2]) -> Option<FollowUp> {
    match find_sent(p, seq) {
        None => Some(about(OP_FORGET, 0, seq)),
        Some(at) => (id_at(p, at + 16) == source).then(|| credit_of(p, at)),
    }
}

fn resume(p: &[u8]) -> Vec<(ObjectId, FollowUp)> {
    let out = sent(p).map(|at| (id_at(p, at + 16), credit_of(p, at)));
    // A source that is deleted since asks for nothing any more.
    let ask = |at| about(OP_QUERY, OP_FORGET, u64_at(p, at + 16));
    out.chain(taken(p).map(|at| (id_at(p, at), ask(at)))).collect()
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

pub fn transfer_args(to: ObjectId, amount: i64, now_ns: u64) -> Vec<u8> {
    [&to.to_bytes()[..], &amount.to_le_bytes(), &now_ns.to_le_bytes()].concat()
}

pub fn set_email_args(now_ns: u64, email: &[u8]) -> Vec<u8> {
    let mut a = vec![0; SET_EMAIL_ARGS_LEN];
    put(&mut a, 0, &now_ns.to_le_bytes());
    a[8] = email.len() as u8;
    put(&mut a, 9, &email[..email.len().min(EMAIL_CAP)]);
    a
}

/// Transfers not settled yet, sent and received ones.
pub fn open_transfers(p: &[u8]) -> u64 {
    (count(p, N_OUT) + count(p, N_IN)) as u64
}

/// (balance, op_count) of a payload or of a deposit/withdraw/get_balance result.
pub fn balance(b: &[u8]) -> (i64, u64) {
    (i64_at(b, BALANCE), u64_at(b, OP_COUNT))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer about a debit counts only from the account that was to be paid.
    #[test]
    fn nobody_else_answers_for_the_recipient() {
        let (to, other) = (ObjectId::new(1, 2), ObjectId::new(3, 4));
        let mut p = vec![0; PAYLOAD_LEN];
        p.extend([9u64, 50].map(u64::to_le_bytes).concat());
        p.extend(to.to_bytes());
        add_count(&mut p, N_OUT, 1);
        let before = p.clone();
        for code in [CREDITED, REFUSED, RETRY] {
            assert_eq!(settle(other, &mut p, [9, code]), None);
        }
        assert_eq!(bounced(other, &mut p, [9, 0]), None);
        assert_eq!(query(other, &p, [9, 0]), None);
        assert!(p == before);
        assert_eq!(query(to, &p, [9, 0]), Some(credit_of(&p, PAYLOAD_LEN)));
        assert_eq!(bounced(to, &mut p, [9, 0]), None);
        assert_eq!((i64_at(&p, BALANCE), p.len()), (50, PAYLOAD_LEN));
    }
}
