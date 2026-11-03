//! The Game Configurator plugin: how each game starts once Steam hands it to
//! Ectomatter. Its section on each game's page sets the Proton build, shows
//! the game's prefix (with Wine's tools and a backup), and sets HDR,
//! gamescope, the upgrades a build can download, the PlayStation controller,
//! GameMode, MangoHud, a frame cap and the CPU cores the game is told of;
//! Every game's page holds the defaults. Ectomatter tells it what it knows
//! (`facts`: the game, its prefix, the Proton builds installed, the main
//! monitor, the cores with the extra cache), keeps each page's choices, makes
//! each of the section's actions itself, and starts each game from the
//! recipe this plugin's game/launch answers.
//!
//! A recipe does what game-helper did for each of its flags: Proton's Wayland
//! HDR (-r), gamescope with HDR (-g), the pad straight to the game (-c),
//! GE-Proton's Xbox copy (-x), and for every game GameMode and the CPU-core
//! fix (`WINE_CPU_TOPOLOGY`).

use std::collections::BTreeMap;

use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
wit_bindgen::generate!({ path: "../../../wit", world: "core" });

/// Who made a Proton build, which says what it can do: GE-Proton and
/// Proton-CachyOS turn on HDR through Wine's Wayland driver and download
/// DLSS, FSR 4 and XeSS; GE-Proton alone shows a PlayStation pad as an Xbox
/// one too; Valve's builds do neither.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    Ge,
    CachyOs,
    Valve,
    Other,
}

/// A Proton build, as Ectomatter found it installed.
#[derive(Clone, Debug)]
struct Build {
    id: String,
    name: String,
    path: String,
    runtime: Option<String>,
    family: Family,
}

fn builds(facts: &Value) -> Vec<Build> {
    facts["protons"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| Build {
            id: s(&b["id"]),
            name: b["name"].as_str().map_or_else(|| s(&b["id"]), String::from),
            path: s(&b["path"]),
            runtime: b["runtime"].as_str().map(String::from),
            // (Steam's own builds are Valve's; the others, by their names)
            family: if b["from_steam"] == true { Family::Valve } else { family_of_name(&format!("{} {}", s(&b["id"]), s(&b["name"]))) },
        })
        .collect()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// Who made a build, by its name alone (for one no longer installed).
fn family_of_name(id: &str) -> Family {
    let l = id.to_ascii_lowercase();
    if l.contains("cachyos") {
        Family::CachyOs
    } else if l.contains("ge-proton") || l.contains("proton-ge") || l.starts_with("ge") {
        Family::Ge
    } else if l.starts_with("proton_") {
        Family::Valve
    } else {
        Family::Other
    }
}

/// The build a game starts with: the one chosen, while it's installed; else
/// one installed by the same maker (Proton-CachyOS Latest for a CachyOS
/// build that's gone); else Every game's (`every`), Steam's default, GE-Proton, any.
fn pick<'a>(all: &'a [Build], want: &str, every: &str, default: &str) -> Option<&'a Build> {
    let family = family_of_name(want);
    all.iter()
        .find(|b| b.id == want)
        .or_else(|| (family != Family::Other).then(|| all.iter().find(|b| b.family == family)).flatten())
        .or_else(|| all.iter().find(|b| b.id == every))
        .or_else(|| all.iter().find(|b| b.id == default))
        .or_else(|| all.iter().find(|b| b.family == Family::Ge))
        .or_else(|| all.first())
}

/// Each setting's value as it starts, before any page chooses: Steam's own
/// Proton build, and what game-helper did for every game it ran (GameMode,
/// the CPU-core fix, GE's Xbox copy off), the rest off.
fn defaults(facts: &Value) -> BTreeMap<&'static str, Value> {
    // (a game not yet started through Ectomatter: the build Steam starts it with)
    let version = facts["game"]["steam"].as_str().or(facts["default"].as_str()).unwrap_or("");
    BTreeMap::from([
        ("version", json!(version)),
        ("hdr", json!("off")),
        ("gs", json!(false)),
        ("gssize", json!("main")),
        ("gshz", json!("main")),
        ("gsup", json!("off")),
        ("dlss", json!(false)),
        ("fsr4", json!(false)),
        ("xess", json!(false)),
        ("pad", json!("steam")),
        ("xbox", json!(false)),
        ("gamemode", json!(true)),
        ("mangohud", json!(false)),
        ("cap", json!("none")),
        ("cores", json!("gamemode")),
        ("log", json!(false)),
        ("wined3d", json!(false)),
        ("nofsync", json!(false)),
        ("nontsync", json!(false)),
        ("hidenv", json!(false)),
        ("env", json!({})),
        ("dll", json!("")),
        ("args", json!("")),
    ])
}

/// A page's value for a setting: its own (over Every game's, as Ectomatter
/// gives them), else the setting's default.
fn val<'a>(values: &'a Value, defs: &'a BTreeMap<&'static str, Value>, key: &str) -> &'a Value {
    match values.get(key) {
        Some(v) if !v.is_null() => v,
        _ => defs.get(key).unwrap_or(&Value::Null),
    }
}

fn on(values: &Value, defs: &BTreeMap<&'static str, Value>, key: &str) -> bool {
    val(values, defs, key).as_bool().unwrap_or(false)
}

fn word<'a>(values: &'a Value, defs: &'a BTreeMap<&'static str, Value>, key: &str) -> &'a str {
    val(values, defs, key).as_str().unwrap_or("")
}

fn opt(value: &str, label: &str) -> Value {
    json!({ "value": value, "label": label })
}

/// A choice drawn as a dropdown; without `menu`, as a switch of its options.
fn menu(options: Vec<Value>, default: &Value) -> Value {
    json!({ "type": "choice", "menu": true, "options": options, "default": default })
}

fn switch(options: Vec<Value>, default: &Value) -> Value {
    json!({ "type": "choice", "options": options, "default": default })
}

/// A checkbox: its words beside it, and whether it can be changed.
fn check(label: &str, default: &Value, disabled: bool) -> Value {
    json!({ "type": "bool", "label": label, "default": default, "disabled": disabled })
}

/// The frame cap's dropdown, as narrow as its words (the mock's).
fn cap_menu(default: &Value) -> Value {
    let mut m = menu(["none", "60", "120", "144", "165", "240"].iter().map(|c| opt(c, &if *c == "none" { "None".to_string() } else { format!("{c} fps") })).collect(), default);
    m["width"] = json!(220);
    m
}

fn row(label: &str, show: &[&str], note: &str) -> Value {
    json!({ "row": { "label": label, "show": show, "note": note } })
}

/// The game's prefix's size, as people say it.
fn size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{} MB", (bytes as f64 / 1e6).round() as u64)
    }
}

