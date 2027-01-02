//! Freeing what a page no longer reaches. A function stored in the scope it was made in keeps
//! that scope alive and the scope keeps the function: counted references never let go of the pair.

use super::*;
use std::collections::HashSet;
use std::sync::Weak;

/// Garbage a small page may gather before it is looked for.
const LEAST: usize = 256;
const LOOK_AFTER: usize = 64 << 20;
/// Above the size at which the game starts a page again (`PAGE_LIMIT` of `omsi-sim`).
const HELD_LIMIT: usize = 128 << 20;

pub(crate) enum Made {
    Scope(Weak<Mutex<Scope>>),
    Obj(Weak<Mutex<HashMap<String, Val>>>),
    Arr(Weak<Mutex<Vec<Val>>>),
}

impl Made {
    fn at(&self) -> *const () {
        match self {
            Made::Scope(w) => w.as_ptr().cast(),
            Made::Obj(w) => w.as_ptr().cast(),
            Made::Arr(w) => w.as_ptr().cast(),
        }
    }

    #[cfg(test)]
    pub(crate) fn alive(&self) -> bool {
        match self {
            Made::Scope(w) => w.strong_count() > 0,
            Made::Obj(w) => w.strong_count() > 0,
            Made::Arr(w) => w.strong_count() > 0,
        }
    }

    fn empty(&self) {
        // (taken out first: what they held is dropped after the lock is let go)
        match self {
            Made::Scope(w) => drop(w.upgrade().map(|s| {
                let mut s = s.lock().unwrap();
                (std::mem::take(&mut s.vars), s.parent.take())
            })),
            Made::Obj(w) => drop(w.upgrade().map(|o| std::mem::take(&mut *o.lock().unwrap()))),
            Made::Arr(w) => drop(w.upgrade().map(|a| std::mem::take(&mut *a.lock().unwrap()))),
        }
    }
}

/// What could close a circle: every circle of references holds a scope that outlived its call
/// or a container changed after it was made.
#[derive(Default)]
pub(crate) struct Heap {
    pub(crate) made: Vec<Made>,
    made_limit: usize,
    node_limit: usize,
    /// Bytes built since the page was last looked at as a whole.
    grown: usize,
}

impl Heap {
    pub(crate) fn changed(&mut self, container: &Val, by: &Val) {
        if !matches!(by, Val::Obj(_) | Val::Arr(_) | Val::Func(_)) {
            return;
        }
        match container {
            Val::Obj(o) => self.made.push(Made::Obj(Arc::downgrade(o))),
            Val::Arr(a) => self.made.push(Made::Arr(Arc::downgrade(a))),
            _ => {}
        }
    }
}

#[derive(Default)]
struct Reached {
    at: HashSet<*const ()>,
    /// The topmost element of each piece of the page a script or the picture has.
    tops: HashSet<usize>,
    vals: Vec<Val>,
    envs: Vec<Env>,
    bytes: usize,
}

impl Reached {
    fn follow(&mut self, dom: &Dom) {
        loop {
            if let Some(e) = self.envs.pop() {
                if self.at.insert(Arc::as_ptr(&e).cast()) {
                    let s = e.lock().unwrap();
                    self.bytes += map_bytes(&s.vars);
                    self.vals
                        .extend(s.vars.values().filter(|v| holds(v)).cloned());
                    self.envs.extend(s.parent.clone());
                }
                continue;
            }
            match self.vals.pop() {
                Some(Val::Obj(o)) if self.at.insert(Arc::as_ptr(&o).cast()) => {
                    let o = o.lock().unwrap();
                    self.bytes += map_bytes(&o);
                    self.vals.extend(o.values().filter(|v| holds(v)).cloned());
                }
                Some(Val::Arr(a)) if self.at.insert(Arc::as_ptr(&a).cast()) => {
                    let a = a.lock().unwrap();
                    self.bytes +=
                        a.capacity() * size_of::<Val>() + a.iter().map(text_bytes).sum::<usize>();
                    self.vals.extend(a.iter().filter(|v| holds(v)).cloned());
                }
                Some(Val::Func(f)) => self.envs.push(f.env.clone()),
                Some(Val::Elem(i) | Val::Style(i) | Val::ClassList(i)) => {
                    self.tops.insert(dom.top_of(i));
                }
                Some(_) => {}
                None => return,
            }
        }
    }
}

