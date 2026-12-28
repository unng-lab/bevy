use crate::{json, tool, Value};
use bevy_app::App;
use bevy_ecs::schedule::Schedules;

pub fn requested() -> bool {
    static REQUESTED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::args_os().skip(1).any(|arg| arg == "--mcp"));
    *REQUESTED
}
pub fn inspection_tools() -> Vec<Value> {
    vec![
        tool(
            "bevy_world",
            "Inspect the ECS world of this application's MCP session, not a separate renderer.",
            json!({}),
            &[],
        ),
        tool(
            "bevy_schedules",
            "List schedules and system counts in this application's MCP session.",
            json!({}),
            &[],
        ),
    ]
}
pub fn inspect(app: &App, name: &str) -> Option<Value> {
    let w = app.world();
    match name {
        "bevy_world" => Some(json!({
            "entities":w.entities().count_spawned(),"archetypes":w.archetypes().len(),
            "component_count":w.components().iter_registered().count(),
            "resources":w.iter_resources().map(|(_,r,_)|r.name().to_string()).collect::<Vec<_>>(),
        })),
        "bevy_schedules" => Some(json!(w
            .get_resource::<Schedules>()?
            .iter()
            .map(|(label, s)| (format!("{label:?}"), s.systems_len()))
            .collect::<std::collections::BTreeMap<_, _>>())),
        _ => None,
    }
}
pub fn number(min: i64, max: i64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}
pub fn choice(values: &[&str]) -> Value {
    json!({"type":"string","enum":values})
}
