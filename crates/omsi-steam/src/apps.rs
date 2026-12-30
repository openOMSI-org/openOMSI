//! What the account owns: its licences (packages), the apps and depots in them (PICS), and
//! the depots of OMSI 2 and its DLC that it may download.

use crate::cm::{Cm, TIMEOUT, emsg};
use crate::kv::{self, Node};
use crate::proto::{Msg, Writer};
use anyhow::{Result, anyhow, bail};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One licence of the account: a package and the token that opens its PICS data.
#[derive(Debug, Clone)]
pub struct License {
    pub package_id: u32,
    pub access_token: u64,
}

/// The licences Steam sends right after the logon.
pub fn licenses(cm: &mut Cm) -> Result<Vec<License>> {
    let p = cm.wait_for(TIMEOUT, |p| p.emsg == emsg::CLIENT_LICENSE_LIST)?;
    let m = p.msg()?;
    // (CMsgClientLicenseList: 2 licenses { 1 package_id, 17 access_token })
    m.msgs(2)?
        .iter()
        .map(|l| {
            Ok(License {
                package_id: l.u32(1),
                access_token: l.u64(17),
            })
        })
        .collect()
}

/// Asks PICS for packages and apps (with their access tokens) and collects every part of the
/// reply: (packages, apps) by id.
fn product_info(
    cm: &mut Cm,
    packages: &[(u32, u64)],
    apps: &[(u32, u64)],
) -> Result<(HashMap<u32, Node>, HashMap<u32, Node>)> {
    let mut w = Writer::new();
    // (CMsgClientPICSProductInfoRequest: 1 packages { 1 packageid, 2 access_token },
    // 2 apps { 1 appid, 2 access_token }, 3 meta_data_only)
    for &(id, token) in packages {
        let mut p = Writer::new();
        p.uint(1, id as u64).uint(2, token);
        w.msg(1, &p);
    }
    for &(id, token) in apps {
        let mut a = Writer::new();
        a.uint(1, id as u64).uint(2, token);
        w.msg(2, &a);
    }
    w.bool(3, false);
    let job = cm.send_job(emsg::CLIENT_PICS_PRODUCT_INFO_REQUEST, None, &w.0)?;
    let (mut pkgs, mut out_apps) = (HashMap::new(), HashMap::new());
    loop {
        let p = cm.wait_job(job)?;
        let m = p.msg()?;
        // (CMsgClientPICSProductInfoResponse: 1 apps { 1 appid, 5 buffer }, 3 packages
        // { 1 packageid, 5 buffer }, 6 response_pending)
        for a in m.msgs(1)? {
            let text = String::from_utf8_lossy(a.bytes(5));
            if text.trim_matches(char::from(0)).trim().is_empty() {
                continue;
            }
            let root = kv::parse_text(&text)?;
            if let Some(info) = root.get("appinfo") {
                out_apps.insert(a.u32(1), info.clone());
            }
        }
        for pk in m.msgs(3)? {
            let buf = pk.bytes(5);
            // a package's buffer starts with its id, then the binary KeyValues
            if buf.len() > 4 {
                let root = kv::parse_binary(&buf[4..])?;
                if let Some((_, node)) = root.children().first() {
                    pkgs.insert(pk.u32(1), node.clone());
                }
            }
        }
        if !m.bool(6) {
            break;
        }
    }
    Ok((pkgs, out_apps))
}

/// The access tokens of apps (an app's depot list is hidden without its token).
fn app_tokens(cm: &mut Cm, apps: &[u32]) -> Result<HashMap<u32, u64>> {
    let mut w = Writer::new();
    // (CMsgClientPICSAccessTokenRequest: 2 appids; reply 3 app_access_tokens { 1 appid, 2 access_token })
    for &a in apps {
        w.uint(2, a as u64);
    }
    let p = cm.call(emsg::CLIENT_PICS_ACCESS_TOKEN_REQUEST, None, &w.0)?;
    let m = p.msg()?;
    m.msgs(3)?
        .iter()
        .map(|t| Ok((t.u32(1), t.u64(2))))
        .collect()
}

/// Everything the account's licences hold.
#[derive(Debug, Default)]
pub struct Owned {
    pub apps: HashSet<u32>,
    pub depots: HashSet<u32>,
}

pub fn owned(cm: &mut Cm, licenses: &[License]) -> Result<Owned> {
    let mut out = Owned::default();
    for batch in licenses.chunks(400) {
        let pk: Vec<(u32, u64)> = batch
            .iter()
            .map(|l| (l.package_id, l.access_token))
            .collect();
        let (pkgs, _) = product_info(cm, &pk, &[])?;
        for node in pkgs.values() {
            for (_, v) in node.get("appids").map(Node::children).unwrap_or_default() {
                if let Some(id) = v.as_u64() {
                    out.apps.insert(id as u32);
                }
            }
            for (_, v) in node.get("depotids").map(Node::children).unwrap_or_default() {
                if let Some(id) = v.as_u64() {
                    out.depots.insert(id as u32);
                }
            }
        }
    }
    Ok(out)
}

/// One depot of an app, as PICS lists it.
#[derive(Debug, Clone)]
pub struct Depot {
    /// The app whose depot list holds it (the one to ask for its key and manifest).
    pub app_id: u32,
    pub app_name: String,
    pub depot_id: u32,
    pub name: String,
    /// The manifest of the public branch.
    pub manifest: u64,
    /// The size of its files on disk (bytes, 0 when PICS does not say).
    pub size: u64,
    /// The DLC it belongs to, if any, and that DLC's name.
    pub dlc_app: Option<u32>,
    pub dlc_name: Option<String>,
    /// A language depot's language.
    pub language: Option<String>,
    /// Whether the account may download it.
    pub owned: bool,
}

