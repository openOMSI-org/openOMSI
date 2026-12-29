use super::*;

#[test]
fn equal_labels_get_the_file_or_the_folder() {
    let details = tell_apart(&[
        ("SD202", "Vehicles/MAN_SD/SD202.bus"),
        ("sd202", "Vehicles/MAN_SD/SD202_v2.bus"),
        ("SD200", "Vehicles/SD200_a/SD200.bus"),
        ("SD200", "Vehicles/SD200_b/SD200.bus"),
        ("NL202", "Vehicles/MAN_SD/NL202.bus"),
    ]);
    assert_eq!(details, ["SD202", "SD202 v2", "SD200 a", "SD200 b", ""]);
}

#[test]
fn the_second_line_is_the_description_or_the_folder() {
    assert_eq!(
        about("\n  Standard bus of 1985\nmore", "Vehicles/SD/x.bus"),
        "Standard bus of 1985"
    );
    assert_eq!(about("", "Vehicles/MAN_SD202/SD202.bus"), "MAN SD202");
}
