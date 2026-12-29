//! Runs the bundled `prs_ready.luau`, which lays out the "Get PRs ready" panel of
//! `sheprd chat rail prs-ready`, in the automations' sandbox.

use crate::{
    Result,
    args::Site,
    step::rail,
    vm::{self, Limits},
};
use mlua::{Function, Lua, Table, Value};
use moonkit_luau::Meter;
use serde_json::Value as Json;
use sheprd_chat_protocol::RailPanel;

const SOURCE: &str = include_str!("prs_ready.luau");
const SITE: Site = Site {
    function: "prs-ready",
};

/// The panel the script draws of `facts`, whose shape it documents.
pub fn prs_ready_panel(facts: &Json) -> Result<RailPanel> {
    let meter = Meter::default();
    let lua = vm::open(Limits::default(), &meter)?;
    vm::seal(&lua)?;
    let draw: Function = moonkit_luau::text(&lua, SOURCE, "prs_ready.luau").eval()?;
    let drawn: Table = draw.call(to_lua(&lua, facts)?)?;
    Ok(rail::panel(SITE, &drawn)?)
}

fn to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(on) => Value::Boolean(*on),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or_default()),
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table()?;
            for item in items {
                table.raw_push(to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(fields) => {
            let table = lua.create_table()?;
            for (name, field) in fields {
                table.raw_set(name.as_str(), to_lua(lua, field)?)?;
            }
            Value::Table(table)
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
