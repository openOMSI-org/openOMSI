//! The steps of an install (see `install`), one after the other.

use super::*;

/// How much is read between two looks at the free space and at a cancel.
const CHECK_EVERY: u64 = 64 << 20;

pub(super) fn run(job: &Job, content: &Path, root: Option<&Path>) -> Result<()> {
    // (the unit tests leave the user's own data folder alone)
    let data_dir = if cfg!(test) {
        content.join(".test-data")
    } else {
        crate::data_dir()
    };
    for line in cleanup_stale(&data_dir, Some(content)) {
        job.set(|p| p.report.push(line.clone()));
    }
    let src = job.source.clone();
    let archive = archive_kind(&src);
    let is_zip = archive == Some(ArchiveKind::Zip);
    let staged_archive = matches!(archive, Some(ArchiveKind::SevenZip | ArchiveKind::Rar));
    if archive.is_none() && !src.is_dir() {
        return Err(anyhow!(trf(
            "{name} is neither a folder nor a supported mod archive (.zip, .7z, .rar)",
            &[("name", &src.display())]
        )));
    }
    if src.starts_with(content) && !job.from_inbox && !src.starts_with(content.join("Mods")) {
        return Err(anyhow!(trf(
            "{name} is already inside the content folder",
            &[("name", &src.display())]
        )));
    }
    // (the name becomes a folder name: `...zip` has the stem `..`)
    let source_name = if archive.is_some() {
        src.file_stem()
    } else {
        src.file_name()
    }
    .map(|s| s.to_string_lossy().to_string())
    .filter(|n| safe_rel(n).as_deref() == Some(n.as_str()))
    .unwrap_or_else(|| "mod".into());
    let (source, entries) = open_source(job, content, &src, archive)?;
    if entries.is_empty() {
        return Err(anyhow!(trf("{name} is empty", &[("name", &src.display())])));
    }
    let installed = Installed { content, root };
    let plan = plan(&entries, &source_name, &installed);
    if plan.maps.is_empty() {
        return Err(anyhow!(trf(
            "could not tell what {name} is: no Vehicles / maps / Sceneryobjects ... folders and no .bus / .sco / .sli / global.cfg files in it",
            &[("name", &src.display())]
        )));
    }
    report_plan(job, &plan, &source_name);
    // 2. does it fit?
    job.state("checking", tr("checking the free disk space"));
    let total_files: u64 = plan.maps.iter().map(|m| m.files.len() as u64).sum();
    let total_bytes: u64 = plan.maps.iter().map(|m| m.bytes).sum();
    // an inbox folder's files are hard-linked into the staging folder (no space, and the
    // originals stay until the install is in place); everything else is written anew
    let moving = (job.from_inbox && !is_zip) || staged_archive;
    let needed = if moving {
        0
    } else {
        total_bytes + (total_bytes / 20).max(MIN_MARGIN)
    };
    let free = free_space(content).unwrap_or(u64::MAX);
    job.set(|p| {
        p.files_total = total_files;
        p.bytes_total = total_bytes;
        p.free_bytes = free;
        p.needed_bytes = needed;
    });
    // unpack, or use the archive in place?
    let layout = if is_zip {
        in_place_layout(&src, &plan)
    } else {
        Err(anyhow!(tr(
            "only a .zip archive can be used in place; this archive must be unpacked"
        )))
    };
    let mode = if staged_archive {
        InstallMode::Extract
    } else {
        choose_mode(
            job,
            &source_name,
            &layout,
            total_bytes,
            free,
            !is_zip || needed <= free,
        )
    };
    job.set(|p| p.mode = mode);
    if mode == InstallMode::InPlace {
        layout?;
        drop(source);
        return place_archive(job, content, &src, &plan);
    }
    if needed > free {
        return Err(anyhow!(
            "not enough disk space: {} unpacks to {} ({} files), and with {} kept free that needs {}, but only {} is free on the disk of {}. Nothing was unpacked - free some space and try again.",
            source_name,
            gb(total_bytes),
            total_files,
            gb(needed - total_bytes),
            gb(needed),
            gb(free),
            content.display()
        ));
    }
    // 3. unpack / copy into the staging folder
    let staging = staging_dir(content, job.id);
    std::fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
    job.state(
        if is_zip {
            "unpacking"
        } else if moving {
            "moving"
        } else {
            "copying"
        },
        trf(
            "{files} files, {size}",
            &[("files", &total_files), ("size", &gb(total_bytes))],
        ),
    );
    unpack(job, content, &staging, &plan, source, &entries, moving)?;
    // 4. into place
    job.state("moving", tr("moving the files into the content folder"));
    // (the files this install replaces, put aside: they come back when the mod is switched
    // off or deleted, #2247)
    let originals = crate::mods::replaced::install_dir(content, job.id);
    let placed =
        place(job, content, &staging, &plan, &source_name, &originals).inspect_err(|_| {
            // (the originals it put aside so far go back over its versions: left in its folder,
            // nothing would ever give them back, #2247 review)
            crate::mods::replaced::give_back(&originals, |rel| case_path(content, rel));
        })?;
    leave_inbox(job, content, &src, &placed.created);
    // (noted as one mod: its own folders, see `mods`)
    if let Some(w) = note_as_mod(content, &source_name, &placed.created, &originals) {
        job.set(move |p| p.warnings.push(w));
    }
    report_placed(job, &placed);
    Ok(())
}

