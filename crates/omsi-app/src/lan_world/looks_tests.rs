//! What people look like, over the network and passed on by the host.
use super::*;
use omsi_sim::people::belongings::Carry;

/// The code of everything somebody can carry comes back as it was.
#[test]
fn looks_cross_the_wire() {
    for code in 0..=10 {
        let look = Look {
            carries: code,
            clothes: 3,
        };
        assert_eq!(wire(local(look)), look);
    }
    assert_eq!(
        local(Look {
            carries: 200,
            clothes: 0
        })
        .carry,
        Carry::None
    );
}

#[test]
fn a_relayed_person_asked_for_is_described() {
    let mut up = Upstream::default();
    let local = (1 << 29) + 7;
    up.ids.insert(3, local);
    let look = Some(Look {
        carries: 10,
        clothes: 2,
    });
    up.files.insert(3, ("Humans/a.hum".into(), look));
    let ups = HashMap::from_iter([(1, up)]);
    let ask = |id| describe(None, &ups, EntityRef { person: true, id });
    assert_eq!(
        ask(relayed_id(local)),
        Some(Desc::Person {
            id: relayed_id(local),
            file: "Humans/a.hum".into(),
            look
        })
    );
    assert_eq!(ask(RELAYED | 99), None);
    assert_eq!(ask(7), None);
}