/// The depots of an app and of its DLC that the account owns, with the ones it does not
/// own listed too (`owned: false`), sorted by app then depot.
pub fn depots(cm: &mut Cm, app_id: u32, owned: &Owned) -> Result<Vec<Depot>> {
    let tokens = app_tokens(cm, &[app_id])?;
    let (_, apps) = product_info(
        cm,
        &[],
        &[(app_id, tokens.get(&app_id).copied().unwrap_or(0))],
    )?;
    let base = apps
        .get(&app_id)
        .ok_or_else(|| anyhow!("Steam has no data for app {app_id}"))?;
    let dlc: Vec<u32> = base
        .str_at("extended/listofdlc")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let mut all: BTreeMap<u32, Node> = BTreeMap::new();
    all.insert(app_id, base.clone());
    // every DLC is asked about, owned or not, for its name; most keep their depots in the
    // base app (with a `dlcappid`)
    if !dlc.is_empty() {
        let tokens = app_tokens(cm, &dlc)?;
        let req: Vec<(u32, u64)> = dlc
            .iter()
            .map(|&d| (d, tokens.get(&d).copied().unwrap_or(0)))
            .collect();
        let (_, dlc_apps) = product_info(cm, &[], &req)?;
        all.extend(dlc_apps);
    }
    let dlc_names: HashMap<u32, String> = all
        .iter()
        .filter(|(a, _)| **a != app_id)
        .filter_map(|(&a, i)| Some((a, i.str_at("common/name")?)))
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (&app, info) in &all {
        let app_name = info.str_at("common/name").unwrap_or_default();
        let Some(list) = info.get("depots") else {
            continue;
        };
        for (key, d) in list.children() {
            let Ok(depot_id) = key.parse::<u32>() else {
                continue;
            };
            // (shared redistributables live in other apps)
            if d.get("depotfromapp").is_some()
                || d.str_at("sharedinstall").as_deref() == Some("1")
                || !seen.insert(depot_id)
            {
                continue;
            }
            let manifest = d
                .u64_at("manifests/public/gid")
                .or_else(|| d.u64_at("manifests/public"))
                .unwrap_or(0);
            if manifest == 0 {
                continue;
            }
            let dlc_app = d.u64_at("dlcappid").map(|v| v as u32);
            out.push(Depot {
                app_id: app,
                app_name: app_name.clone(),
                depot_id,
                name: d.str_at("name").unwrap_or_default(),
                manifest,
                size: d
                    .u64_at("manifests/public/size")
                    .or_else(|| d.u64_at("maxsize"))
                    .unwrap_or(0),
                dlc_app,
                dlc_name: dlc_app.and_then(|a| dlc_names.get(&a).cloned()),
                language: d.str_at("config/language").filter(|l| !l.is_empty()),
                owned: owned.depots.contains(&depot_id)
                    || owned.apps.contains(&depot_id)
                    || dlc_app.is_some_and(|a| owned.apps.contains(&a)),
            });
        }
    }
    Ok(out)
}

/// The key a depot's chunks and file names are encrypted with.
pub fn depot_key(cm: &mut Cm, app_id: u32, depot_id: u32) -> Result<[u8; 32]> {
    let mut w = Writer::new();
    // (CMsgClientGetDepotDecryptionKey: 1 depot_id, 2 app_id; reply 1 eresult, 2 depot_id,
    // 3 depot_encryption_key)
    w.uint(1, depot_id as u64).uint(2, app_id as u64);
    let p = cm.call(emsg::CLIENT_GET_DEPOT_DECRYPTION_KEY, None, &w.0)?;
    let m = p.msg()?;
    let r = m.i32_or(1, 2);
    if r != 1 {
        bail!(
            "Steam gave no key for depot {depot_id} ({})",
            crate::eresult_name(r)
        );
    }
    m.bytes(3)
        .try_into()
        .map_err(|_| anyhow!("depot {depot_id}: the key is not 32 bytes"))
}

/// Steam's signed statement that the account owns an app, for somebody else to check.
pub fn ownership_ticket(cm: &mut Cm, app_id: u32) -> Result<Vec<u8>> {
    let mut w = Writer::new();
    // (CMsgClientGetAppOwnershipTicket: 1 app_id; reply 1 eresult, 2 app_id, 3 ticket)
    w.uint(1, app_id as u64);
    let p = cm.call(emsg::CLIENT_GET_APP_OWNERSHIP_TICKET, None, &w.0)?;
    let m = p.msg()?;
    let r = m.i32_or(1, 2);
    if r != 1 {
        bail!(
            "Steam gave no ownership ticket ({})",
            crate::eresult_name(r)
        );
    }
    Ok(m.bytes(3).to_vec())
}

/// The code a manifest download needs (changes every few minutes).
pub fn manifest_request_code(
    cm: &mut Cm,
    app_id: u32,
    depot_id: u32,
    manifest: u64,
) -> Result<u64> {
    let mut w = Writer::new();
    w.uint(1, app_id as u64)
        .uint(2, depot_id as u64)
        .uint(3, manifest)
        .str(4, "public");
    let body = cm.service("ContentServerDirectory.GetManifestRequestCode#1", &w, true)?;
    Ok(Msg::parse(&body)?.u64(1))
}
