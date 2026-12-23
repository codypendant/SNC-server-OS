use snc_core::testdir::TestDir;
use snc_core::wal::{self, RecType};
use snc_core::{init, recover, ObjectId, Shard};

fn crc32c(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F63B78 } else { c >> 1 };
        }
    }
    !c
}

fn payload(valid: bool) -> Vec<u8> {
    let mut p = vec![0u8; 384 + 4096];
    let s = &mut p[384..];
    s[..8].copy_from_slice(b"SNCWMRK1");
    s[8..10].copy_from_slice(&2u16.to_le_bytes());
    s[16..24].copy_from_slice(&7u64.to_le_bytes());
    s[24..40].copy_from_slice(&[0xAB; 16]); // some other space
    s[40..48].copy_from_slice(&5u64.to_le_bytes());
    let crc = crc32c(s);
    s[12..16].copy_from_slice(&crc.to_le_bytes());
    if !valid { s[100] ^= 1; }
    p
}

fn run(valid: bool) -> String {
    let d = TestDir::new(if valid { "duet-k2-v" } else { "duet-k2-c" });
    init(d.path()).unwrap();
    drop(Shard::open(d.path()).unwrap());
    let (_, end, sb) = recover(d.path()).unwrap();
    let mut w = wal::Writer::open(d.path(), sb.uuid, end.next_lsn, 8 << 20).unwrap();
    // A client payload, written and acknowledged like any other.
    w.append(RecType::Create, 1, ObjectId::from_bytes(&[1u8; 16]), 1, 1, &payload(valid));
    w.flush();
    drop(w);
    match wal::scan(d.path(), &sb.uuid, |_| {}) {
        Ok(e) => format!("scan ok, next_lsn {}", e.next_lsn),
        Err(e) => format!("REFUSED: {e:?}"),
    }
}

#[test]
fn duet_payload_holding_a_slot_image() {
    eprintln!("control (one bit flipped): {}", run(false));
    eprintln!("valid slot image in payload: {}", run(true));
}