/// The section on a page (`for`: "game", "app" or "every"), for the page's
/// values as they are now (its own over Every game's) and what Ectomatter
/// knows: none on an app's page, since apps don't start through Proton.
fn describe(p: &Value) -> Value {
    let page = p["for"].as_str().unwrap_or("game");
    // (an app, and a game added by hand, a program of this computer's own, start without Proton)
    if page == "app" || p["facts"]["game"]["hand"] == true {
        return json!({ "section": null });
    }
    let every = page == "every";
    let facts = &p["facts"];
    let values = &p["values"];
    let defs = defaults(facts);
    let game = &facts["game"];
    let n = if every { "the game".to_string() } else { p["name"].as_str().unwrap_or("the game").to_string() };
    let all = builds(facts);
    let mut settings = serde_json::Map::new();
    let mut layout: Vec<Value> = Vec::new();
    // (a game Steam starts in its Linux version: no Proton, prefix or Wine for it)
    let linux = !every && game["native"] == true;
    let tool = if linux { "Ectomatter (Linux version)" } else { "Ectomatter" };
    // how the game starts
    if every {
        let (through, games) = (facts["through"][0].as_u64().unwrap_or(0), facts["through"][1].as_u64().unwrap_or(0));
        if games > 0 && through >= games {
            layout.push(json!({ "row": { "label": "Starts through", "status": { "tone": "good", "words": "Ectomatter, for every game" } } }));
        } else {
            layout.push(json!({ "row": { "label": "Starts through", "status": { "tone": if through > 0 { "good" } else { "quiet" }, "words": format!("Ectomatter, for {through} of {games} games") },
                "actions": [{ "id": "through-all", "label": "Start every game through Ectomatter", "does": "start-every-through" }],
                "note": "Steam has to be closed for this change. Ectomatter asks Steam to close and opens Steam again after." } }));
        }
    } else if game["through"] == true {
        layout.push(json!({ "row": { "label": "Starts through", "status": { "tone": "good", "words": "Ectomatter" }, "note": format!("Steam hands {n} to Ectomatter, so the settings below apply.") } }));
    } else {
        layout.push(json!({ "row": { "label": "Starts through", "status": { "tone": "quiet", "words": "Steam" },
            "actions": [{ "id": "through", "label": "Start through Ectomatter", "does": "start-through" }],
            "note": format!("Until then, the settings below don’t reach {n}. Steam has to be closed for this change, or choose {tool} in {n}’s Properties in Steam, under Compatibility.") } }));
    }
    if linux {
        return linux_section(p, settings, layout);
    }
    // Proton and the prefix
    let version = word(values, &defs, "version").to_string();
    let build = all.iter().find(|b| b.id == version);
    let own = values.get("version").and_then(Value::as_str).is_some_and(|v| !v.is_empty());
    let missing = !every && own && build.is_none();
    let mut options: Vec<Value> = all.iter().map(|b| opt(&b.id, &b.name)).collect();
    if build.is_none() && !version.is_empty() {
        options.push(json!({ "value": version, "label": format!("{version} (not installed)"), "disabled": true }));
    }
    let mut v = menu(options, &defs["version"]);
    if missing {
        v["warn"] = json!(true);
    }
    settings.insert("version".into(), v);
    layout.push(json!({ "sub": "Proton" }));
    let vname = build.map_or_else(|| version.clone(), |b| b.name.clone());
    let used = pick(&all, &version, p["every"]["version"].as_str().unwrap_or(""), facts["default"].as_str().unwrap_or(""));
    let uname = used.map_or_else(|| vname.clone(), |b| b.name.clone());
    layout.push(row("Version", &["version"], &if missing {
        format!("{vname} isn’t installed anymore. Until you choose a build, {n} starts with {uname}.")
    } else if every {
        "For games without a version of their own.".into()
    } else {
        String::new()
    }));
    if !every {
        let prefix = &game["prefix"];
        let made = prefix["made"] == true;
        let path = prefix["path"].as_str().unwrap_or("");
        let home = facts["home"].as_str().unwrap_or("");
        let shown = if !home.is_empty() && path.starts_with(home) { format!("~{}", &path[home.len()..]) } else { path.to_string() };
        layout.push(json!({ "row": { "label": "Prefix",
            "path": { "words": shown, "side": if made { size(prefix["bytes"].as_u64().unwrap_or(0)) } else { "Not made yet".into() } },
            "actions": [
                { "id": "open-prefix", "label": "Open folder", "glyph": "folder", "quiet": true, "disabled": !made, "does": "open-prefix" },
                { "id": "wine-configuration", "label": "Wine configuration", "quiet": true, "disabled": !made, "does": { "run-in-prefix": "winecfg" } },
                { "id": "winetricks", "label": "Winetricks", "quiet": true, "disabled": !made, "does": { "run-with-prefix": "winetricks" } },
                { "id": "run-in-prefix", "label": "Run a program in the prefix…", "quiet": true, "disabled": !made, "does": { "run-in-prefix": "pick" } },
            ],
            "note": format!("The Windows files {n} runs in. Some games keep their saves here.") } }));
        let backups = game["backups"].as_u64().unwrap_or(0);
        let kept = match backups {
            0 => "No backups yet.".to_string(),
            1 => "One backup so far.".to_string(),
            k => format!("{k} backups so far."),
        };
        layout.push(json!({ "row": { "label": "Backup",
            "actions": [{ "id": "back-up-prefix", "label": "Back up now", "disabled": !made, "does": "back-up-prefix" }, { "id": "reset-prefix", "label": "Reset the prefix", "disabled": !made, "does": "reset-prefix" }],
            "note": format!("Reset starts {n} with a fresh prefix. Ectomatter backs up the current one first, so the saves inside aren’t lost. {kept}") } }));
    }
    // display: what the build the game starts with can do (another, while its own is gone)
    let family = used.map_or(Family::Other, |b| b.family);
    let valve = family == Family::Valve;
    let hdr = word(values, &defs, "hdr").to_string();
    let mut hdr_opts = vec![opt("off", "Off"), opt("proton", "Proton"), opt("gamescope", "gamescope")];
    if valve {
        hdr_opts[1]["disabled"] = json!(true);
    }
    settings.insert("hdr".into(), switch(hdr_opts, &defs["hdr"]));
    layout.push(json!({ "sub": "Display" }));
    layout.push(row("HDR", &["hdr"], &if valve && hdr == "gamescope" {
        format!("{uname} can’t turn on HDR by itself, so HDR goes through gamescope. GE-Proton and Proton-CachyOS can.")
    } else if valve && hdr == "proton" {
        format!("{uname} can’t turn on HDR by itself, so {n} starts without HDR. Choose gamescope, or a GE-Proton or Proton-CachyOS build.")
    } else if valve {
        format!("{uname} can’t turn on HDR by itself. Choose gamescope for HDR with {uname}.")
    } else if hdr == "proton" {
        "Proton turns on HDR through its Wayland mode.".into()
    } else if hdr == "gamescope" {
        "gamescope shows the game in HDR, with any Proton build.".into()
    } else {
        String::new()
    }));
    let through_gamescope = hdr == "gamescope";
    let mut gs = check("Run the game in gamescope", &defs["gs"], through_gamescope);
    if through_gamescope {
        gs["shown"] = json!(true);
    }
    settings.insert("gs".into(), gs);
    let main = &facts["main"];
    let (mw, mh, mr) = (main["width"].as_u64().unwrap_or(0), main["height"].as_u64().unwrap_or(0), main["refresh"].as_u64().unwrap_or(0));
    let same_size = if mw > 0 { format!("Same as the main monitor ({mw} × {mh})") } else { "Same as the main monitor".into() };
    let same_rate = if mr > 0 { format!("Same as the main monitor ({mr} Hz)") } else { "Same as the main monitor".into() };
    settings.insert("gssize".into(), menu(vec![opt("main", &same_size), opt("2560x1440", "2560 × 1440"), opt("1920x1080", "1920 × 1080")], &defs["gssize"]));
    settings.insert("gshz".into(), menu(vec![opt("main", &same_rate), opt("165", "165 Hz"), opt("120", "120 Hz"), opt("60", "60 Hz")], &defs["gshz"]));
    settings.insert("gsup".into(), menu(vec![opt("off", "Off"), opt("fsr", "FSR"), opt("nis", "NIS"), opt("integer", "Whole pixels")], &defs["gsup"]));
    let gamescope_on = through_gamescope || on(values, &defs, "gs");
    let mut gs_row = row("gamescope", &["gs"], if through_gamescope {
        "On while HDR goes through gamescope. Upscaling renders the game smaller and scales the picture up, for more frames."
    } else {
        "gamescope gives the game a screen of its own, with its own size, upscaling and frame cap."
    });
    if gamescope_on {
        gs_row["row"]["nest"] = json!([{ "label": "Size", "show": "gssize" }, { "label": "Refresh rate", "show": "gshz" }, { "label": "Upscaling", "show": "gsup" }]);
    }
    layout.push(gs_row);
    for (k, label) in [("dlss", "DLSS"), ("fsr4", "FSR 4"), ("xess", "XeSS")] {
        settings.insert(k.into(), check(label, &defs[k], valve));
    }
    layout.push(row("Upgrades", &["dlss", "fsr4", "xess"], &if valve { format!("{uname} can’t download these. GE-Proton and Proton-CachyOS can.") } else { "Downloads the newest version of each into the game, for sharper upscaling.".into() }));
    // controllers
    settings.insert("pad".into(), switch(vec![opt("steam", "Steam Input"), opt("native", "Straight to the game")], &defs["pad"]));
    layout.push(json!({ "sub": "Controllers" }));
    layout.push(row("PlayStation controller", &["pad"], &if word(values, &defs, "pad") == "native" {
        format!("For games with their own DualSense support. Steam Input has to be off for {n} in Steam’s controller settings.")
    } else {
        "Steam turns the controller into the buttons the game expects.".into()
    }));
    let ge = family == Family::Ge;
    settings.insert("xbox".into(), check("Also show the controller as an Xbox controller", &defs["xbox"], !ge));
    layout.push(row("Xbox copy", &["xbox"], if ge { "For games that only take Xbox controllers. Some games then count two players." } else { "GE-Proton only." }));
    // performance
    settings.insert("gamemode".into(), check("Run with GameMode", &defs["gamemode"], false));
    settings.insert("mangohud".into(), check("Show the performance overlay", &defs["mangohud"], false));
    settings.insert("cap".into(), cap_menu(&defs["cap"]));
    let cores = facts["cores"].as_str().unwrap_or("").replace('-', "–").replace(',', ", ");
    let mut cores_menu = menu(vec![opt("all", "Every core"), opt("gamemode", &if cores.is_empty() { "Same as GameMode".to_string() } else { format!("Same as GameMode ({cores})") })], &defs["cores"]);
    cores_menu["width"] = json!(340);
    settings.insert("cores".into(), cores_menu);
    layout.push(json!({ "sub": "Performance" }));
    layout.push(row("GameMode", &["gamemode"], "GameMode keeps the CPU at full speed and on the cores with the extra cache."));
    layout.push(row("MangoHud", &["mangohud"], ""));
    layout.push(row("Frame cap", &["cap"], ""));
    layout.push(row("CPU cores", &["cores"], "Some games crash at launch unless Wine is told the same cores GameMode uses."));
    // folded until needed
    settings.insert("log".into(), check("Write a log while the game runs", &defs["log"], false));
    for (k, label) in [("wined3d", "Use WineD3D instead of DXVK"), ("nofsync", "Turn off fsync"), ("nontsync", "Turn off NTSync"), ("hidenv", "Hide the NVIDIA card from the game")] {
        settings.insert(k.into(), check(label, &defs[k], false));
    }
    let app = game["app"].as_u64().map(|a| a.to_string()).unwrap_or_default();
    let mut fallbacks = row("Fallbacks", &["wined3d", "nofsync", "nontsync", "hidenv"], "Try one at a time when a game won’t start.");
    fallbacks["row"]["stack"] = json!(true);
    layout.push(json!({ "fold": { "id": "trouble", "label": "Troubleshooting", "parts": [
        row("Proton log", &["log"], &if every { "Each game’s log goes in your home folder, named for the game’s Steam number.".to_string() } else { format!("Saved as steam-{app}.log in your home folder.") }),
        fallbacks,
    ] } }));
    let before = if every { "each game".to_string() } else { n.clone() };
    settings.insert("env".into(), json!({ "type": "pairs", "default": {}, "add": "Add a variable", "change": "Change the variable", "name": "Name", "value": "Value",
        "hints": ["PROTON_ENABLE_NVAPI", "1"], "note": format!("Ectomatter sets it before {before} starts.") }));
    settings.insert("dll".into(), json!({ "type": "text", "default": "", "none": "None", "hint": "dinput8=n,b" }));
    settings.insert("args".into(), json!({ "type": "text", "default": "", "none": "None", "hint": "-skipintro" }));
    layout.push(json!({ "fold": { "id": "adv", "label": "Advanced", "parts": [
        row("Environment variables", &["env"], "Each is set before the game starts."),
        row("DLL overrides", &["dll"], "For a game that needs its own copy of a Windows file, such as dinput8."),
        row("Game arguments", &["args"], "Added after the game’s own command."),
    ] } }));
    json!({ "section": { "label": "Game Configurator", "settings": settings, "layout": layout, "summary": summary(p, &defs, &all) } })
}

