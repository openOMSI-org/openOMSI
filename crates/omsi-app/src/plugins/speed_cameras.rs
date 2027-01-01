use omsi_net::Role;
use omsi_plugin::io::{SpeedCameraInfo, SpeedCameraSpec, SpeedCameraTrigger};
use omsi_sim::ai_traffic::{
    TrafficSim,
    speed_cameras::{CameraKind, CameraSpec, CameraTrigger},
};

pub(super) fn parts(app: &mut crate::App) -> (Option<Role>, Option<&mut TrafficSim>) {
    (
        app.net.lan.as_ref().map(|lan| lan.role),
        app.session.traffic.as_mut().map(|t| &mut t.sim),
    )
}

pub(super) fn add(
    role: Option<Role>,
    sim: Option<&mut TrafficSim>,
    owner: u64,
    spec: &SpeedCameraSpec,
) -> Result<u64, String> {
    if matches!(role, Some(Role::Client)) {
        return Err("only the host may place speed cameras".into());
    }
    let Some(sim) = sim else {
        return Err("no traffic simulation".into());
    };
    let kind = CameraKind::parse(&spec.kind).ok_or("unknown camera kind")?;
    sim.add_speed_camera(
        owner,
        CameraSpec {
            kind,
            label: spec.label.clone(),
            pos: glam::DVec3::from_array(spec.pos),
            heading_deg: spec.heading_deg,
            radius: spec.radius,
            speed_limit_kmh: spec.speed_limit_kmh,
            tolerance_kmh: spec.tolerance_kmh,
            bidirectional: spec.bidirectional,
            flash_color: spec.flash_color,
            flash_pos: glam::DVec3::from_array(spec.flash_pos),
        },
    )
}

pub(super) fn remove(
    role: Option<Role>,
    sim: Option<&mut TrafficSim>,
    owner: u64,
    id: u64,
) -> bool {
    if matches!(role, Some(Role::Client)) {
        return false;
    }
    sim.is_some_and(|s| s.speed_cameras.remove_camera(owner, id))
}

pub(super) fn list(sim: Option<&TrafficSim>) -> Vec<SpeedCameraInfo> {
    let Some(sim) = sim else {
        return Vec::new();
    };
    sim.speed_cameras
        .list()
        .into_iter()
        .map(|c| SpeedCameraInfo {
            id: c.id,
            kind: c.kind.to_string(),
            label: c.label,
            pos: c.pos.to_array(),
            flash_pos: c.flash_pos.to_array(),
            radius: c.radius,
            speed_limit_kmh: c.speed_limit_kmh,
            tolerance_kmh: c.tolerance_kmh,
            bidirectional: c.bidirectional,
            active: c.active,
        })
        .collect()
}

pub(super) fn trigger(
    role: Option<Role>,
    sim: Option<&mut TrafficSim>,
    req: &SpeedCameraTrigger,
) -> Result<bool, String> {
    if matches!(role, Some(Role::Client)) {
        return Err("only the host may trigger speed cameras".into());
    }
    let Some(sim) = sim else {
        return Err("no traffic simulation".into());
    };
    sim.speed_cameras.trigger(CameraTrigger {
        camera_id: req.camera_id,
        kind: req.kind.clone(),
        label: req.label.clone(),
        pos: glam::DVec3::from_array(req.pos),
        color: req.color,
        speed_kmh: req.speed_kmh,
        limit_kmh: req.limit_kmh,
        is_player: req.is_player,
        vehicle_id: req.vehicle_id,
        count_fine: req.count_fine,
    })
}
