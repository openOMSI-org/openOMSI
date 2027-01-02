//! Modern JavaScript and the browser objects a page uses.

use super::*;

fn page(body: &str) -> EngineRenderer {
    EngineRenderer::new(
        40,
        40,
        &format!("<body style='margin:0'><p id=o></p><script>{body}</script></body>"),
    )
}

fn out(r: &EngineRenderer) -> String {
    r.text_of("o").unwrap_or_default()
}

#[test]
fn classes_templates_destructuring_and_spread() {
    let r = page(
        "class A { #n = 2; static k = 5; constructor(x) { this.x = x; } get d() { return this.x * this.#n; } static make(x) { return new A(x); } }\
        class B extends A { get d() { return super.d + 1; } }\
        const { x, ...rest } = { x: 1, y: 2, z: 3 }; const [a, , b = 9, ...tail] = [1, 2, undefined, 4, 5];\
        const f = (p, q = 10, ...more) => p + q + more.length;\
        document.getElementById('o').textContent = `${new B(4).d}|${A.k}|${x}${Object.keys(rest)}|${a}${b}${tail}|${f(1)}${f(1, 2, 3, 4)}|${[...'ab', ...[1]].join('')}|${{...{p: 1}, q: 2}.q}`;",
    );
    assert_eq!(out(&r), "9|5|1y,z|194,5|11 5|ab1|2".replace(' ', ""));
}

#[test]
fn collections_json_and_iteration() {
    let r = page(
        "const m = new Map([['a', 1], ['b', 2]]); const s = new Set([1, 2, 2, 3]); let t = '';\
        for (const [k, v] of m) t += k + v; for (const v of s) t += v; for (const i in {p: 1, q: 2}) t += i;\
        const j = JSON.parse(JSON.stringify({a: [1, {b: null}], c: 'x'}));\
        function* g() { yield 1; yield 2; } t += [...g()].join('');\
        document.getElementById('o').textContent = t + '|' + j.a[1].b + j.c + '|' + [3, 1, 2].sort().reverse().join('') + [1, [2, [3]]].flat(2).length + Object.entries({k: 7})[0];",
    );
    assert_eq!(out(&r), "a1b2123pq12|nullx|3213k,7");
}

#[test]
fn optional_chaining_nullish_regex_and_dates() {
    let r = page(
        "const o = { a: { b: 5 } }; const re = /(\\d+)-(\\d+)/; const m = '10-20'.match(re);\
        document.getElementById('o').textContent = [o?.a?.b, o?.x?.y, null ?? 'd', 0 ?? 'd', m[1] + m[2], 'a1b2'.replace(/\\d/g, '#'), new Date(2020, 0, 15).getMonth(), (1234.5678).toFixed(1), parseInt('42px'), Number.isInteger(3), 'abc'.at(-1), [1,2,3].findLast(x => x < 3)].join(',');",
    );
    assert_eq!(out(&r), "5,,d,0,1020,a#b#,0,1234.6,42,true,c,2");
}

#[test]
fn promises_and_async_functions_run_after_the_script() {
    let r = page(
        "let log = []; const wait = (v) => new Promise((res) => res(v));\
        (async () => { log.push('a'); const v = await wait(2); log.push('b' + v); const w = await Promise.all([wait(3), 4]); log.push('c' + w.join('')); document.getElementById('o').textContent = log.join(''); })();\
        log.push('sync');",
    );
    assert_eq!(
        out(&r),
        "asyncb2c34",
        "a, then the sync line, then what the awaits give"
    );
}

#[test]
fn timers_use_the_page_clock() {
    let r = page(
        "var n = 0; var id = setInterval(function () { n++; document.getElementById('o').textContent = 'n' + n; if (n == 2) clearInterval(id); }, 100); setTimeout(() => omsi.setVar('late', 1), 500);",
    );
    r.set_now(0.05);
    assert!(!r.run_timers());
    r.set_now(0.11);
    assert!(r.run_timers());
    r.set_now(0.25);
    assert!(r.run_timers());
    assert_eq!(out(&r), "n2");
    r.set_now(0.6);
    r.run_timers();
    let mut r = r;
    assert_eq!(r.take_events(), vec![("late".to_string(), 1.0)]);
}