/// The rest of the section for a game Steam starts in its Linux version, as
/// the mock lays it out: no Proton build or prefix, HDR through gamescope
/// alone, gamescope, GameMode, MangoHud and a frame cap, and the game's
/// variables and arguments (Wine's own settings left out).
fn linux_section(p: &Value, mut settings: serde_json::Map<String, Value>, mut layout: Vec<Value>) -> Value {
    let facts = &p["facts"];
    let values = &p["values"];
    let defs = defaults(facts);
    let n = p["name"].as_str().unwrap_or("the game").to_string();
    layout.push(json!({ "sub": "Proton" }));
    layout.push(json!({ "row": { "label": "Version", "value": { "words": "Runs without Proton", "quiet": true }, "note": format!("{n} has a Linux version, so there’s no Proton build or prefix to set.") } }));
    let mut hdr_opts = vec![opt("off", "Off"), opt("proton", "Proton"), opt("gamescope", "gamescope")];
    hdr_opts[1]["disabled"] = json!(true);
    settings.insert("hdr".into(), switch(hdr_opts, &defs["hdr"]));
    layout.push(json!({ "sub": "Display" }));
    layout.push(row("HDR", &["hdr"], "Proton isn’t used, so HDR goes through gamescope."));
    let through_gamescope = word(values, &defs, "hdr") == "gamescope";
    let mut gs = check("Run the game in gamescope", &defs["gs"], through_gamescope);
    if through_gamescope {
        gs["shown"] = json!(true);
    }
    settings.insert("gs".into(), gs);
    let main = &facts["main"];
    let (mw, mh, mr) = (main["width"].as_u64().unwrap_or(0), main["height"].as_u64().unwrap_or(0), main["refresh"].as_u64().unwrap_or(0));
    let same_size = if mw > 0 { format!("Same as the main monitor ({mw} × {mh})") } else { "Same as the main monitor".into() };
    let same_rate = if mr > 0 { format!("Same as the main monitor ({mr} Hz)") } else { "Same as the main monitor".into() };
    settings.insert("gssize".into(), menu(vec![opt("main", &same_size), opt("2560x1440", "2560 × 1440"), opt("1920x1080", "1920 × 1080")], &defs["gssize"]));
    settings.insert("gshz".into(), menu(vec![opt("main", &same_rate), opt("165", "165 Hz"), opt("120", "120 Hz"), opt("60", "60 Hz")], &defs["gshz"]));
    settings.insert("gsup".into(), menu(vec![opt("off", "Off"), opt("fsr", "FSR"), opt("nis", "NIS"), opt("integer", "Whole pixels")], &defs["gsup"]));
    let mut gs_row = row("gamescope", &["gs"], if through_gamescope {
        "On while HDR goes through gamescope. Upscaling renders the game smaller and scales the picture up, for more frames."
    } else {
        "gamescope gives the game a screen of its own, with its own size, upscaling and frame cap."
    });
    if through_gamescope || on(values, &defs, "gs") {
        gs_row["row"]["nest"] = json!([{ "label": "Size", "show": "gssize" }, { "label": "Refresh rate", "show": "gshz" }, { "label": "Upscaling", "show": "gsup" }]);
    }
    layout.push(gs_row);
    settings.insert("gamemode".into(), check("Run with GameMode", &defs["gamemode"], false));
    settings.insert("mangohud".into(), check("Show the performance overlay", &defs["mangohud"], false));
    settings.insert("cap".into(), cap_menu(&defs["cap"]));
    layout.push(json!({ "sub": "Performance" }));
    layout.push(row("GameMode", &["gamemode"], "GameMode keeps the CPU at full speed and on the cores with the extra cache."));
    layout.push(row("MangoHud", &["mangohud"], ""));
    layout.push(row("Frame cap", &["cap"], ""));
    settings.insert("env".into(), json!({ "type": "pairs", "default": {}, "add": "Add a variable", "change": "Change the variable", "name": "Name", "value": "Value",
        "hints": ["PROTON_ENABLE_NVAPI", "1"], "note": format!("Ectomatter sets it before {n} starts.") }));
    settings.insert("args".into(), json!({ "type": "text", "default": "", "none": "None", "hint": "-skipintro" }));
    layout.push(json!({ "fold": { "id": "adv", "label": "Advanced", "parts": [
        row("Environment variables", &["env"], "Each is set before the game starts."),
        row("Game arguments", &["args"], "Added after the game’s own command."),
    ] } }));
    json!({ "section": { "label": "Game Configurator", "settings": settings, "layout": layout, "summary": summary(p, &defs, &[]) } })
}

