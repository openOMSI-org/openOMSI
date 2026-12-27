use super::*;
use omsi_vehicle::hof::Terminus;

/// Two destinations of one name: the row clicked is the one set, not the first of the name.
#[test]
fn a_destination_is_picked_in_the_form() {
    let end = |(code, name): (i32, &str)| Terminus {
        code,
        texture_id: name.into(),
        ..Default::default()
    };
    let hof = Hof {
        termini: [(92, "Hafen"), (120, "Hafen"), (7, "Rathaus")]
            .map(end)
            .into(),
        ..Default::default()
    };
    let mut form = DestForm {
        list: Some(List::destinations(&hof)),
        ..Default::default()
    };
    let list = form.list.as_mut().unwrap();
    list.set_find("hafen");
    assert_eq!(list.found().len(), 2);
    list.set_find("120");
    let row = list.found()[0].0;
    take_row(&mut form, Some(&hof), row);
    assert_eq!(form.lines[0], "Hafen");
    assert_eq!(form.list, None);
    assert_eq!(form.terminus(&hof), Some(1));
    form.lines[0] = "Rathaus".into();
    assert_eq!(form.terminus(&hof), Some(2), "typed over it");
}