#[test]
fn a_loop_that_never_ends_is_stopped_and_the_page_goes_on() {
    let mut r = EngineRenderer::new(
        8,
        8,
        "<body style='background:#00ff00'><script>while (true) {}</script><script>document.body.style.background = '#0000ff';</script></body>",
    );
    let f = r.poll_frame().unwrap();
    assert_eq!(
        &f[(4 * 8 + 4) * 4..(4 * 8 + 4) * 4 + 4],
        &[0, 0, 255, 255],
        "the next script still ran"
    );
}

#[test]
fn runaway_recursion_is_an_error_not_a_crash() {
    // (the limit ends the script; a catch cannot swallow it)
    let r = EngineRenderer::new(
        8,
        8,
        "<body><p id=o></p><script>function f() { return f() + 1; } f();</script><script>document.getElementById('o').textContent = 'after';</script></body>",
    );
    assert_eq!(out(&r), "after");
}

#[test]
fn a_script_error_does_not_stop_the_next_script() {
    let r = EngineRenderer::new(
        8,
        8,
        "<body><p id=o></p><script>null.x();</script><script>document.getElementById('o').textContent = 'ok';</script></body>",
    );
    assert_eq!(out(&r), "ok");
}

// ─────────────── the DOM ───────────────

#[test]
fn elements_attributes_classes_and_data() {
    let r = page(
        "const d = document.createElement('div'); d.id = 'n'; d.className = 'a b'; d.classList.add('c'); d.classList.toggle('a');\
        d.setAttribute('data-x-y', '7'); d.dataset.k = 'v'; d.title = 'T'; d.hidden = true;\
        document.body.appendChild(d);\
        document.getElementById('o').textContent = [d.className, d.dataset.xY, d.getAttribute('data-k'), d.title, d.hasAttribute('hidden'), document.getElementById('n') === d, d.tagName, d.matches('div.b[data-k=v]'), d.closest('body') === document.body].join('|');",
    );
    assert_eq!(out(&r), "b c|7|v|T|true|true|DIV|true|true");
}

#[test]
fn the_tree_can_be_walked_and_rebuilt() {
    let r = page(
        "const ul = document.createElement('ul'); document.body.append(ul);\
        for (const t of ['a', 'b', 'c']) { const li = document.createElement('li'); li.textContent = t; ul.appendChild(li); }\
        ul.insertBefore(document.createElement('li'), ul.children[1]); ul.children[1].textContent = 'x';\
        const c = ul.cloneNode(true); ul.removeChild(ul.firstElementChild);\
        document.getElementById('o').textContent = [ul.textContent, c.textContent, ul.children.length, ul.lastElementChild.previousElementSibling.textContent, ul.querySelectorAll('li').length, c.firstChild.nextSibling.textContent].join('|');",
    );
    assert_eq!(out(&r), "xbc|axbc|3|b|3|x");
}

#[test]
fn inner_html_reads_and_writes_markup() {
    let r = page(
        "const d = document.createElement('div'); d.innerHTML = '<p class=k>one <b>two</b></p><i>3</i>'; document.body.appendChild(d);\
        document.getElementById('o').textContent = [d.children.length, d.firstChild.className, d.querySelector('b').textContent, d.innerHTML].join('|');",
    );
    assert_eq!(out(&r), "2|k|two|<p class=\"k\">one <b>two</b></p><i>3</i>");
}

#[test]
fn style_reads_and_writes_through_the_proxy() {
    let mut r = EngineRenderer::new(
        10,
        10,
        "<body style='margin:0'><div id=a style='height:4px;background:#f00'></div><script>const a = document.getElementById('a'); a.style.width = '6px'; a.style.backgroundColor = 'rgb(0, 0, 255)'; window.s = a.style.height + a.style.getPropertyValue('width');</script></body>",
    );
    let f = r.poll_frame().unwrap();
    assert_eq!(
        &f[(1 * 10 + 3) * 4..(1 * 10 + 3) * 4 + 4],
        &[0, 0, 255, 255]
    );
    assert_eq!(
        &f[(1 * 10 + 7) * 4..(1 * 10 + 7) * 4 + 4],
        &[0, 0, 0, 0],
        "6px wide"
    );
    r.run_js("document.body.dataset.s = window.s").unwrap();
}