/// What the section changes, in a few words, for the page's On this page:
/// on Every game's, what every game gets; on a game's, what it changes of
/// its own (`own`), none when it follows Every game's.
fn summary(p: &Value, defs: &BTreeMap<&'static str, Value>, all: &[Build]) -> String {
    let every = p["for"] == "every";
    let values = &p["values"];
    let own = &p["own"];
    let used = pick(all, word(values, defs, "version"), p["every"]["version"].as_str().unwrap_or(""), p["facts"]["default"].as_str().unwrap_or(""));
    let proton_hdr = used.is_some_and(|b| matches!(b.family, Family::Ge | Family::CachyOs));
    let mine = |k: &str| every || own.get(k).is_some_and(|v| !v.is_null());
    let mut out: Vec<String> = Vec::new();
    if mine("version") && p["facts"]["game"]["native"] != true {
        let v = word(values, defs, "version");
        out.push(all.iter().find(|b| b.id == v).map_or_else(|| "Proton build missing".to_string(), |b| b.name.clone()));
    }
    if mine("hdr") {
        match word(values, defs, "hdr") {
            "proton" if proton_hdr => out.push("HDR through Proton".into()),
            "proton" if !every => out.push("HDR off".into()),
            "gamescope" => out.push("HDR through gamescope".into()),
            _ if !every => out.push("HDR off".into()),
            _ => {}
        }
    }
    if mine("gs") && on(values, defs, "gs") && word(values, defs, "hdr") != "gamescope" {
        out.push("gamescope".into());
    }
    if mine("pad") && word(values, defs, "pad") == "native" {
        out.push("controller straight to the game".into());
    }
    for (k, on_words, off_words) in [("gamemode", "GameMode", "no GameMode"), ("mangohud", "MangoHud", "no MangoHud")] {
        if mine(k) {
            match (on(values, defs, k), every) {
                (true, _) => out.push(on_words.into()),
                (false, false) => out.push(off_words.into()),
                _ => {}
            }
        }
    }
    if mine("cores") && p["facts"]["game"]["native"] != true {
        match (word(values, defs, "cores"), every) {
            ("gamemode", _) => out.push("CPU cores".into()),
            (_, false) => out.push("every core".into()),
            _ => {}
        }
    }
    if mine("cap") && word(values, defs, "cap") != "none" {
        out.push(format!("{} fps cap", word(values, defs, "cap")));
    }
    let upgrades: Vec<&str> = [("dlss", "DLSS"), ("fsr4", "FSR 4"), ("xess", "XeSS")].into_iter().filter(|(k, _)| mine(k) && on(values, defs, k)).map(|(_, l)| l).collect();
    if !upgrades.is_empty() {
        out.push(format!("{} upgrade", upgrades.join(" and ")));
    }
    if !every {
        for (k, words) in [("xbox", "Xbox copy"), ("log", "Proton log"), ("env", "environment variables"), ("dll", "DLL overrides"), ("args", "game arguments")] {
            if mine(k) {
                out.push(words.into());
            }
        }
        if ["wined3d", "nofsync", "nontsync", "hidenv"].iter().any(|k| mine(k) && on(values, defs, k)) {
            out.push("a fallback".into());
        }
    }
    let n = out.len();
    let mut s = if n > 3 { format!("{}, and {} more", out[..2].join(", "), n - 2) } else { out.join(", ") };
    if let Some(f) = s.get(..1) {
        s = f.to_uppercase() + &s[1..];
    }
    s
}

/// Words split as a shell splits them: by spaces, but not inside quotes.
fn split(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (Vec::new(), String::new(), None::<char>, false);
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The CPU-core fix: the cores with the extra cache, as Wine is told them
/// (`WINE_CPU_TOPOLOGY`: how many, then which), from a list such as "0-7,16-23".
fn topology(list: &str) -> Option<String> {
    let mut cores: Vec<u32> = Vec::new();
    for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                if b < a {
                    return None;
                }
                cores.extend(a..=b);
            }
            None => cores.push(part.parse().ok()?),
        }
    }
    (!cores.is_empty()).then(|| format!("{}:{}", cores.len(), cores.iter().map(u32::to_string).collect::<Vec<_>>().join(",")))
}

