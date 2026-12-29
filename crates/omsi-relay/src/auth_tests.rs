use super::*;

#[test]
fn only_the_host_that_asked_reads_the_key() {
    let (host, other) = (Pair::new().unwrap(), Pair::new().unwrap());
    let relay = Pair::new().unwrap();
    let (at, key) = (relay.public, [7; 32]);
    let sealed = relay.seal(&host.public, &key, b"id").unwrap();
    assert_eq!(other.open(&at, &sealed, b"id"), None);
    assert_eq!(host.open(&at, &sealed, b"id"), Some(key));
}

#[test]
fn a_datagram_counts_once_and_unchanged() {
    let key = || control_key(&[1; 32], &[2; 8], &[3; 32], &[4; 32]);
    let mut s = Signer::new([9; 8], key());
    let all: Vec<_> = (0..300u32)
        .map(|i| s.datagram(7, &i.to_be_bytes()))
        .collect();
    let mut c = Checker::new(key());
    let mut take = |kind, d: &[u8]| c.check(kind, &d[11..]).map(<[u8]>::to_vec);
    assert_eq!(take(7, &all[1]), Some(vec![0, 0, 0, 1]));
    assert!(take(7, &all[1]).is_none(), "again");
    assert!(take(7, &all[0]).is_some(), "late, not seen yet");
    assert!(take(6, &all[2]).is_none(), "another kind");
    let mut changed = all[2].clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(take(7, &changed).is_none());
    assert!(take(7, &all[299]).is_some());
    assert!(take(7, &all[298]).is_some() && take(7, &all[298]).is_none());
    assert!(take(7, &all[5]).is_none(), "too old to know");
    let mut later = Checker::new(control_key(&[1; 32], &[2; 8], &[3; 32], &[5; 32]));
    assert!(
        later.check(7, &all[299][11..]).is_none(),
        "taken back since"
    );
}
