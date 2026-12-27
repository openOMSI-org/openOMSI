//! `--pack-map` never copies the files of an encrypted publisher pack out of it.

#[path = "../src/test_packs.rs"]
mod test_packs;

#[test]
fn a_map_is_packed_without_the_files_of_an_encrypted_pack() {
    let root = std::env::temp_dir().join(format!("omsi-pack-map-packs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (content, out) = (root.join("content"), root.join("server"));
    let map = content.join("maps/Town");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(map.join("global.cfg"), "[name]\nTown\n").unwrap();
    std::fs::write(
        map.join("ailists.cfg"),
        "[aigroup_2]\nBuses\nVehicles\\Packed\\bus.bus\n[end]\n",
    )
    .unwrap();
    let rel = "Vehicles/Packed/bus.bus";
    let pack = test_packs::vehicle_pack(&content, rel, true);
    omsi_cfg::add_content_root(content.clone());
    let mounts = omsi_cfg::publisher::mount_vehicle_packs_with(
        &content,
        std::slice::from_ref(&content),
        &pack.keys,
    );
    assert_eq!(mounts.len(), 1);

    let packed = omsi_lan::map_pack::pack("Town", &out).unwrap();
    assert_eq!(packed.protected, [rel.to_string()]);
    assert!(out.join("maps/Town/global.cfg").is_file());
    assert!(!out.join(rel).exists(), "the pack's bus was copied out");
    std::fs::remove_dir_all(root).unwrap();
}