/// How a game starts, for Ectomatter's launcher: the Proton build (its own,
/// else Every game's, else the default) and the runtime it runs in, the
/// environment set and unset, what wraps the game, outermost first, and the
/// game's own arguments.
fn launch(p: &Value) -> Result<Value, String> {
    let facts = &p["facts"];
    let values = &p["values"];
    let defs = defaults(facts);
    let all = builds(facts);
    let name = p["game"]["name"].as_str().unwrap_or("");
    if facts["game"]["native"] == true {
        return Ok(json!({ "recipe": linux_recipe(name, values, &defs, facts) }));
    }
    let build = pick(&all, word(values, &defs, "version"), p["every"]["version"].as_str().unwrap_or(""), facts["default"].as_str().unwrap_or("")).ok_or("No Proton build is installed.")?;
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut unset: Vec<String> = Vec::new();
    // (as game-helper set these: the Xbox copy only where a launch line in Steam hasn't
    // set it, the pad's ignore list added to what Steam gives)
    let mut env_default: BTreeMap<String, String> = BTreeMap::new();
    let mut env_append: BTreeMap<String, String> = BTreeMap::new();
    let can_proton_hdr = matches!(build.family, Family::Ge | Family::CachyOs);
    let hdr = word(values, &defs, "hdr");
    let native_pad = word(values, &defs, "pad") == "native";
    // HDR through Proton's Wayland mode, as -r set it
    if hdr == "proton" && can_proton_hdr {
        env.insert("PROTON_ENABLE_HDR".into(), "1".into());
        env.insert("PROTON_ENABLE_WAYLAND".into(), "1".into());
        if !native_pad {
            env.insert("PROTON_PREFER_SDL".into(), "1".into());
        }
    }
    // the pad straight to the game, as -c did: after HDR, so it has the last word
    if native_pad {
        unset.extend(["PROTON_PREFER_SDL", "PROTON_USE_SDL", "PROTON_DISABLE_HIDRAW"].map(String::from));
        env_append.insert("SDL_GAMECONTROLLER_IGNORE_DEVICES".into(), "0xbeef/0xdead".into());
    }
    // GE-Proton's Xbox copy of a PlayStation pad, off unless chosen
    if build.family == Family::Ge {
        env_default.insert("PROTON_SONY_AUTO_XINPUT".into(), if on(values, &defs, "xbox") { "1" } else { "0" }.into());
    }
    if word(values, &defs, "cores") == "gamemode" {
        if let Some(t) = facts["cores"].as_str().and_then(topology) {
            env.insert("WINE_CPU_TOPOLOGY".into(), t);
        }
    }
    if can_proton_hdr {
        for (k, var) in [("dlss", "PROTON_DLSS_UPGRADE"), ("fsr4", "PROTON_FSR4_UPGRADE"), ("xess", "PROTON_XESS_UPGRADE")] {
            if on(values, &defs, k) {
                env.insert(var.into(), "1".into());
            }
        }
    }
    for (k, var) in [("log", "PROTON_LOG"), ("wined3d", "PROTON_USE_WINED3D"), ("nofsync", "PROTON_NO_FSYNC"), ("nontsync", "PROTON_NO_NTSYNC"), ("hidenv", "PROTON_HIDE_NVIDIA_GPU")] {
        if on(values, &defs, k) {
            env.insert(var.into(), "1".into());
        }
    }
    let dll = word(values, &defs, "dll").trim();
    if !dll.is_empty() {
        env.insert("WINEDLLOVERRIDES".into(), dll.into());
    }
    // what wraps the game: gamescope outermost, GameMode inside it (gamescope
    // drops what GameMode loads into the game, so it must come after), then MangoHud
    let gamescope = hdr == "gamescope" || on(values, &defs, "gs");
    let cap = word(values, &defs, "cap");
    let cap: Option<u64> = (cap != "none").then(|| cap.parse().ok()).flatten();
    let mut wrap: Vec<Vec<String>> = Vec::new();
    if gamescope {
        let (g, hdr_out) = self::gamescope(values, &defs, facts, cap);
        if hdr_out {
            env.insert("DXVK_HDR".into(), "1".into());
        }
        env.insert("ENABLE_GAMESCOPE_WSI".into(), "1".into());
        wrap.push(g);
    } else if let Some(c) = cap {
        env.insert("DXVK_FRAME_RATE".into(), c.to_string());
        env.insert("VKD3D_FRAME_RATE".into(), c.to_string());
    }
    if on(values, &defs, "gamemode") {
        wrap.push(vec!["gamemoderun".into()]);
    }
    if on(values, &defs, "mangohud") && !gamescope {
        wrap.push(vec!["mangohud".into()]);
    }
    // the person's own environment last, over what the settings set
    for (k, v) in val(values, &defs, "env").as_object().into_iter().flatten() {
        if let Some(v) = v.as_str() {
            env.insert(k.clone(), v.to_string());
            unset.retain(|u| u != k);
            env_default.remove(k);
            env_append.remove(k);
        }
    }
    let args = split(word(values, &defs, "args"));
    // (the builds to start it with instead, should this one be gone by then, as it picks)
    let (want, every, default) = (word(values, &defs, "version"), p["every"]["version"].as_str().unwrap_or(""), facts["default"].as_str().unwrap_or(""));
    let mut rest: Vec<Build> = all.iter().filter(|b| b.path != build.path).cloned().collect();
    let mut instead: Vec<String> = Vec::new();
    while let Some(b) = pick(&rest, want, every, default).cloned() {
        rest.retain(|r| r.path != b.path);
        instead.push(b.path);
    }
    Ok(json!({ "recipe": { "name": name, "proton": build.path, "instead": instead, "runtime": build.runtime, "env": env, "env_default": env_default, "env_append": env_append, "unset": unset, "wrap": wrap, "args": args } }))
}

/// gamescope as a game's start runs it: at the main monitor's size and rate
/// unless chosen otherwise, the game drawn smaller to upscale, HDR where it
/// goes through gamescope and the monitor is in HDR, SDR shown in HDR at
/// game-helper's brightness, MangoHud as gamescope's own; and the frame cap
/// as its rate. Whether HDR goes out, for the variables that carry it.
fn gamescope(values: &Value, defs: &BTreeMap<&'static str, Value>, facts: &Value, cap: Option<u64>) -> (Vec<String>, bool) {
    let hdr = word(values, defs, "hdr");
    let main = &facts["main"];
    let (mw, mh, mr) = (main["width"].as_u64().unwrap_or(1920), main["height"].as_u64().unwrap_or(1080), main["refresh"].as_u64().unwrap_or(60));
    let (ow, oh) = match word(values, defs, "gssize") {
        "2560x1440" => (2560, 1440),
        "1920x1080" => (1920, 1080),
        _ => (mw, mh),
    };
    let rate = match word(values, defs, "gshz") {
        "main" => mr,
        r => r.parse().unwrap_or(mr),
    };
    let up = word(values, defs, "gsup");
    // (upscaling draws the game smaller: FSR and NIS at their Quality size,
    // whole pixels at half)
    let (gw, gh) = match up {
        "fsr" | "nis" => ((ow as f64 / 1.3).round() as u64, (oh as f64 / 1.3).round() as u64),
        "integer" => (ow / 2, oh / 2),
        _ => (ow, oh),
    };
    let mut g: Vec<String> = ["gamescope", "-W", &ow.to_string(), "-H", &oh.to_string(), "-w", &gw.to_string(), "-h", &gh.to_string(), "-r", &cap.unwrap_or(rate).to_string(), "-f"].map(String::from).to_vec();
    match up {
        "fsr" => g.extend(["-F", "fsr"].map(String::from)),
        "nis" => g.extend(["-F", "nis"].map(String::from)),
        "integer" => g.extend(["-S", "integer"].map(String::from)),
        _ => {}
    }
    let hdr_out = hdr == "gamescope" && main["hdr"] == true;
    if hdr_out {
        g.push("--hdr-enabled".into());
    }
    // (SDR shown in HDR at game-helper's brightness, as its config had it)
    g.extend(["--hdr-itm-enabled", "--hdr-itm-sdr-nits", "203", "--hdr-itm-target-nits", "1000"].map(String::from));
    if on(values, defs, "mangohud") {
        g.push("--mangoapp".into());
    }
    g.push("--".into());
    (g, hdr_out)
}