#[test]
fn geometry_and_computed_style_come_from_the_layout() {
    let r = EngineRenderer::new(
        100,
        100,
        "<body style='margin:0'><div id=a style='margin:5px;width:30px;height:12px;padding:2px;border:1px solid #000;opacity:0.5'></div><p id=o></p><script>const a = document.getElementById('a'); const r = a.getBoundingClientRect(); const c = getComputedStyle(a);\
        document.getElementById('o').textContent = [r.left, r.top, r.width, r.height, a.offsetWidth, c.width, c.opacity, c.display, c.getPropertyValue('padding-left')].join('|');</script></body>",
    );
    assert_eq!(
        r.text_of("o").as_deref(),
        Some("5|5|36|18|36|30px|0.5|block|2px")
    );
}

// ─────────────── events ───────────────

fn click(r: &mut EngineRenderer, x: f32, y: f32) {
    r.pointer(x, y, PointerKind::Down);
    r.pointer(x, y, PointerKind::Up);
}

#[test]
fn clicks_bubble_and_can_be_stopped() {
    let mut r = EngineRenderer::new(
        40,
        40,
        "<style>body{margin:0}#a{width:40px;height:40px}#b{width:20px;height:20px}</style><body><div id=a><div id=b></div></div><script>\
        const log = (s) => omsi.setVar(s, 1);\
        document.getElementById('a').addEventListener('click', () => log('a'));\
        document.getElementById('b').addEventListener('click', (e) => { log('b'); if (window.stop) e.stopPropagation(); });\
        document.addEventListener('click', () => log('doc'));</script></body>",
    );
    click(&mut r, 5.0, 5.0);
    let names: Vec<String> = r.take_events().into_iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        ["b", "a", "doc"],
        "inner first, then up through the document"
    );
    r.run_js("window.stop = true").unwrap();
    click(&mut r, 5.0, 5.0);
    let names: Vec<String> = r.take_events().into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["b"]);
    click(&mut r, 30.0, 30.0);
    let names: Vec<String> = r.take_events().into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["a", "doc"]);
}

#[test]
fn event_objects_and_custom_events() {
    let mut r = EngineRenderer::new(
        20,
        20,
        "<style>body{margin:0}#a{width:20px;height:20px}</style><body><div id=a></div><script>\
        const a = document.getElementById('a');\
        a.onclick = (e) => omsi.setVar('x' + e.type, e.clientX);\
        a.addEventListener('ping', (e) => omsi.setVar('ping', e.detail.n), { once: true });\
        a.dispatchEvent(new CustomEvent('ping', { detail: { n: 7 } })); a.dispatchEvent(new CustomEvent('ping', { detail: { n: 8 } }));</script></body>",
    );
    assert_eq!(
        r.take_events(),
        vec![("ping".to_string(), 7.0)],
        "once: the second dispatch is not heard"
    );
    click(&mut r, 9.0, 3.0);
    assert_eq!(r.take_events(), vec![("xclick".to_string(), 9.0)]);
}

#[test]
fn inline_attribute_handlers_see_the_event_and_this() {
    let mut r = EngineRenderer::new(
        20,
        20,
        "<style>body{margin:0}#a{width:20px;height:20px}</style><body><div id=a onclick=\"omsi.setVar(this.id + event.type, 1)\"></div></body>",
    );
    click(&mut r, 3.0, 3.0);
    assert_eq!(r.take_events(), vec![("aclick".to_string(), 1.0)]);
}

// ─────────────── the host ───────────────