/// The source's files, an archive that cannot be read in place unpacked into staging first.
fn open_source(
    job: &Job,
    content: &Path,
    src: &Path,
    archive: Option<ArchiveKind>,
) -> Result<(Source, Vec<Entry>)> {
    if let Some(kind @ (ArchiveKind::SevenZip | ArchiveKind::Rar)) = archive {
        let unpacked = staging_dir(content, job.id).join("source");
        job.state(
            "unpacking",
            tr("checking the archive and unpacking it into staging"),
        );
        unpack_archive(job, content, src, &unpacked, kind)?;
        let (entries, paths, refused) = list_folder(&unpacked, job)?;
        if refused > 0 {
            job.set(|p| {
                p.warnings.push(trf(
                    "{refused} file(s) whose names cannot be installed safely were left out",
                    &[("refused", &refused)],
                ))
            });
        }
        Ok((Source::Folder(paths), entries))
    } else if archive == Some(ArchiveKind::Zip) {
        job.state("planning", tr("reading the archive's table of contents"));
        let f = std::fs::File::open(src).with_context(|| format!("opening {}", src.display()))?;
        let mut z = zip::ZipArchive::new(std::io::BufReader::with_capacity(ZIP_BUFFER, f))
            .with_context(|| {
                trf(
                    "{name} is not a readable zip archive",
                    &[("name", &src.display())],
                )
            })?;
        let (entries, problems) = list_zip(&mut z, job)?;
        if !problems.is_empty() {
            return Err(anyhow!("{}: {}", src.display(), problems.join("; ")));
        }
        Ok((Source::Zip(z), entries))
    } else {
        job.state("planning", tr("listing the folder"));
        let (entries, paths, refused) = list_folder(src, job)?;
        if refused > 0 {
            job.set(|p| p.warnings.push(trf("{refused} file(s) whose names cannot be installed safely (a '..', '\\' or ':' in them) were left out", &[("refused", &refused)])));
        }
        Ok((Source::Folder(paths), entries))
    }
}

fn report_plan(job: &Job, plan: &Plan, source_name: &str) {
    for m in &plan.maps {
        let line = format!(
            "{} -> {}{}/ ({} files, {}){}",
            if m.src.is_empty() {
                source_name
            } else {
                m.src.as_str()
            },
            if m.aside {
                format!("Mods/{WAITING}/{source_name}/")
            } else {
                String::new()
            },
            m.dest,
            m.files.len(),
            gb(m.bytes),
            if m.what.is_empty() {
                String::new()
            } else {
                format!(" - {}", m.what)
            }
        );
        job.set(|p| p.report.push(line.clone()));
    }
    job.set(|p| {
        p.report.extend(plan.notes.iter().cloned());
        p.warnings.extend(plan.warnings.iter().cloned());
    });
}