/// A game's Linux version's start: no Proton, in the Steam Linux Runtime
/// Steam would start it in; gamescope, GameMode and MangoHud round it as
/// for any game, a frame cap without gamescope through MangoHud's limiter.
fn linux_recipe(name: &str, values: &Value, defs: &BTreeMap<&'static str, Value>, facts: &Value) -> Value {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let gs = word(values, defs, "hdr") == "gamescope" || on(values, defs, "gs");
    let cap = word(values, defs, "cap");
    let cap: Option<u64> = (cap != "none").then(|| cap.parse().ok()).flatten();
    let mut wrap: Vec<Vec<String>> = Vec::new();
    if gs {
        let (g, _) = gamescope(values, defs, facts, cap);
        env.insert("ENABLE_GAMESCOPE_WSI".into(), "1".into());
        wrap.push(g);
    }
    if on(values, defs, "gamemode") {
        wrap.push(vec!["gamemoderun".into()]);
    }
    let overlay = on(values, defs, "mangohud");
    if !gs && (overlay || cap.is_some()) {
        if let Some(c) = cap {
            env.insert("MANGOHUD_CONFIG".into(), if overlay { format!("fps_limit={c}") } else { format!("fps_limit={c},no_display") });
        }
        wrap.push(vec!["mangohud".into()]);
    }
    for (k, v) in val(values, defs, "env").as_object().into_iter().flatten() {
        if let Some(v) = v.as_str() {
            env.insert(k.clone(), v.to_string());
        }
    }
    json!({ "name": name, "native": true, "runtime": facts["game"]["runtime"], "env": env, "unset": [], "wrap": wrap, "args": split(word(values, defs, "args")) })
}

/// What it keeps for a game about to start through Ectomatter (game/through):
/// the Proton build Steam started it with, as its own, where Every game's is
/// another and the game has none of its own. A Linux version keeps nothing.
fn through(p: &Value) -> Value {
    let facts = &p["facts"];
    let steam = facts["game"]["steam"].as_str().unwrap_or("");
    let every = p["every"]["version"].as_str().filter(|v| !v.is_empty()).or(facts["default"].as_str()).unwrap_or("");
    let own = p["own"]["version"].as_str().is_some_and(|v| !v.is_empty());
    if steam.is_empty() || steam == every || own || facts["game"]["native"] == true {
        return json!({ "keep": {} });
    }
    json!({ "keep": { "version": steam } })
}

fn answer(method: &str, p: &Value) -> Result<Value, String> {
    match method {
        "initialize" => ectomatter_protocol::meet(p, "Game Configurator", env!("CARGO_PKG_VERSION")),
        "game/describe" => Ok(describe(p)),
        // (it changes nothing as a game starts: how the game starts is its recipe, game/launch)
        "game/changes" => Ok(json!({ "changes": [] })),
        "game/launch" => launch(p),
        "game/through" => Ok(through(p)),
        "shutdown" => Ok(Value::Null),
        _ => Err(format!("The Game Configurator doesn’t answer {method}.")),
    }
}

#[cfg(target_arch = "wasm32")]
struct Plugin;

#[cfg(target_arch = "wasm32")]
impl Guest for Plugin {
    fn call(method: String, params: String) -> Result<String, String> {
        let p: Value = if params.is_empty() { Value::Null } else { serde_json::from_str(&params).map_err(|e| format!("{method}: {e}"))? };
        answer(&method, &p).map(|v| v.to_string())
    }

    fn timer(_tag: u32) {}
}

#[cfg(target_arch = "wasm32")]
export!(Plugin);

#[cfg(test)]
mod tests {
    use super::*;

    /// What Ectomatter knows on a made-up computer: GE-Proton, Proton-CachyOS
    /// and Valve's Hotfix installed, the 3440 × 1440 OLED at 240 Hz with HDR,
    /// and an X3D processor's V-Cache cores.
    fn facts() -> Value {
        json!({
            "default": "Proton-GE Latest",
            "home": "/home/someone",
            "protons": [
                { "id": "Proton-GE Latest", "name": "Proton-GE Latest", "path": "/s/compatibilitytools.d/Proton-GE Latest", "runtime": "/s/common/SteamLinuxRuntime_4" },
                { "id": "Proton-CachyOS Latest", "name": "Proton-CachyOS Latest", "path": "/s/compatibilitytools.d/Proton-CachyOS Latest", "runtime": "/s/common/SteamLinuxRuntime_4" },
                { "id": "proton_hotfix", "name": "Proton Hotfix", "path": "/l/common/Proton Hotfix", "runtime": "/s/common/SteamLinuxRuntime_4", "from_steam": true },
            ],
            "main": { "width": 3440, "height": 1440, "refresh": 240, "hdr": true },
            "cores": "0-7,16-23",
            "game": { "id": "steam_app_1808500", "name": "ARC Raiders", "app": 1808500, "native": false, "through": true, "prefix": { "path": "/home/someone/.local/share/Steam/steamapps/compatdata/1808500", "bytes": 662_000_000u64, "made": true }, "backups": 0 },
        })
    }

    fn recipe(values: Value) -> Value {
        launch(&json!({ "game": { "id": "steam_app_1808500", "name": "ARC Raiders" }, "values": values, "facts": facts() })).unwrap()["recipe"].clone()
    }

    /// Every game's defaults do what game-helper did for every game it ran:
    /// GameMode, the CPU-core fix, and GE-Proton's Xbox copy off.
    #[test]
    fn every_game_starts_as_game_helper_started_it() {
        let r = recipe(json!({}));
        assert_eq!(r["proton"], "/s/compatibilitytools.d/Proton-GE Latest");
        assert_eq!(r["runtime"], "/s/common/SteamLinuxRuntime_4");
        assert_eq!(r["env"]["WINE_CPU_TOPOLOGY"], "16:0,1,2,3,4,5,6,7,16,17,18,19,20,21,22,23");
        assert_eq!(r["env_default"]["PROTON_SONY_AUTO_XINPUT"], "0", "unless a launch line in Steam sets it");
        assert_eq!(r["wrap"], json!([["gamemoderun"]]));
        assert!(r["env"].get("PROTON_ENABLE_WAYLAND").is_none());
    }

