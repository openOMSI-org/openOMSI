//! Who of the others the host passes on what a player sends to (`interest`).

use super::relay::{drain, heard, join, state};
use super::*;
use std::collections::HashSet;

/// A socket joins `host` by hand with a bus at `x`.
fn joins_at(s: &UdpSocket, host: &mut LanSession, nonce: u64, x: f64) -> u32 {
    let id = join(s, host, nonce).0;
    let mut p = pose(x);
    p.id = id;
    s.send_to(p.encode_info().as_bytes(), to_client(host))
        .unwrap();
    s.send_to(&state(id, x, 1), to_client(host)).unwrap();
    id
}

#[test]
fn a_player_far_away_gets_one_state_in_five() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    host.plain = true;
    let at = to_client(&host);
    let (a, b, c) = (raw(), raw(), raw());
    let ia = joins_at(&a, &mut host, 1, 0.0);
    joins_at(&b, &mut host, 2, 100.0);
    joins_at(&c, &mut host, 3, 5000.0);
    let none = Pose::default();
    std::thread::sleep(Duration::from_millis(20));
    host.tick(0.001, &none);
    drain(&b);
    drain(&c);

    for seq in 2..=21 {
        a.send_to(&state(ia, seq as f64 * 0.1, seq), at).unwrap();
    }
    std::thread::sleep(Duration::from_millis(20));
    host.tick(0.001, &none);
    let of_a = |s: &UdpSocket| -> Vec<u16> {
        heard(s)
            .iter()
            .filter_map(|d| wire::decode_state(d, PROTOCOL as u8))
            .filter(|(id, ..)| *id == ia)
            .map(|(_, seq, _)| seq)
            .collect()
    };
    assert_eq!(
        of_a(&b),
        (2..=21).collect::<Vec<u16>>(),
        "all of them nearby"
    );
    assert_eq!(of_a(&c), [5, 10, 15, 20], "five kilometres away");
}

#[test]
fn script_variables_go_to_the_players_nearby_and_to_one_who_comes_near() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    let addr = to_client(&host);
    let [mut a, mut b, mut c] =
        ["a", "b", "c"].map(|n| LanSession::join_addr(vec![addr], None, n, world("m")).unwrap());
    let mut poses = [Pose::default(), pose(0.0), pose(100.0), pose(5000.0)];
    pump(&mut [&mut host, &mut a, &mut b, &mut c], &poses, 300, |s| {
        find(s[2], 0.0).is_some() && find(s[3], 0.0).is_some()
    });
    assert!(find(&c, 0.0).is_some(), "seen from far away all the same");
    let ids: Vec<u16> = (0..600).collect();
    let values: Vec<f32> = (0..600).map(|k| k as f32 + 0.5).collect();
    // which of a's variables b and c are told in three seconds
    let mut told = |poses: &[Pose; 4]| {
        let (ia, mut of_a) = (a.my_id, [HashSet::new(), HashSet::new()]);
        for _ in 0..30 {
            a.send_vars(99, &ids, &values, &[], &[], 0.1);
            for (s, p) in [&mut host, &mut a, &mut b, &mut c].into_iter().zip(poses) {
                s.tick(0.1, p);
            }
            for (seen, s) in of_a.iter_mut().zip([&mut b, &mut c]) {
                let vars = s.take_vars().into_iter().filter(|v| v.id == ia);
                seen.extend(vars.flat_map(|v| v.floats).map(|(index, _)| index));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        of_a.map(|seen| seen.len())
    };
    assert_eq!(told(&poses), [600, 0], "nearby, and five kilometres away");
    poses[3] = pose(200.0);
    assert_eq!(told(&poses)[1], 600, "once near");
}

/// How often each of `others` is given each of the two long strings `a` sends, in `rounds`
/// tenths of a second.
fn given(
    a: &mut LanSession,
    host: &mut LanSession,
    others: &mut [&mut LanSession],
    rounds: usize,
) -> Vec<[usize; 2]> {
    let texts = ["x".repeat(3000), "y".repeat(4000)];
    let mut n = vec![[0; 2]; others.len()];
    for _ in 0..rounds {
        a.send_vars(99, &[], &[], &[0, 1], &texts, 0.1);
        a.tick(0.1, &pose(0.0));
        std::thread::sleep(Duration::from_millis(8));
        host.tick(0.1, &Pose::default());
        host.take_vars();
        std::thread::sleep(Duration::from_millis(8));
        for (k, s) in others.iter_mut().enumerate() {
            s.tick(0.1, &pose(10.0 * (k + 1) as f64));
            for v in s.take_vars().into_iter().filter(|v| v.id == a.my_id) {
                for (index, text) in v.strings {
                    assert_eq!(text, texts[index as usize]);
                    n[k][index as usize] += 1;
                }
            }
        }
    }
    n
}

#[test]
fn a_long_string_goes_to_who_lacks_it_and_its_owner_on_to_its_next() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    let addr = to_client(&host);
    let [mut a, mut b] =
        ["a", "b"].map(|n| LanSession::join_addr(vec![addr], None, n, world("m")).unwrap());
    let poses = [Pose::default(), pose(0.0), pose(10.0), pose(20.0)];
    pump(&mut [&mut host, &mut a, &mut b], &poses, 300, |s| {
        find(s[2], 0.0).is_some() && find(s[1], 10.0).is_some()
    });
    let first = given(&mut a, &mut host, &mut [&mut b], 40);
    assert!(first[0][0] >= 1 && first[0][1] >= 1, "{first:?}");
    // its owner sends both on and on: not to who holds them
    assert_eq!(given(&mut a, &mut host, &mut [&mut b], 40), [[0, 0]]);

    let mut c = LanSession::join_addr(vec![addr], None, "c", world("m")).unwrap();
    pump(&mut [&mut host, &mut a, &mut b, &mut c], &poses, 300, |s| {
        find(s[3], 0.0).is_some() && find(s[1], 20.0).is_some()
    });
    let then = given(&mut a, &mut host, &mut [&mut b, &mut c], 60);
    assert_eq!(then[0], [0, 0], "who holds them");
    assert!(then[1][0] >= 1 && then[1][1] >= 1, "the newcomer: {then:?}");
}
