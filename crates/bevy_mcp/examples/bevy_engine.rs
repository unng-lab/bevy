//! Standalone Codex server for the engine workspace and a minimal headless App.
use bevy_app::App;
use bevy_ecs::schedule::Schedules;
use bevy_mcp::{json, tool, StdioPlugin, Value};
use std::sync::OnceLock;

static PACKAGES: OnceLock<Vec<Value>> = OnceLock::new();

fn packages() -> &'static [Value] {
    PACKAGES.get().expect("metadata loaded before starting")
}

fn tools() -> Vec<Value> {
    let names = packages().iter().map(|p| &p["name"]).collect::<Vec<_>>();
    vec![
        tool(
            "bevy_crates",
            "List crates in the installed engine checkout.",
            json!({}),
            &[],
        ),
        tool(
            "bevy_crate",
            "Inspect a workspace crate, its features, local dependencies and source paths.",
            json!({"name":{"type":"string","enum":names}}),
            &["name"],
        ),
        tool(
            "bevy_examples",
            "List engine examples, source files and required features. Offset starts at zero.",
            json!({"offset":{"type":"integer","minimum":0,"maximum":100000}}),
            &[],
        ),
        tool(
            "bevy_world",
            "Inspect ECS in this isolated minimal Bevy App.",
            json!({}),
            &[],
        ),
        tool(
            "bevy_schedules",
            "List schedules and system counts in this isolated App.",
            json!({}),
            &[],
        ),
        tool(
            "bevy_update",
            "Run update cycles on this isolated minimal App, then inspect its world.",
            json!({"count":{"type":"integer","minimum":1,"maximum":100}}),
            &["count"],
        ),
    ]
}

fn call(app: &mut App, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "bevy_crates" => Ok(json!(packages()
            .iter()
            .map(|p| &p["name"])
            .collect::<Vec<_>>())),
        "bevy_crate" => {
            let p = packages()
                .iter()
                .find(|p| p["name"] == args["name"])
                .ok_or("Unknown crate")?;
            let deps = p["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| !d["path"].is_null())
                .map(|d| &d["name"])
                .collect::<Vec<_>>();
            Ok(
                json!({"name":p["name"],"version":p["version"],"description":p["description"],
                "manifest":p["manifest_path"],"features":p["features"],"local_dependencies":deps,
                "library":p["targets"].as_array().unwrap().iter().find(|t| t["kind"][0]=="lib").map(|t| &t["src_path"])}),
            )
        }
        "bevy_examples" => {
            let offset = args["offset"].as_u64().unwrap_or(0) as usize;
            let examples = packages()
                .iter()
                .flat_map(|p| p["targets"].as_array().unwrap())
                .filter(|t| t["kind"][0] == "example")
                .collect::<Vec<_>>();
            let page = examples
                .iter()
                .skip(offset)
                .take(30)
                .map(|t| {
                    json!({
                        "name":t["name"],"path":t["src_path"],"features":t["required-features"]
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({"total":examples.len(),"offset":offset,"examples":page}))
        }
        "bevy_world" | "bevy_update" => {
            if name == "bevy_update" {
                for _ in 0..args["count"].as_u64().ok_or("Missing count")? {
                    app.update();
                }
            }
            let w = app.world();
            let components = w
                .components()
                .iter_registered()
                .map(|(_, c)| c.name().to_string())
                .collect::<Vec<_>>();
            let resources = w
                .iter_resources()
                .map(|(_, r, _)| r.name().to_string())
                .collect::<Vec<_>>();
            Ok(
                json!({"entities":w.entities().count_spawned(),"archetypes":w.archetypes().len(),
                "registered_types":components,"resources":resources}),
            )
        }
        "bevy_schedules" => {
            let schedules = app
                .world()
                .resource::<Schedules>()
                .iter()
                .map(|(label, s)| (format!("{label:?}"), s.systems_len()))
                .collect::<std::collections::BTreeMap<_, _>>();
            Ok(json!(schedules))
        }
        _ => Err("Unknown engine tool".into()),
    }
}

fn main() -> bevy_app::AppExit {
    let path = std::env::args_os()
        .nth(1)
        .expect("Pass the cargo metadata JSON path");
    let metadata: Value =
        serde_json::from_slice(&std::fs::read(path).expect("Read cargo metadata"))
            .expect("Parse cargo metadata");
    let mut packages = metadata["packages"].as_array().unwrap().clone();
    packages.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    PACKAGES.set(packages).unwrap();
    App::new()
        .add_plugins(StdioPlugin {
            name: "bevy-engine",
            version: env!("CARGO_PKG_VERSION"),
            tools,
            call,
        })
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_app::Update;
    use bevy_ecs::prelude::*;

    #[derive(Resource, Default)]
    struct Counter(u32);

    #[test]
    fn world_queries_do_not_tick_and_updates_run_the_requested_count() {
        let mut app = App::new();
        app.init_resource::<Counter>()
            .add_systems(Update, |mut ticks: ResMut<Counter>| ticks.0 += 1);
        let schedules = call(&mut app, "bevy_schedules", &json!({})).unwrap();
        assert_eq!(schedules["Update"], 1);
        let world = call(&mut app, "bevy_world", &json!({})).unwrap();
        assert!(world["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.as_str().unwrap().ends_with("::Counter")));
        assert_eq!(app.world().resource::<Counter>().0, 0);
        call(&mut app, "bevy_update", &json!({"count":3})).unwrap();
        assert_eq!(app.world().resource::<Counter>().0, 3);
    }

    #[test]
    fn catalog_resolves_crates_and_pages_examples() {
        PACKAGES
            .set(vec![json!({
                "name":"demo", "dependencies":[{"name":"local","path":"src"}],
                "targets":[{"kind":["lib"],"src_path":"src/lib.rs"},
                           {"kind":["example"],"name":"test","src_path":"examples/test.rs"}]
            })])
            .unwrap();
        let mut app = App::new();
        let info = call(&mut app, "bevy_crate", &json!({"name":"demo"})).unwrap();
        assert_eq!(info["local_dependencies"], json!(["local"]));
        assert_eq!(info["library"], "src/lib.rs");
        let page = call(&mut app, "bevy_examples", &json!({"offset":1})).unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["examples"], json!([]));
    }
}