#[test]
fn fetch_reads_files_of_the_page_only() {
    let dir = std::env::temp_dir().join(format!("omsi-html-fetch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("data.json"), "{\"v\": 41}").unwrap();
    let mut r = EngineRenderer::new(
        8,
        8,
        "<body><p id=o></p><script>fetch('data.json').then(r => r.json()).then(d => { document.getElementById('o').textContent = d.v + 1; });\
        fetch('../secret.txt').then(r => { omsi.setVar('outside', r.ok ? 1 : 0); }); </script></body>",
    );
    // (the page's scripts wait for its folders)
    r.set_asset_dirs(vec![dir.clone()]);
    assert_eq!(out(&r), "42");
    assert_eq!(r.take_events().last(), Some(&("outside".to_string(), 0.0)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_omsi_object_survives_the_new_engine() {
    let mut r = EngineRenderer::new(
        8,
        8,
        "<body><script>omsi.update = (d) => { omsi.setVar('seen', d.num.Speed + d.vars.num.speed + omsi.getVar('SPEED')); omsi.trigger('go'); };</script></body>",
    );
    r.set_vars(&[("Speed".into(), 2.0)], &[]);
    assert_eq!(r.take_events(), vec![("seen".to_string(), 6.0)]);
    assert_eq!(r.take_triggers(), vec!["go".to_string()]);
}

#[test]
fn modules_import_from_the_page_folders() {
    let dir = std::env::temp_dir().join(format!("omsi-html-modules-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("lib/math.js"),
        "import { k } from './k.js'; export const add = (a, b) => a + b + k;",
    )
    .unwrap();
    std::fs::write(dir.join("lib/k.js"), "export const k = 100;").unwrap();
    let mut r = EngineRenderer::new(
        8,
        8,
        "<body><p id=o></p><script type=\"module\">import { add } from './lib/math.js'; document.getElementById('o').textContent = add(1, 2);</script>\
        <script type=\"module\">import '../outside.js'; document.getElementById('o').textContent = 'escaped';</script></body>",
    );
    r.set_asset_dirs(vec![dir.clone()]);
    assert_eq!(
        out(&r),
        "103",
        "a module imports another, which imports a third, relative to itself; one that climbs out fails"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scripts_of_other_types_do_not_run() {
    let r = EngineRenderer::new(
        8,
        8,
        "<body><p id=o>x</p><script type=\"application/json\">{\"a\": 1}</script><script type=\"text/template\">document.getElementById('o').textContent = 'ran';</script></body>",
    );
    assert_eq!(out(&r), "x");
}

#[test]
fn the_example_site_loads_and_draws() {
    use omsi_sim::vehicle_api::ApiValue;
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/htmltexture/site");
    // (the way the game reads a page: the stylesheet and the module are put into it)
    let html = omsi_sim::htmltex::load_page(&[dir.as_path()], "index.html");
    assert!(
        html.contains("data-omsi-src=\"app.js\"") && html.contains("--accent"),
        "the files were inlined"
    );
    let mut r = EngineRenderer::new(1024, 512, &html);
    r.set_asset_dirs(vec![dir.clone()]);
    let map = |v: Vec<(&str, ApiValue)>| {
        ApiValue::Map(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    };
    r.set_vehicle(&map(vec![
        (
            "info",
            map(vec![
                ("route", ApiValue::Str("92".into())),
                ("nextStop", ApiValue::Str("Zitadelle".into())),
            ]),
        ),
        ("motion", map(vec![("speedKmh", ApiValue::Num(41.6))])),
        (
            "doors",
            map(vec![(
                "list",
                ApiValue::List(vec![
                    map(vec![("isOpen", ApiValue::Bool(true))]),
                    map(vec![("isOpen", ApiValue::Bool(false))]),
                ]),
            )]),
        ),
    ]));
    r.set_env(&map(vec![(
        "time",
        map(vec![
            ("hour", ApiValue::Num(7.0)),
            ("minute", ApiValue::Num(5.0)),
        ]),
    )]));
    r.set_vars(&[("velocity".to_string(), 0.0)], &[]);
    assert_eq!(r.text_of("speed").as_deref(), Some("42"));
    assert_eq!(r.text_of("clock").as_deref(), Some("07:05"));
    assert_eq!(r.text_of("line").as_deref(), Some("92"));
    assert_eq!(r.text_of("stop").as_deref(), Some("Zitadelle"));
    let f = r.poll_frame().unwrap();
    // the top bar's green rule (2px accent line under a 52 px bar) and a door that is open (red)
    let any =
        |pred: &dyn Fn([u8; 4]) -> bool| f.chunks_exact(4).any(|p| pred([p[0], p[1], p[2], p[3]]));
    assert!(
        any(&|p| p == [0x3d, 0xdc, 0x84, 255]),
        "the accent colour from the custom property"
    );
    assert!(
        any(&|p| p == [0xff, 0x52, 0x52, 255]),
        "the open door is red"
    );
}

#[test]
fn an_element_made_again_is_the_one_found() {
    let r = page(
        "const o = document.getElementById('o'); for (let i = 0; i < 2; i++) o.innerHTML = '<span id=x></span>';\
        document.getElementById('x').textContent = '5';",
    );
    assert_eq!(out(&r), "5");
}

#[test]
fn a_script_without_end_does_not_hold_the_game() {
    let mut r = page("function f() { Promise.resolve().then(f); } f();");
    r.wait = std::time::Duration::from_millis(300);
    let t = std::time::Instant::now();
    assert!(r.poll_frame().is_none());
    assert!(r.poll_frame().is_none());
    drop(r);
    assert!(t.elapsed().as_secs() < 5);
}

/// A display that runs all day uses its own elements again.
#[test]
fn the_built_in_display_makes_no_new_elements_as_it_runs() {
    let file = |name: &str| {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../omsi-cfg/src/builtin/Vehicles/MAN_NL_NG/Texture/openOMSI_display/"
        );
        std::fs::read_to_string(format!("{dir}{name}")).unwrap()
    };
    let html = ["glyphs.js", "display.js"]
        .iter()
        .fold(file("display.html"), |html, name| {
            html.replace(
                &format!("<script src=\"{name}\"></script>"),
                &format!("<script>{}</script>", file(name)),
            )
        });
    let r = EngineRenderer::new(1024, 256, &html);
    let run = |line: &str, destination: &str| {
        r.run_js(&format!(
            "omsi.update({{ vehicle: {{ route: {{ line: '{line}', destination: '{destination}' }}, electrics: {{ on: true }} }} }});\
             for (let i = 0; i < 1500; i++) strips.forEach((s) => s.tick());"
        ))
        .unwrap();
    };
    let round = || {
        for (line, destination) in [("124", "Market Square"), ("", ""), ("", "Free ride")] {
            run(line, destination);
        }
        r.node_count()
    };
    // (two rows take turns, each grows to its longest text once)
    let full = (0..6).map(|_| round()).max().unwrap();
    assert!(full > 50, "the page runs: {full} elements");
    assert_eq!((0..6).map(|_| round()).max(), Some(full));
}

/// A display that writes its rows anew at each update, for a whole evening.
#[test]
fn a_page_that_rewrites_its_markup_does_not_grow() {
    let r = page(
        "const o = document.getElementById('o');\
        const rows = (n) => { for (let i = 0; i < n; i++) {\
          o.innerHTML = `<b class=r><i>${i}</i></b><b class=r>x</b>`; o.textContent = i; o.innerHTML = '<b class=r>a</b><b class=r>b<i>c</i></b><b class=r>d</b>'; } };",
    );
    r.run_js("rows(10)").unwrap();
    let first = r.node_count();
    r.run_js("rows(10000)").unwrap();
    assert_eq!(r.node_count(), first);
    r.run_js("const seen = [...document.querySelectorAll('.r')].map((e) => e.textContent).join(); o.textContent = seen;")
        .unwrap();
    assert_eq!(out(&r), "a,bc,d", "in the order of the page");
}

#[test]
fn an_element_a_script_kept_comes_back_as_it_was() {
    let r = page(
        "const o = document.getElementById('o');\
        o.innerHTML = '<div id=box><b id=kept title=t>one<i>two</i></b><u>beside</u></div>';\
        const kept = document.getElementById('kept'); let clicks = 0; kept.addEventListener('click', () => clicks++);\
        for (let i = 0; i < 100; i++) o.innerHTML = `<s>${i}</s><s>${i}</s><s>${i}</s><s>${i}</s>`;\
        const box = kept.parentNode; const copy = kept.cloneNode(true);\
        for (let i = 0; i < 100; i++) o.innerHTML = `<s>${i}</s>`;\
        o.innerHTML = ''; o.appendChild(box); kept.click(); o.appendChild(copy);\
        o.textContent = [box.innerHTML, copy.outerHTML, clicks].join('|');",
    );
    assert_eq!(
        out(&r),
        "<b id=\"kept\" title=\"t\">one<i>two</i></b><u>beside</u>|<b id=\"kept\" title=\"t\">one<i>two</i></b>|1"
    );
}

/// Ticks of a page that makes new elements at each one, with its node count after every tick.
fn most_nodes(r: &mut EngineRenderer, script: &str) -> usize {
    (0..60)
        .map(|_| {
            r.run_js(script).unwrap();
            r.poll_frame();
            r.node_count()
        })
        .max()
        .unwrap()
}

#[test]
fn elements_no_script_holds_any_more_are_forgotten() {
    let mut r = page("const o = document.getElementById('o'); let n = 0;");
    let most = most_nodes(
        &mut r,
        "for (let i = 0; i < 100; i++) {\
           o.innerHTML = '<b id=line>x</b><i>y</i>'; document.getElementById('line').textContent = ++n;\
           const e = document.createElement('u'); e.addEventListener('click', () => e.remove());\
           o.appendChild(e); e.textContent = n; o.removeChild(e);\
         }",
    );
    assert!(most < 2500, "{most} nodes");
    assert_eq!(out(&r), "6000y");
}

#[test]
fn elements_a_script_can_still_reach_keep_their_listeners() {
    let mut r = page(
        "const o = document.getElementById('o'); let log = '';\
        const make = (name) => { const e = document.createElement('b'); e.id = name; e.mine = name;\
          e.addEventListener('click', () => { log += e.mine; }); return e; };\
        document.body.appendChild(make('p'));\
        const box = make('q'); box.appendChild(make('r')); let child = box.appendChild(make('s'));\
        const later = make('t'); setTimeout(() => later.click(), 5000);\
        (async (e) => { await new Promise((go) => setTimeout(go, 5000)); e.click(); })(make('u'));",
    );
    r.set_now(1.0);
    // (the pieces are looked at many times, and the numbers of the forgotten used again)
    let most = most_nodes(
        &mut r,
        "for (let i = 0; i < 100; i++) { o.innerHTML = '<i class=n>x</i>'; o.querySelector('.n').mine = 'wrong'; }",
    );
    assert!(most < 2500, "{most} nodes");
    r.run_js("document.getElementById('p').click(); for (const e of child.parentNode.childNodes) e.click(); child.parentNode.click();")
        .unwrap();
    r.set_now(9.0);
    r.run_timers();
    // put back into the page and let go of, it stays as it is
    r.run_js("o.innerHTML = ''; o.appendChild(child); child = null;")
        .unwrap();
    most_nodes(
        &mut r,
        "for (let i = 0; i < 100; i++) document.createElement('i');",
    );
    r.run_js("document.getElementById('s').click(); o.textContent = log;")
        .unwrap();
    // (a click goes on to the element around it)
    assert_eq!(out(&r), "prqsqqtus");
}

/// The game waits for the page's answer: the look at its elements comes after it.
#[test]
fn a_new_picture_does_not_wait_for_the_look_at_the_elements() {
    let mut r = page(
        "const all = []; for (let i = 0; i < 3000; i++) all.push(document.createElement('i'));",
    );
    let before = r.memory().page;
    r.run_js("all.length = 0;").unwrap();
    assert!(r.memory().page >= before, "looked at before the picture");
    r.poll_frame();
    assert!(r.memory().page > 0);
    r.run_js("for (let i = 0; i < 2000; i++) document.createElement('i');")
        .unwrap();
    assert!(r.node_count() < 3500, "the freed places are used again");
}

/// The looks leave no trace on an element: a page's own `_piece` stays, and one it froze works.
#[test]
fn the_look_at_the_elements_leaves_their_properties_alone() {
    let mut r = page(
        "const o = document.getElementById('o'); let log = '';\
        const make = (name) => { const e = document.createElement('b'); e.id = name; e._piece = name;\
          e.addEventListener('click', () => { log += e._piece; }); return e; };\
        const box = make('a'); box.appendChild(make('b'));\
        const ice = make('c'); Object.freeze(ice); const inner = box.firstChild;",
    );
    for _ in 0..3 {
        let most = most_nodes(
            &mut r,
            "for (let i = 0; i < 100; i++) document.createElement('i');",
        );
        assert!(most < 2500, "{most} nodes");
        r.run_js("log += Object.keys(box).filter((k) => k === '_piece').length + box._piece + inner._piece + ice._piece;")
            .unwrap();
    }
    r.run_js("o.appendChild(ice); o.appendChild(box); document.getElementById('b').click(); document.getElementById('c').click(); o.textContent = log;")
        .unwrap();
    assert_eq!(out(&r), "1abc1abc1abcbac");
}

#[test]
fn a_built_in_that_builds_too_long_a_text_or_buffer_is_an_error() {
    let r = page(
        "const fails = (f) => { try { f(); return 0; } catch (e) { return e instanceof RangeError ? 1 : 2; } };\
        document.getElementById('o').textContent = [\
          fails(() => 'x'.padStart(67108864)), fails(() => 'x'.padEnd(67108864, 'ab')),\
          fails(() => 'x'.repeat(67108864)), fails(() => new ArrayBuffer(67108864)),\
          fails(() => new Float64Array(67108864)),\
          '7'.padStart(3, '0'), '7'.padStart(3), 'ab'.padEnd(5, 'xy'), 'ab'.repeat(2), 'ab'.repeat(), new Uint8Array(1000).length].join('|');",
    );
    assert_eq!(out(&r), "1|1|1|1|1|007|  7|abxyx|abab||1000");
}