/// Unpack, or use the archive in place? (`layout`: whether it can be.)
fn choose_mode(
    job: &Job,
    source_name: &str,
    layout: &Result<()>,
    total_bytes: u64,
    free: u64,
    fits: bool,
) -> InstallMode {
    match job.mode {
        InstallMode::Auto if fits => InstallMode::Extract,
        InstallMode::Auto => match layout {
            Ok(()) => {
                let line = format!(
                    "{} unpacks to {}, which does not fit ({} free): using the archive in place instead",
                    source_name,
                    gb(total_bytes),
                    gb(free)
                );
                job.set(|p| p.report.push(line.clone()));
                InstallMode::InPlace
            }
            Err(e) => {
                let line = trf(
                    "the archive cannot be used in place either: {e}",
                    &[("e", &format!("{e:#}"))],
                );
                job.set(|p| p.warnings.push(line.clone()));
                InstallMode::Extract
            }
        },
        m => m,
    }
}

/// Write the planned files into the staging folder, one folder per mapping.
fn unpack(
    job: &Job,
    content: &Path,
    staging: &Path,
    plan: &Plan,
    mut source: Source,
    entries: &[Entry],
    moving: bool,
) -> Result<()> {
    let mut copy = Copy {
        job,
        content,
        buf: vec![0u8; 1 << 20],
        since_check: 0,
    };
    for (mi, m) in plan.maps.iter().enumerate() {
        let base = staging.join(format!("{mi}"));
        for (idx, rel) in &m.files {
            if job.cancelled() {
                return Err(anyhow!(Cancelled));
            }
            check_rel(rel)?;
            let out = base.join(rel);
            if let Some(d) = out.parent() {
                std::fs::create_dir_all(d).with_context(|| format!("creating {}", d.display()))?;
            }
            // two entries of the same name: the later one wins, and it must not write
            // through a link to an inbox file
            if std::fs::symlink_metadata(&out).is_ok() {
                std::fs::remove_file(&out)
                    .with_context(|| format!("replacing {}", out.display()))?;
            }
            let e = &entries[*idx];
            match &mut source {
                Source::Zip(z) => {
                    let f = z
                        .by_index(e.index)
                        .with_context(|| format!("reading {} from the archive", e.rel))?;
                    copy.write(f, &out, |error| {
                        anyhow!(error).context(trf(
                            "unpacking {name} (the archive may be damaged)",
                            &[("name", &e.rel)],
                        ))
                    })?;
                }
                Source::Folder(paths) => {
                    let from = &paths[e.index];
                    if moving && std::fs::hard_link(from, &out).is_ok() {
                        job.linked.lock().unwrap().push(from.clone());
                        job.bytes_done.fetch_add(e.size, Ordering::Relaxed);
                    } else {
                        let f = std::fs::File::open(from)
                            .with_context(|| format!("reading {}", from.display()))?;
                        copy.write(f, &out, anyhow::Error::new)?;
                    }
                }
            }
            if job.files_done.fetch_add(1, Ordering::Relaxed) + 1 == job.stall_at {
                while !job.cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
    }
    if job.cancelled() {
        return Err(anyhow!(Cancelled));
    }
    Ok(())
}

/// Copies files one after the other, counting them for the page.
struct Copy<'a> {
    job: &'a Job,
    content: &'a Path,
    buf: Vec<u8>,
    since_check: u64,
}

impl Copy<'_> {
    fn write(
        &mut self,
        mut from: impl Read,
        out: &Path,
        unreadable: impl Fn(std::io::Error) -> anyhow::Error,
    ) -> Result<()> {
        let mut w =
            std::fs::File::create(out).with_context(|| format!("writing {}", out.display()))?;
        loop {
            let n = from.read(&mut self.buf).map_err(&unreadable)?;
            if n == 0 {
                return Ok(());
            }
            w.write_all(&self.buf[..n])
                .with_context(|| format!("writing {}", out.display()))?;
            self.job.bytes_done.fetch_add(n as u64, Ordering::Relaxed);
            self.since_check += n as u64;
            if self.since_check > CHECK_EVERY {
                self.since_check = 0;
                if self.job.cancelled() {
                    return Err(anyhow!(Cancelled));
                }
                check_space(self.content)?;
            }
        }
    }
}

/// What an install put into the content folder.
#[derive(Default)]
struct Placed {
    installed: Vec<String>,
    aside: Vec<String>,
    /// The folders this install made: they go again when the mod is taken out of
    /// Mods/installed, see `uninstall_removed`.
    created: Vec<String>,
}