    /// -r, -c and -x as game-helper set them: Proton's Wayland HDR, then the
    /// pad straight to the game with the last word on SDL, then the Xbox copy.
    #[test]
    fn game_helpers_flags_are_carried_over() {
        let hdr = recipe(json!({ "hdr": "proton" }));
        assert_eq!((hdr["env"]["PROTON_ENABLE_HDR"].as_str(), hdr["env"]["PROTON_ENABLE_WAYLAND"].as_str(), hdr["env"]["PROTON_PREFER_SDL"].as_str()), (Some("1"), Some("1"), Some("1")));
        let pad = recipe(json!({ "hdr": "proton", "pad": "native", "xbox": true }));
        assert!(pad["env"].get("PROTON_PREFER_SDL").is_none(), "native pad: no SDL preference");
        assert_eq!(pad["unset"], json!(["PROTON_PREFER_SDL", "PROTON_USE_SDL", "PROTON_DISABLE_HIDRAW"]));
        assert_eq!(pad["env_append"]["SDL_GAMECONTROLLER_IGNORE_DEVICES"], "0xbeef/0xdead", "added to Steam's list");
        assert_eq!(pad["env_default"]["PROTON_SONY_AUTO_XINPUT"], "1");
        // Valve's Hotfix can't do Proton's HDR, nor the upgrades
        let valve = recipe(json!({ "version": "proton_hotfix", "hdr": "proton", "dlss": true }));
        assert!(valve["env"].get("PROTON_ENABLE_WAYLAND").is_none() && valve["env"].get("PROTON_DLSS_UPGRADE").is_none());
        assert!(valve["env_default"].get("PROTON_SONY_AUTO_XINPUT").is_none(), "GE-Proton's alone");
    }

    /// ARC Raiders' -g: gamescope at the main monitor's size and rate, in HDR
    /// with game-helper's tone mapping, GameMode inside it; a frame cap is
    /// gamescope's rate when it runs, DXVK's and VKD3D's otherwise.
    #[test]
    fn gamescope_wraps_the_game_with_gamemode_inside() {
        let r = recipe(json!({ "hdr": "gamescope", "mangohud": true }));
        let g: Vec<String> = serde_json::from_value(r["wrap"][0].clone()).unwrap();
        assert_eq!(g[..13].join(" "), "gamescope -W 3440 -H 1440 -w 3440 -h 1440 -r 240 -f --hdr-enabled");
        assert!(g.ends_with(&["--mangoapp".to_string(), "--".into()]), "{g:?}");
        assert_eq!(r["wrap"][1], json!(["gamemoderun"]));
        assert_eq!(r["wrap"].as_array().unwrap().len(), 2, "MangoHud is gamescope's own under it");
        assert_eq!((r["env"]["ENABLE_GAMESCOPE_WSI"].as_str(), r["env"]["DXVK_HDR"].as_str()), (Some("1"), Some("1")));
        let fsr = recipe(json!({ "gs": true, "gsup": "fsr", "cap": "120" }));
        let g: Vec<String> = serde_json::from_value(fsr["wrap"][0].clone()).unwrap();
        assert_eq!(g[..14].join(" "), "gamescope -W 3440 -H 1440 -w 2646 -h 1108 -r 120 -f -F fsr");
        assert!(!g.contains(&"--hdr-enabled".to_string()), "no HDR asked for");
        let capped = recipe(json!({ "cap": "144" }));
        assert_eq!((capped["env"]["DXVK_FRAME_RATE"].as_str(), capped["env"]["VKD3D_FRAME_RATE"].as_str()), (Some("144"), Some("144")));
    }

    /// The Advanced fold: the person's own variables over the settings', DLL
    /// overrides, and the game's arguments split as a shell would split them.
    #[test]
    fn advanced_values_reach_the_recipe() {
        let r = recipe(json!({ "env": { "PROTON_ENABLE_NVAPI": "1", "PROTON_SONY_AUTO_XINPUT": "1" }, "dll": "DWrite.dll=n,b", "args": "-nosplash \"--skip launcher\"" }));
        assert_eq!(r["env"]["PROTON_ENABLE_NVAPI"], "1");
        assert_eq!(r["env"]["PROTON_SONY_AUTO_XINPUT"], "1", "the person's own wins");
        assert!(r["env_default"].get("PROTON_SONY_AUTO_XINPUT").is_none());
        assert_eq!(r["env"]["WINEDLLOVERRIDES"], "DWrite.dll=n,b");
        assert_eq!(r["args"], json!(["-nosplash", "--skip launcher"]));
    }

    /// A build that's gone: the same maker's in its place (Proton-CachyOS
    /// Latest for a CachyOS build), else Every game's; its page says which.
    #[test]
    fn a_missing_build_falls_back_and_says_so() {
        let r = recipe(json!({ "version": "proton-cachyos-10.0-20260420-slr-x86_64" }));
        assert_eq!(r["proton"], "/s/compatibilitytools.d/Proton-CachyOS Latest");
        let gone = launch(&json!({ "game": { "id": "steam_app_1", "name": "A" }, "values": { "version": "some-build-gone" }, "every": { "version": "proton_hotfix" }, "facts": facts() })).unwrap();
        assert_eq!(gone["recipe"]["proton"], "/l/common/Proton Hotfix", "Every game's, for a build of no known maker");
        let d = describe(&json!({ "for": "game", "name": "DOOM: The Dark Ages", "values": { "version": "proton-cachyos-10.0-20260420-slr-x86_64" }, "facts": facts() }));
        let s = &d["section"];
        assert_eq!(s["settings"]["version"]["warn"], true);
        let text = s["layout"].to_string();
        assert!(text.contains("isn’t installed anymore. Until you choose a build, DOOM: The Dark Ages starts with Proton-CachyOS Latest."), "{text}");
    }

    /// HDR's note on a Valve build says what happens: through gamescope, or
    /// none where Proton's HDR is chosen, which the build can't do.
    #[test]
    fn hdr_on_a_valve_build_says_what_happens() {
        let note = |hdr: &str| {
            let d = describe(&json!({ "for": "game", "name": "Eternal Strands", "values": { "version": "proton_hotfix", "hdr": hdr }, "own": { "hdr": hdr }, "facts": facts() }));
            let layout = d["section"]["layout"].as_array().unwrap().clone();
            (layout.iter().find(|p| p["row"]["label"] == "HDR").unwrap()["row"]["note"].as_str().unwrap().to_string(), d["section"]["summary"].as_str().unwrap().to_string())
        };
        assert_eq!(note("proton").0, "Proton Hotfix can’t turn on HDR by itself, so Eternal Strands starts without HDR. Choose gamescope, or a GE-Proton or Proton-CachyOS build.");
        assert!(note("proton").1.contains("HDR off"), "On this page says so too");
        assert!(note("gamescope").0.contains("so HDR goes through gamescope"));
        assert_eq!(note("off").0, "Proton Hotfix can’t turn on HDR by itself. Choose gamescope for HDR with Proton Hotfix.");
    }