fn holds(v: &Val) -> bool {
    !matches!(
        v,
        Val::Undef | Val::Null | Val::Bool(_) | Val::Num(_) | Val::Str(_) | Val::Nat(_)
    )
}

fn text_bytes(v: &Val) -> usize {
    match v {
        Val::Str(s) => s.capacity(),
        _ => 0,
    }
}

pub(crate) fn list_bytes(a: &[Val]) -> usize {
    size_of_val(a) + a.iter().map(text_bytes).sum::<usize>()
}

fn map_bytes(m: &HashMap<String, Val>) -> usize {
    m.capacity() * size_of::<(String, Val)>()
        + m.iter()
            .map(|(k, v)| k.capacity() + text_bytes(v))
            .sum::<usize>()
}

impl Interp {
    /// Call it only while no script runs: what a running one holds is not looked at.
    pub(crate) fn tidy(&mut self) {
        self.heap.grown += std::mem::take(&mut self.built);
        self.copied = 0;
        let look = self.heap.grown >= LOOK_AFTER;
        if look
            || self.heap.made.len() >= self.heap.made_limit.max(LEAST)
            || self.dom.used() >= self.heap.node_limit.max(LEAST)
        {
            let held = self.collect();
            if look {
                self.heap.grown = 0;
                if held > HELD_LIMIT {
                    self.full = true;
                    log::warn!("htmltexture: the page holds too much, its scripts are stopped");
                }
            }
        }
    }

    /// Bytes the page's scripts and elements hold, near enough to tell a page that fills up.
    pub(crate) fn bytes(&self) -> usize {
        self.reach().bytes + self.dom.bytes()
    }

    fn reach(&self) -> Reached {
        let mut r = Reached {
            tops: HashSet::from([0, self.dom.top_of(self.dom.body)]),
            vals: vec![Val::Obj(self.window.clone())],
            envs: vec![self.global.clone()],
            ..Reached::default()
        };
        r.vals.extend(self.timers.iter().map(|t| t.f.clone()));
        // (a listener counts once its element does, and may itself hold further elements)
        let mut waiting: Vec<(usize, &Vec<Val>)> = self
            .handlers
            .iter()
            .map(|((i, _), f)| (self.dom.top_of(*i), f))
            .collect();
        loop {
            r.follow(&self.dom);
            let before = waiting.len();
            waiting.retain(|(top, f)| {
                let reached = r.tops.contains(top);
                if reached {
                    r.vals.extend(f.iter().cloned());
                }
                !reached
            });
            if waiting.len() == before {
                break;
            }
        }
        r
    }

    /// Gives back the bytes that are left.
    pub(crate) fn collect(&mut self) -> usize {
        let r = self.reach();
        let mut kept = HashSet::new();
        self.heap.made.retain(|m| {
            let reached = r.at.contains(&m.at());
            if !reached {
                m.empty();
            }
            reached && kept.insert(m.at())
        });
        let gone = self.dom.free_all_but(&r.tops);
        self.handlers.retain(|(i, _), _| !gone.contains(i));
        self.heap.made_limit = self.heap.made.len() * 2;
        self.heap.node_limit = self.dom.used() * 2;
        r.bytes + self.dom.bytes()
    }
}

impl Drop for Interp {
    fn drop(&mut self) {
        for m in &self.heap.made {
            m.empty();
        }
        let vars = std::mem::take(&mut self.global.lock().unwrap().vars);
        let window = std::mem::take(&mut *self.window.lock().unwrap());
        drop((vars, window));
    }
}