fn place(
    job: &Job,
    content: &Path,
    staging: &Path,
    plan: &Plan,
    name: &str,
    originals: &Path,
) -> Result<Placed> {
    let mut placed = Placed::default();
    for (mi, m) in plan.maps.iter().enumerate() {
        let from = staging.join(format!("{mi}"));
        if !from.exists() {
            continue;
        }
        check_rel(&m.dest)?;
        let dest = if m.aside {
            content.join("Mods").join(WAITING).join(name).join(&m.dest)
        } else {
            case_path(content, &m.dest)
        };
        if !m.aside && m.dest.contains('/') {
            if let Ok(rel) = dest.strip_prefix(content) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if !dest.exists() || crate::mods::replaced::only_versions(content, name, &rel) {
                    placed.created.push(rel);
                }
            }
        }
        // (into a folder all mods share - Fonts, Texture, Sounds: what of it is this mod's,
        // each new file and folder at its top. Noted as the folder alone they were nobody's:
        // the list showed no fonts or textures of a mod, and they stayed when it went)
        if !m.aside && !m.dest.contains('/') {
            let mut tops: Vec<String> = m
                .files
                .iter()
                .filter_map(|(_, rel)| rel.split(['/', '\\']).next().map(str::to_string))
                .filter(|t| !t.is_empty())
                .collect();
            tops.sort_by_key(|t| t.to_ascii_lowercase());
            tops.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            for t in tops {
                if !case_path(&dest, &t).exists() {
                    if let Ok(rel) = case_path(&dest, &t).strip_prefix(content) {
                        placed
                            .created
                            .push(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        let backup = (!m.aside).then(|| originals.join(&m.dest));
        let replaced = move_into(&from, &dest, backup.as_deref())
            .with_context(|| format!("moving into {}", dest.display()))?;
        if replaced > 0 {
            let line = format!("{}: {replaced} existing file(s) replaced", m.dest);
            job.set(|p| p.report.push(line.clone()));
        }
        if m.aside {
            placed.aside.push(format!("{name} ({})", m.dest));
        } else {
            placed.installed.push(m.dest.clone());
        }
    }
    Ok(placed)
}

fn leave_inbox(job: &Job, content: &Path, src: &Path, created: &[String]) {
    // the linked inbox files are installed now: they leave the inbox, and what is left of
    // it goes to Mods/installed
    for original in std::mem::take(&mut *job.linked.lock().unwrap()) {
        let _ = std::fs::remove_file(&original);
    }
    if job.from_inbox {
        let done = content.join("Mods").join("installed");
        let _ = std::fs::create_dir_all(&done);
        let target = done.join(src.file_name().unwrap_or_default());
        let _ = std::fs::remove_dir_all(&target);
        let _ = std::fs::remove_file(&target);
        if std::fs::rename(src, &target).is_err() {
            if src.is_dir() {
                let _ = std::fs::remove_dir_all(src);
            }
        } else {
            note_installed(
                content,
                &src.file_name().unwrap_or_default().to_string_lossy(),
                created,
            );
        }
    }
}

/// The mod `name` is noted with the folders this install `created`, and the files it replaced,
/// put aside in `originals`, wait with it. Returns `mods::record_over`'s warning.
fn note_as_mod(content: &Path, name: &str, created: &[String], originals: &Path) -> Option<String> {
    use crate::mods::{self, replaced};
    let mut own = replaced::in_place(content, name);
    own.extend(created.iter().cloned());
    let warning = mods::record_over(content, name, created, &replaced::files(originals));
    replaced::keep(content, name, originals, &own);
    warning
}

fn report_placed(job: &Job, placed: &Placed) {
    let summary = match (placed.installed.is_empty(), placed.aside.is_empty()) {
        (false, true) => trf(
            "installed {items} - it is in the lists now",
            &[("items", &placed.installed.join(", "))],
        ),
        (false, false) => trf(
            "installed {items}; kept aside: {aside}",
            &[
                ("items", &placed.installed.join(", ")),
                ("aside", &placed.aside.join(", ")),
            ],
        ),
        (true, _) => trf(
            "nothing installed; kept aside: {aside}",
            &[("aside", &placed.aside.join(", "))],
        ),
    };
    job.set(|p| {
        p.installed = placed.installed.clone();
        p.kept_aside = placed.aside.clone();
        p.message = summary.clone();
        p.report.push(summary.clone());
    });
}