    /// The section as the mock lays it out: how the game starts, Proton and
    /// the prefix, display, controllers, performance, then the two folds; on
    /// an app's page, none.
    #[test]
    fn the_section_follows_the_mock() {
        let d = describe(&json!({ "for": "game", "name": "ARC Raiders", "values": { "hdr": "gamescope" }, "facts": facts() }));
        let layout = d["section"]["layout"].as_array().unwrap();
        let heads: Vec<String> = layout.iter().map(|p| p["row"]["label"].as_str().or(p["sub"].as_str()).or(p["fold"]["label"].as_str()).unwrap_or("?").to_string()).collect();
        assert_eq!(heads, ["Starts through", "Proton", "Version", "Prefix", "Backup", "Display", "HDR", "gamescope", "Upgrades", "Controllers", "PlayStation controller", "Xbox copy", "Performance", "GameMode", "MangoHud", "Frame cap", "CPU cores", "Troubleshooting", "Advanced"]);
        let s = &d["section"]["settings"];
        assert_eq!((s["gs"]["disabled"].as_bool(), s["gs"]["shown"].as_bool()), (Some(true), Some(true)), "gamescope held on while HDR goes through it");
        let prefix = &layout[3]["row"]["path"];
        assert_eq!((prefix["words"].as_str(), prefix["side"].as_str()), (Some("~/.local/share/Steam/steamapps/compatdata/1808500"), Some("662 MB")));
        assert!(describe(&json!({ "for": "app", "name": "Steam", "values": {}, "facts": facts() }))["section"].is_null());
        let every = describe(&json!({ "for": "every", "name": "", "values": {}, "facts": { "through": [17, 39], "default": "Proton-GE Latest", "protons": facts()["protons"] } }));
        assert!(every["section"]["layout"][0].to_string().contains("Ectomatter, for 17 of 39 games"));
        // On this page: what every game gets, as the mock says it; a game's own changes alone
        assert_eq!(every["section"]["summary"], "Proton-GE Latest, GameMode, CPU cores");
        let own = describe(&json!({ "for": "game", "name": "ARC Raiders", "values": { "version": "proton_hotfix", "hdr": "gamescope" }, "own": { "version": "proton_hotfix", "hdr": "gamescope" }, "facts": facts() }));
        assert_eq!(own["section"]["summary"], "Proton Hotfix, HDR through gamescope");
        let same = describe(&json!({ "for": "game", "name": "ARC Raiders", "values": {}, "own": {}, "facts": facts() }));
        assert_eq!(same["section"]["summary"], "");
        // a game Steam still starts, with the build Steam has set for it
        let mut f = facts();
        f["game"]["through"] = json!(false);
        f["game"]["steam"] = json!("proton_hotfix");
        let s = describe(&json!({ "for": "game", "name": "ARC Raiders", "values": {}, "facts": f }));
        assert_eq!(s["section"]["settings"]["version"]["default"], "proton_hotfix");
        assert!(describe(&json!({ "for": "game", "name": "Doom", "values": {}, "facts": { "game": { "hand": true } } }))["section"].is_null(), "a game added by hand starts without Proton");
    }

    /// A game Steam starts in its Linux version, as Counter-Strike 2 is: its
    /// section without Proton, its prefix or Wine's settings, and a recipe
    /// with no Proton, in the runtime Steam would start it in.
    #[test]
    fn a_linux_version_starts_without_proton() {
        let mut f = facts();
        f["game"] = json!({ "id": "steam_app_730", "name": "Counter-Strike 2", "app": 730, "native": true, "through": false, "runtime": "/s/common/SteamLinuxRuntime_sniper" });
        let d = describe(&json!({ "for": "game", "name": "Counter-Strike 2", "values": {}, "facts": f.clone() }));
        let layout = d["section"]["layout"].as_array().unwrap();
        let heads: Vec<String> = layout.iter().map(|p| p["row"]["label"].as_str().or(p["sub"].as_str()).or(p["fold"]["label"].as_str()).unwrap_or("?").to_string()).collect();
        assert_eq!(heads, ["Starts through", "Proton", "Version", "Display", "HDR", "gamescope", "Performance", "GameMode", "MangoHud", "Frame cap", "Advanced"]);
        assert!(layout[0].to_string().contains("choose Ectomatter (Linux version) in Counter-Strike 2’s Properties"));
        assert_eq!(layout[2]["row"]["value"]["words"], "Runs without Proton");
        assert_eq!(d["section"]["settings"]["hdr"]["options"][1]["disabled"], true, "HDR through gamescope alone");
        let r = launch(&json!({ "game": { "id": "steam_app_730", "name": "Counter-Strike 2" }, "values": { "hdr": "gamescope", "cap": "144" }, "facts": f.clone() })).unwrap()["recipe"].clone();
        assert_eq!((r["native"].as_bool(), r["runtime"].as_str()), (Some(true), Some("/s/common/SteamLinuxRuntime_sniper")));
        assert!(r.get("proton").is_none() && r["env"].get("WINE_CPU_TOPOLOGY").is_none() && r["env"].get("DXVK_HDR").is_none());
        let g: Vec<String> = serde_json::from_value(r["wrap"][0].clone()).unwrap();
        assert_eq!(g[..13].join(" "), "gamescope -W 3440 -H 1440 -w 3440 -h 1440 -r 144 -f --hdr-enabled");
        // a frame cap without gamescope: MangoHud's limiter, its overlay hidden
        let r = launch(&json!({ "game": { "id": "steam_app_730", "name": "Counter-Strike 2" }, "values": { "cap": "120" }, "facts": f })).unwrap()["recipe"].clone();
        assert_eq!(r["env"]["MANGOHUD_CONFIG"], "fps_limit=120,no_display");
        assert_eq!(r["wrap"], json!([["gamemoderun"], ["mangohud"]]));
    }

    /// Asked what a game's start changes, as Ectomatter asks every plugin with
    /// a game section: nothing, its part being the recipe.
    #[test]
    fn a_games_start_changes_nothing_else() {
        assert_eq!(answer("game/changes", &json!({ "game": { "id": "app:org.kde.konsole", "name": "Konsole", "kind": "app" }, "values": {} })).unwrap(), json!({ "changes": [] }));
    }

    /// A game about to start through Ectomatter keeps the build Steam started
    /// it with, unless that's Every game's, it has its own, or it's a Linux
    /// version.
    #[test]
    fn a_game_moved_over_keeps_its_build() {
        let p = |steam: &str, own: Value, native: bool| json!({ "game": { "id": "steam_app_1808500" }, "own": own, "every": {}, "facts": { "default": "Proton-GE Latest", "game": { "steam": steam, "native": native } } });
        let keep = |p: Value| answer("game/through", &p).unwrap()["keep"].clone();
        assert_eq!(keep(p("proton_hotfix", json!({}), false)), json!({ "version": "proton_hotfix" }));
        assert_eq!(keep(p("Proton-GE Latest", json!({}), false)), json!({}), "Every game's already");
        assert_eq!(keep(p("proton_hotfix", json!({ "version": "Proton-CachyOS Latest" }), false)), json!({}), "its own kept");
        assert_eq!(keep(p("proton_hotfix", json!({}), true)), json!({}), "a Linux version");
    }

    #[test]
    fn the_v_cache_cores_are_told_to_wine() {
        assert_eq!(topology("0-7,16-23").as_deref(), Some("16:0,1,2,3,4,5,6,7,16,17,18,19,20,21,22,23"));
        assert_eq!(topology("3"), Some("1:3".into()));
        assert_eq!(topology("7-1"), None);
    }
}
