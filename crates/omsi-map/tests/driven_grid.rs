use omsi_map::{DrivenMap, GlobalCfg, configure_grid_aside, grid_changes, grid_is_of};

#[test]
fn a_map_looked_at_leaves_the_driven_maps_grid_alone() {
    let spandau = GlobalCfg {
        world_coordinates: true,
        ..Default::default()
    };
    let grundorf = GlobalCfg::default();
    let driven = DrivenMap::open(&spandau);
    let at_start = grid_changes();
    assert!(!configure_grid_aside(&grundorf));
    assert!(grid_is_of(&spandau) && !grid_is_of(&grundorf));
    assert_eq!(grid_changes(), at_start);
    drop(driven);
    assert!(configure_grid_aside(&grundorf));
    assert!(grid_is_of(&grundorf));
    configure_grid_aside(&spandau);
    assert!(grid_is_of(&spandau));
    assert_eq!(grid_changes(), at_start + 2, "away and back is seen");
}
